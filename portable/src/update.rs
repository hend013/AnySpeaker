//! Manual, desktop-only release checks. Keep downloads in memory until
//! verified and explicitly accepted. Never execute a URL from release metadata.
use crate::{
    release::{self, Access, Asset, Check, Update, API},
    Result,
};
use sha2::{Digest, Sha256};
use std::{
    path::{Path, PathBuf},
    process::Stdio,
    time::Duration,
};
use tokio::{io::AsyncReadExt, process::Command};

pub fn filename() -> &'static str {
    if crate::is_flatpak() {
        "AnySpeaker-linux-x64.flatpak"
    } else if std::env::var_os("APPIMAGE").is_some() {
        "AnySpeaker-linux-x64.AppImage"
    } else {
        release::ARCHIVE
    }
}

pub fn installed() -> bool {
    filename() == release::ARCHIVE && crate::maintenance::installed()
}

async fn fetch(access: Access, asset: Option<&Asset>) -> Result<Option<Vec<u8>>> {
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
    let header = format!("Accept: {accept}");
    let mut command = match access {
        Access::Public => {
            let mut cmd = Command::new("/usr/bin/curl");
            cmd.args([
                "--disable",
                "--silent",
                "--proto",
                "=https",
                "--max-time",
                "90",
                "--user-agent",
                "AnySpeaker",
                "--header",
                &header,
                "--write-out",
                "%{http_code}",
            ]);
            if asset.is_some() {
                cmd.args(["--location", "--max-redirs", "2", "--proto-redir", "=https"]);
            }
            cmd.arg(format!("https://api.github.com/{path}"));
            cmd
        }
        Access::GitHubCli => {
            let mut cmd = Command::new("gh");
            cmd.env("GH_PROMPT_DISABLED", "1").args([
                "api",
                "--hostname",
                "github.com",
                "-H",
                &header,
                &path,
            ]);
            cmd
        }
    };
    let mut child = command
        .kill_on_drop(true)
        .stdin(Stdio::null())
        .stderr(Stdio::null())
        .stdout(Stdio::piped())
        .spawn()
        .map_err(|_| match access {
            Access::Public => "Could not start curl. Open the release page to update manually.",
            Access::GitHubCli => "Install GitHub CLI and sign in with gh auth login first.",
        })?;
    let mut bytes = Vec::new();
    let mut stdout = child.stdout.take().unwrap().take(limit as u64 + 4);
    let request = async {
        stdout
            .read_to_end(&mut bytes)
            .await
            .map_err(|e| e.to_string())?;
        if bytes.len() > limit + 3 {
            return Err("Download exceeded the expected size.".to_string());
        }
        child.wait().await.map_err(|e| e.to_string())
    };
    let status = tokio::time::timeout(Duration::from_secs(95), request)
        .await
        .map_err(|_| "GitHub request timed out.")??;
    if !status.success() {
        return Err(
            "Could not reach this release. Check your connection and repository access.".into(),
        );
    }
    if matches!(access, Access::Public) {
        let index = bytes
            .len()
            .checked_sub(3)
            .ok_or("Incomplete GitHub response.")?;
        match &bytes[index..] {
            b"200" => bytes.truncate(index),
            b"403" | b"404" | b"429" if asset.is_none() => return Ok(None),
            _ => return Err("GitHub could not provide this release. Try again later.".into()),
        }
    }
    if bytes.len() > limit {
        return Err("Download exceeded the expected size.".into());
    }
    Ok(Some(bytes))
}

pub async fn check(access: Access) -> Result<Check> {
    match fetch(access, None).await? {
        Some(bytes) => release::parse(&bytes, access, filename()),
        None => Ok(Check::NoAccess),
    }
}

fn verify(asset: &Asset, bytes: &[u8]) -> Result<()> {
    use std::fmt::Write;
    let mut hash = String::from("sha256:");
    for byte in Sha256::digest(bytes) {
        write!(&mut hash, "{byte:02x}").unwrap();
    }
    if bytes.len() != asset.size || asset.digest.as_ref() != Some(&hash) {
        return Err(
            "The download did not match GitHub’s SHA-256 checksum. Nothing was installed.".into(),
        );
    }
    Ok(())
}

pub enum Download {
    Installer(crate::maintenance::Action),
    File { name: String, bytes: Vec<u8> },
}

pub async fn download(update: Update) -> Result<Download> {
    let bytes = fetch(update.access, Some(&update.asset))
        .await?
        .ok_or("Download unavailable.")?;
    tokio::task::spawn_blocking(move || {
        verify(&update.asset, &bytes)?;
        if installed() {
            return crate::maintenance::unpack(&bytes, &update.version).map(Download::Installer);
        }
        let name =
            filename().replacen("AnySpeaker-", &format!("AnySpeaker-{}-", update.version), 1);
        Ok(Download::File { name, bytes })
    })
    .await
    .map_err(|_| "Could not prepare the update.")?
}

// Never overwrite an existing download or launch an executable silently.
fn write_new(path: &Path, bytes: &[u8]) -> std::io::Result<()> {
    use std::io::Write;
    let mut file = std::fs::File::create_new(path)?;
    file.write_all(bytes)
        .and_then(|_| file.sync_all())
        .inspect_err(|_| {
            let _ = std::fs::remove_file(path);
        })
}

pub fn save(name: &str, bytes: &[u8]) -> Result<PathBuf> {
    let home = std::env::var_os("HOME").ok_or("Could not find your home folder.")?;
    let folder = PathBuf::from(home).join("Downloads");
    for index in 0..100 {
        let path = folder.join(if index == 0 {
            name.to_owned()
        } else {
            format!("{index}-{name}")
        });
        match write_new(&path, bytes) {
            Ok(()) => return Ok(path),
            Err(e) if e.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(e) => return Err(format!("Could not save to Downloads. {e}")),
        }
    }
    Err("Remove old AnySpeaker downloads first.".into())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn selects_exact_package_and_verifies_before_saving() {
        let mut data = serde_json::json!({
            "tag_name":"v99.0.0","draft":false,"prerelease":false,
            "assets":[{"name":filename(),"size":3,"id":100,
            "digest":"sha256:ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"}]
        });
        let parse = |v: &serde_json::Value| {
            release::parse(v.to_string().as_bytes(), Access::Public, filename())
        };
        let Check::Available(update) = parse(&data).unwrap() else {
            panic!()
        };
        assert!(verify(&update.asset, b"bad").is_err());
        assert!(verify(&update.asset, b"abc").is_ok());
        data["assets"][0]["name"] = "other".into();
        assert!(parse(&data).is_err());
        data["tag_name"] = "v0.0.1".into();
        assert!(matches!(parse(&data), Ok(Check::Current(_))));
    }

    #[test]
    fn existing_file_is_untouched() {
        let path = std::env::temp_dir().join(format!("anyspeaker-{}", uuid::Uuid::new_v4()));
        std::fs::write(&path, b"old").unwrap();
        assert!(write_new(&path, b"new").is_err());
        assert_eq!(std::fs::read(&path).unwrap(), b"old");
        std::fs::remove_file(path).unwrap();
    }
}
