//! On-demand GitHub release checks for the installed GTK build on Linux.
use crate::Result;
use gio::{prelude::*, Cancellable};
use semver::Version;
use serde::Deserialize;
use soup::prelude::SessionExt;
use std::{env, fs, os::unix::process::CommandExt, path::PathBuf, process::Command};

pub const PROJECT: &str = "https://github.com/hend013/AnySpeaker";
pub const VERSION: &str = env!("CARGO_PKG_VERSION");
const API: &str = "repos/hend013/AnySpeaker/releases";
const ARCHIVE: &str = "AnySpeaker-linux-x64.tar.gz";
const MAX_ARCHIVE: usize = 64 * 1024 * 1024;

#[derive(Clone, Copy)]
pub enum Access {
    Public,
    GitHubCli,
}

#[derive(Deserialize)]
struct Release {
    tag_name: String,
    draft: bool,
    prerelease: bool,
    assets: Vec<Asset>,
}

#[derive(Deserialize)]
struct Asset {
    name: String,
    id: u64,
    size: usize,
    digest: Option<String>,
}

pub struct Update {
    pub version: Version,
    asset: Asset,
    access: Access,
}

pub enum Check {
    NoAccess,
    Current(Version),
    Available(Update),
}

fn parse(bytes: &[u8], access: Access) -> Result<Check> {
    let release: Release = serde_json::from_slice(bytes)
        .map_err(|_| "GitHub returned incomplete release information.")?;
    let version = release
        .tag_name
        .strip_prefix('v')
        .and_then(|number| Version::parse(number).ok())
        .ok_or("The release has an invalid version number.")?;
    if release.draft || release.prerelease || !version.pre.is_empty() || !version.build.is_empty() {
        return Err("This release is not a stable AnySpeaker version.".into());
    }
    if version <= Version::parse(VERSION).unwrap() {
        return Ok(Check::Current(version));
    }
    let asset = release
        .assets
        .into_iter()
        .find(|a| a.name == ARCHIVE)
        .ok_or("There is no Linux x64 download for this release.")?;
    if !(1..=MAX_ARCHIVE).contains(&asset.size) || asset.id == 0 {
        return Err("The Linux download has invalid file information.".into());
    }
    if !asset
        .digest
        .as_deref()
        .and_then(|s| s.strip_prefix("sha256:"))
        .is_some_and(|hash| hash.len() == 64 && hash.bytes().all(|b| b.is_ascii_hexdigit()))
    {
        return Err("GitHub did not provide a SHA-256 checksum for this download.".into());
    }
    Ok(Check::Available(Update {
        version,
        asset,
        access,
    }))
}

fn read(stream: &gio::InputStream, limit: usize, cancel: &Cancellable) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    let mut buffer = [0; 32 * 1024];
    loop {
        let n = stream
            .read(&mut buffer, Some(cancel))
            .map_err(|e| e.to_string())?;
        if n == 0 {
            return Ok(bytes);
        }
        if bytes.len() + n > limit {
            return Err("The GitHub download exceeded the expected size.".into());
        }
        bytes.extend_from_slice(&buffer[..n]);
    }
}

fn github_cli() -> Option<PathBuf> {
    glib::find_program_in_path("gh").or_else(|| {
        let local = glib::home_dir().join(".local/bin/gh");
        local.is_file().then_some(local)
    })
}

impl Access {
    // Only the explicit CLI option uses the user's GitHub sign-in. The CLI
    // handles authentication and follows the private asset redirect itself.
    fn fetch(self, asset: Option<&Asset>, cancel: &Cancellable) -> Result<Option<Vec<u8>>> {
        let (path, accept, limit) = match asset {
            Some(a) => (
                format!("{API}/assets/{}", a.id),
                "application/octet-stream",
                a.size,
            ),
            None => (
                format!("{API}/latest"),
                "application/vnd.github+json",
                1024 * 1024,
            ),
        };
        if let Self::GitHubCli = self {
            let gh = github_cli().ok_or(
                "Install GitHub CLI and sign in with gh auth login to check private releases.",
            )?;
            let launcher = gio::SubprocessLauncher::new(
                gio::SubprocessFlags::STDOUT_PIPE | gio::SubprocessFlags::STDERR_SILENCE,
            );
            launcher.setenv("GH_PROMPT_DISABLED", "1", true);
            launcher.set_cwd(glib::home_dir());
            let child = launcher
                .spawn(&[
                    "timeout".as_ref(),
                    "90s".as_ref(),
                    gh.as_os_str(),
                    "api".as_ref(),
                    "--hostname".as_ref(),
                    "github.com".as_ref(),
                    "-H".as_ref(),
                    format!("Accept: {accept}").as_ref(),
                    path.as_ref(),
                ])
                .map_err(|e| e.to_string())?;
            let data = read(&child.stdout_pipe().unwrap(), limit, cancel)
                .inspect_err(|_| child.send_signal(libc::SIGTERM))?;
            child.wait_check(Some(cancel)).map_err(|_| {
                "GitHub CLI could not access this release. Check your connection, sign-in and project access."
            })?;
            return Ok(Some(data));
        }

        let client = soup::Session::new();
        client.set_user_agent("AnySpeaker");
        client.set_timeout(30);
        let mut url = format!("https://api.github.com/{path}");
        for _ in 0..3 {
            let msg = soup::Message::new("GET", &url).map_err(|e| e.to_string())?;
            msg.add_flags(soup::MessageFlags::NO_REDIRECT);
            msg.request_headers().unwrap().append("Accept", accept);
            let stream = client.send(&msg, Some(cancel)).map_err(|e| e.to_string())?;
            match msg.status_code() {
                200 => return read(&stream, limit, cancel).map(Some),
                403 | 404 | 429 if asset.is_none() => return Ok(None),
                301 | 302 | 303 | 307 | 308 if asset.is_some() => {
                    let redirect = msg
                        .response_headers()
                        .and_then(|h| h.one("Location"))
                        .ok_or("Missing download address.")?;
                    if !redirect.starts_with("https://release-assets.githubusercontent.com/")
                        && !redirect.starts_with("https://objects.githubusercontent.com/")
                    {
                        return Err("Unexpected GitHub download address.".into());
                    }
                    url = redirect.to_string();
                }
                status => return Err(format!("GitHub returned HTTP {status}. Try again later.")),
            }
        }
        Err("Too many GitHub download redirects.".into())
    }

    pub fn check(self, cancel: &Cancellable) -> Result<Check> {
        match self.fetch(None, cancel)? {
            Some(bytes) => parse(&bytes, self),
            None => Ok(Check::NoAccess),
        }
    }
}

impl Update {
    pub fn size(&self) -> glib::GString {
        glib::format_size(self.asset.size as u64)
    }

    pub fn download(self, cancel: &Cancellable) -> Result<Action> {
        let bytes = self
            .access
            .fetch(Some(&self.asset), cancel)?
            .ok_or("The download is no longer available.")?;
        self.prepare(&bytes)
    }

    fn prepare(&self, bytes: &[u8]) -> Result<Action> {
        let hash = glib::compute_checksum_for_data(glib::ChecksumType::Sha256, bytes)
            .ok_or("Could not calculate the download checksum.")?;
        if bytes.len() != self.asset.size || self.asset.digest != Some(format!("sha256:{hash}")) {
            return Err(
                "The download did not match GitHub’s SHA-256 checksum. Nothing was installed."
                    .into(),
            );
        }

        let cache = glib::user_cache_dir();
        fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
        let stage = Stage(
            glib::mkdtemp(cache.join("anyspeaker-update-XXXXXX"))
                .ok_or("Could not create a private update folder.")?,
        );
        let package = format!("AnySpeaker-{}-linux-x64", self.version);
        fs::write(stage.0.join(ARCHIVE), bytes).map_err(|e| e.to_string())?;
        let result = Command::new("tar")
            .current_dir(&stage.0)
            .env_remove("TAR_OPTIONS")
            .args([
                "--no-same-owner",
                "--no-same-permissions",
                "-xzf",
                ARCHIVE,
                &package,
            ])
            .status()
            .map_err(|e| format!("Could not start tar. {e}"))?;
        if !result.success() || !stage.0.join(&package).join("install.sh").is_file() {
            return Err("Could not unpack the Linux installer.".into());
        }
        Ok(Action::Install(stage, package))
    }
}

pub struct Stage(PathBuf);

impl Drop for Stage {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

pub enum Action {
    Install(Stage, String),
    Uninstall,
}

pub fn installed() -> bool {
    let bin = glib::home_dir().join(".local/bin/anyspeaker");
    env::current_exe().is_ok_and(|exe| exe == bin)
        && glib::user_data_dir()
            .join("anyspeaker/installed.sha256")
            .is_file()
}

impl Action {
    // Called only after the capture worker has restored audio and the LAN
    // server has closed. exec releases the binary before the scripts check /proc.
    pub fn run(self) -> Result<()> {
        if !installed() {
            return Err("The installation has changed. Open AnySpeaker again.".into());
        }
        let mut cmd = Command::new("bash");
        cmd.current_dir(glib::home_dir()).args([
            "-c",
            include_str!("maintenance.sh"),
            "anyspeaker",
        ]);
        match &self {
            Self::Install(stage, package) => {
                cmd.arg("install").arg(&stage.0).arg(package);
            }
            Self::Uninstall => {
                cmd.arg("uninstall");
            }
        }
        Err(format!("Could not start maintenance. {}", cmd.exec()))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::{json, Value};

    fn release(tag: &str) -> Value {
        json!({
            "tag_name": tag, "draft": false, "prerelease": false,
            "assets": [
                {"name": "other", "id": 1, "size": 50},
                {"name": ARCHIVE, "id": 2, "size": 3,
                 "digest": "sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}
            ]
        })
    }

    fn check(data: &Value) -> Result<Check> {
        parse(data.to_string().as_bytes(), Access::Public)
    }

    #[test]
    fn only_offer_newer_stable_linux_releases() {
        for version in ["0.9.0", VERSION] {
            assert!(matches!(
                check(&release(&format!("v{version}"))),
                Ok(Check::Current(_))
            ));
        }
        let mut data = release("v10.0.0");
        let Check::Available(update) = check(&data).unwrap() else {
            panic!()
        };
        assert_eq!(update.asset.id, 2);
        assert!(matches!(update.prepare(b"bad"), Err(e) if e.contains("checksum")));
        for tag in [
            "v10.0.0-beta.1",
            "v10.0.0+test",
            "vv10.0.0",
            "v10/../../tmp",
        ] {
            assert!(check(&release(tag)).is_err());
        }
        for field in ["draft", "prerelease"] {
            data[field] = json!(true);
            assert!(check(&data).is_err());
            data[field] = json!(false);
        }
        data["assets"][1]["size"] = json!(MAX_ARCHIVE + 1);
        assert!(check(&data).is_err());
        data["assets"][1]["size"] = json!(3);
        for digest in [Value::Null, json!("md5:bad"), json!("sha256:abc")] {
            data["assets"][1]["digest"] = digest;
            assert!(check(&data).is_err());
        }
        data["assets"] = json!([]);
        assert!(check(&data).is_err());
    }

    #[test]
    fn limit_response_bytes() {
        let cancel = Cancellable::new();
        let stream = gio::MemoryInputStream::from_bytes(&glib::Bytes::from_static(b"long"));
        assert!(read(stream.upcast_ref(), 3, &cancel).is_err());
    }

    #[test]
    #[ignore = "requires GitHub CLI sign-in and downloads the current Linux release without installing it"]
    fn github_download() {
        let cancel = Cancellable::new();
        let access = match Access::Public.check(&cancel).unwrap() {
            Check::NoAccess => Access::GitHubCli,
            _ => Access::Public,
        };
        let bytes = access.fetch(None, &cancel).unwrap().unwrap();
        let release: Release = serde_json::from_slice(&bytes).unwrap();
        let version = Version::parse(release.tag_name.strip_prefix('v').unwrap()).unwrap();
        println!("Found AnySpeaker {version}");
        let asset = release
            .assets
            .into_iter()
            .find(|a| a.name == ARCHIVE)
            .unwrap();
        let Action::Install(stage, folder) = (Update {
            version,
            asset,
            access,
        })
        .download(&cancel)
        .unwrap() else {
            panic!()
        };
        assert!(stage
            .0
            .join(folder)
            .join("support/anyspeaker-gtk")
            .is_file());
        let path = stage.0.clone();
        drop(stage);
        assert!(!path.exists());
    }
}
