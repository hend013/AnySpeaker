//! On-demand GitHub release checks for each GTK package on Linux.
use crate::Result;
use gio::{prelude::*, Cancellable};
#[cfg(test)]
use semver::Version;
use soup::prelude::SessionExt;
use std::{
    env, fs,
    io::{self, Write},
    path::{Path, PathBuf},
};

pub use crate::release::{Access, Check, VERSION};
use crate::release::{Asset, Update, API, ARCHIVE};
#[cfg(test)]
use crate::release::{Release, MAX_ARCHIVE};

const ZIP: &str = "AnySpeaker-linux-x64.zip";
const APPIMAGE: &str = "AnySpeaker-linux-x64.AppImage";
const FLATPAK: &str = "AnySpeaker-linux-x64.flatpak";

pub enum Package {
    Installed,
    Zip(PathBuf),
    AppImage(PathBuf),
    Flatpak,
    Source,
}

impl Package {
    pub fn current() -> Self {
        if crate::is_flatpak() {
            return Self::Flatpak;
        }
        if crate::maintenance::installed() {
            return Self::Installed;
        }
        if let Some(image) = env::var_os("APPIMAGE") {
            return Self::AppImage(image.into());
        }
        if let Ok(exe) = env::current_exe() {
            if exe.ends_with("runtime/libexec/anyspeaker") {
                let root = exe.ancestors().nth(3).unwrap();
                if root.join("install.sh").is_file() {
                    return Self::Zip(root.to_path_buf());
                }
            }
        }
        Self::Source
    }

    pub fn filename(&self) -> &'static str {
        match self {
            // Installed copies still unpack the tarball using the same installer.
            Self::Installed | Self::Source => ARCHIVE,
            Self::Zip(_) => ZIP,
            Self::AppImage(_) => APPIMAGE,
            Self::Flatpak => FLATPAK,
        }
    }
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
            crate::maintenance::host_environment(|key, value| match value {
                Some(value) => launcher.setenv(key, value, true),
                None => launcher.unsetenv(key),
            });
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

    pub fn check(self, cancel: &Cancellable, filename: &str) -> Result<Check> {
        match self.fetch(None, cancel)? {
            Some(bytes) => crate::release::parse(&bytes, self, filename),
            None => Ok(Check::NoAccess),
        }
    }
}

pub enum Download {
    Installer(Action),
    File { name: String, bytes: Vec<u8> },
}

impl Update {
    pub fn size(&self) -> glib::GString {
        glib::format_size(self.asset.size as u64)
    }

    pub fn download(self, cancel: &Cancellable) -> Result<Download> {
        let bytes = self
            .access
            .fetch(Some(&self.asset), cancel)?
            .ok_or("The download is no longer available.")?;
        self.prepare(bytes)
    }

    fn prepare(&self, bytes: Vec<u8>) -> Result<Download> {
        let hash = glib::compute_checksum_for_data(glib::ChecksumType::Sha256, &bytes)
            .ok_or("Could not calculate the download checksum.")?;
        if bytes.len() != self.asset.size || self.asset.digest != Some(format!("sha256:{hash}")) {
            return Err(
                "The download did not match GitHub’s SHA-256 checksum. Nothing was installed."
                    .into(),
            );
        }

        match self.asset.name.as_str() {
            ARCHIVE => crate::maintenance::unpack(&bytes, &self.version).map(Download::Installer),
            ZIP | APPIMAGE => {
                let name = self.asset.name.replacen(
                    "AnySpeaker-",
                    &format!("AnySpeaker-{}-", self.version),
                    1,
                );
                Ok(Download::File { name, bytes })
            }
            _ => Err("Open the release in your browser to download this package.".into()),
        }
    }
}

// An explicit save may create a new file, never replace an existing download.
fn write_new(path: &Path, bytes: &[u8], cancel: &Cancellable) -> io::Result<()> {
    let mut file = fs::File::create_new(path)?;
    let mut write = || {
        for chunk in bytes.chunks(1024 * 1024) {
            if cancel.is_cancelled() {
                return Err(io::Error::other("Cancelled"));
            }
            file.write_all(chunk)?;
        }
        file.sync_all()
    };
    write().inspect_err(|_| {
        let _ = fs::remove_file(path);
    })
}

pub fn save(name: &str, bytes: &[u8], cancel: &Cancellable) -> Result<PathBuf> {
    let folder = glib::user_special_dir(glib::UserDirectory::Downloads)
        .unwrap_or_else(|| glib::home_dir().join("Downloads"));
    fs::create_dir_all(&folder).map_err(|e| format!("Could not open Downloads. {e}"))?;
    for index in 0..100 {
        let path = folder.join(if index == 0 {
            name.to_owned()
        } else {
            format!("{index}-{name}")
        });
        match write_new(&path, bytes, cancel) {
            Ok(()) => return Ok(folder),
            Err(e) if e.kind() == io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Could not save to Downloads. {e}")),
        }
    }
    Err("Remove old AnySpeaker downloads first.".into())
}

pub use crate::maintenance::Action;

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
        crate::release::parse(data.to_string().as_bytes(), Access::Public, ARCHIVE)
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
        assert!(matches!(update.prepare(b"bad".to_vec()), Err(e) if e.contains("checksum")));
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
    fn only_prepare_the_expected_verified_desktop_download() {
        for (package, expected) in [
            (Package::Installed, ARCHIVE),
            (Package::Zip("folder".into()), ZIP),
            (Package::AppImage("test.AppImage".into()), APPIMAGE),
            (Package::Flatpak, FLATPAK),
        ] {
            let mut data = release("v10.0.0");
            data["assets"][1]["name"] = json!(expected);
            let bytes = data.to_string();
            let Check::Available(update) =
                crate::release::parse(bytes.as_bytes(), Access::Public, package.filename())
                    .unwrap()
            else {
                panic!()
            };
            assert_eq!(update.asset.name, expected);
            assert_eq!(check(&data).is_ok(), expected == ARCHIVE);
            assert!(update.prepare(b"bad".to_vec()).is_err());
            if matches!(expected, ZIP | APPIMAGE) {
                let Download::File { name, bytes } = update.prepare(b"abc".to_vec()).unwrap()
                else {
                    panic!()
                };
                assert_eq!(name, expected.replace("AnySpeaker-", "AnySpeaker-10.0.0-"));
                assert_eq!(bytes, b"abc");
            }
        }
    }

    #[test]
    fn save_preserves_old_downloads_and_discards_cancelled_writes() {
        let dir = crate::maintenance::Stage(
            glib::mkdtemp(env::temp_dir().join("anyspeaker-download-XXXXXX")).unwrap(),
        );
        let path = dir.0.join(ZIP);
        let cancel = Cancellable::new();
        write_new(&path, b"old", &cancel).unwrap();
        assert!(write_new(&path, b"new", &cancel).is_err());
        assert_eq!(fs::read(path).unwrap(), b"old");
        let path = dir.0.join(APPIMAGE);
        cancel.cancel();
        assert!(write_new(&path, b"new", &cancel).is_err());
        assert!(!path.exists());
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
        let access = match Access::Public.check(&cancel, ARCHIVE).unwrap() {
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
        let Download::Installer(Action::Install(stage, folder)) = (Update {
            version,
            asset,
            access,
        })
        .download(&cancel)
        .unwrap() else {
            panic!()
        };
        let root = stage.0.join(folder);
        assert!(
            root.join("runtime/libexec/anyspeaker").is_file()
                || root.join("support/anyspeaker-gtk").is_file()
        );
        let path = stage.0.clone();
        drop(stage);
        assert!(!path.exists());
    }
}
