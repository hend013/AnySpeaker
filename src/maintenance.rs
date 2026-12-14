//! The two Linux desktop builds share the same installer and receipt.
use crate::{release::ARCHIVE, Result};
use gio::glib;
use std::{env, fs, os::unix::process::CommandExt, path::PathBuf, process::Command};

pub fn unpack(bytes: &[u8], version: &semver::Version) -> Result<Action> {
    let cache = glib::user_cache_dir();
    fs::create_dir_all(&cache).map_err(|e| e.to_string())?;
    let stage = Stage(
        glib::mkdtemp(cache.join("anyspeaker-update-XXXXXX"))
            .ok_or("Could not create a private update folder.")?,
    );
    let package = format!("AnySpeaker-{}-linux-x64", version);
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

pub struct Stage(pub(crate) PathBuf);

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
