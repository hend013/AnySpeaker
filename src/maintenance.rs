//! The two Linux desktop builds share the same installer and receipt.
use crate::{release::ARCHIVE, Result};
use gio::glib;
use std::{
    env,
    ffi::OsStr,
    fs,
    os::unix::process::CommandExt,
    path::{Path, PathBuf},
    process::Command,
};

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
    env::current_exe()
        .is_ok_and(|exe| is_installed(&exe, &glib::home_dir(), &glib::user_data_dir()))
}

fn is_installed(exe: &Path, home: &Path, data: &Path) -> bool {
    let bin = home.join(".local/bin/anyspeaker");
    let app = data.join("anyspeaker");
    let runtime = app.join("runtime/libexec/anyspeaker");
    // Source installs and older releases put the binary directly in ~/.local/bin.
    (exe == bin || exe == runtime) && bin.is_file() && app.join("installed.sha256").is_file()
}

// Host programs must not load libraries, plugins or helpers from a runtime
// that the installer is about to replace. Keep the bundle intact for tar.
pub fn host_environment(mut set: impl FnMut(&str, Option<&OsStr>)) {
    if env::var_os("ANYSPEAKER_RUNTIME").is_none() {
        return;
    }
    for key in [
        "PATH",
        "LD_LIBRARY_PATH",
        "XDG_DATA_DIRS",
        "FONTCONFIG_PATH",
        "GDK_PIXBUF_MODULE_FILE",
    ] {
        let backup = format!("ANYSPEAKER_HOST_{key}");
        set(key, env::var_os(&backup).as_deref());
        set(&backup, None);
    }
    for key in [
        "ANYSPEAKER_RUNTIME",
        "GST_PLUGIN_SYSTEM_PATH_1_0",
        "GST_PLUGIN_PATH_1_0",
        "GST_REGISTRY_1_0",
        "GST_REGISTRY_FORK",
        "GIO_MODULE_DIR",
        "GIO_EXTRA_MODULES",
        "GSETTINGS_SCHEMA_DIR",
        "PIPEWIRE_CONFIG_DIR",
        "PIPEWIRE_MODULE_DIR",
        "SPA_PLUGIN_DIR",
    ] {
        set(key, None);
    }
}

pub fn host_bash() -> Command {
    let mut cmd = Command::new("bash");
    host_environment(|key, value| match value {
        Some(value) => {
            cmd.env(key, value);
        }
        None => {
            cmd.env_remove(key);
        }
    });
    cmd
}

impl Action {
    // Called only after the capture worker has restored audio and the LAN
    // server has closed. exec releases the binary before the scripts check /proc.
    pub fn run(self) -> Result<()> {
        if !installed() {
            return Err("The installation has changed. Open AnySpeaker again.".into());
        }
        let mut cmd = host_bash();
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

#[test]
fn only_installed_binaries_with_receipts_can_manage_the_installation() {
    let root = Stage(glib::mkdtemp(env::temp_dir().join("anyspeaker-test-XXXXXX")).unwrap());
    let home = &root.0;
    let data = home.join("custom data");
    let bin = home.join(".local/bin/anyspeaker");
    let runtime = data.join("anyspeaker/runtime/libexec/anyspeaker");
    let copy = home.join("Downloads/runtime/libexec/anyspeaker");
    for path in [&bin, &runtime, &copy] {
        fs::create_dir_all(path.parent().unwrap()).unwrap();
        fs::write(path, b"app").unwrap();
        assert!(!is_installed(path, home, &data));
    }
    fs::write(data.join("anyspeaker/installed.sha256"), b"receipt").unwrap();
    assert!(is_installed(&bin, home, &data));
    assert!(is_installed(&runtime, home, &data));
    assert!(!is_installed(&copy, home, &data));
}
