//! User-requested desktop integration. Flatpak never executes host commands.
use crate::{maintenance, update::Package, Result};
use std::{env, fs, os::unix::process::CommandExt, path::Path};

// The ZIP installer checks that no copy is using its executable. Replace
// this process only after the user confirms and PC audio is restored.
pub fn install_zip(folder: &Path) -> Result<()> {
    let installer = folder.join("install.sh");
    if !matches!(Package::current(), Package::Zip(root) if root == folder)
        || installer.is_symlink()
        || fs::read(&installer).as_deref().ok() != Some(include_bytes!("../install.sh").as_slice())
    {
        return Err("The installer changed. Extract the whole ZIP again.".into());
    }
    let error = maintenance::host_bash()
        .arg(installer)
        .arg("--desktop")
        .arg("--dash")
        .exec();
    Err(format!("Could not start the desktop installer. {error}"))
}

pub fn flatpak_command(remove: bool) -> String {
    let action = if remove { "remove" } else { "install" };
    format!(
        r#"bash "$(flatpak info --show-location {})/files/share/anyspeaker/integrate.sh" {action}"#,
        crate::FLATPAK_ID
    )
}

pub fn change(package: Package, remove: bool) -> Result<String> {
    let mut command = maintenance::host_bash();
    match package {
        Package::AppImage(image) => {
            let exe = env::current_exe().map_err(|e| e.to_string())?;
            let prefix = exe
                .ancestors()
                .nth(4)
                .filter(|_| exe.ends_with("lib/anyspeaker/libexec/anyspeaker"))
                .ok_or("Open the AppImage to manage its shortcuts.")?;
            command
                .arg(prefix.join("share/anyspeaker/integrate.sh"))
                .arg(if remove { "remove" } else { "install" })
                .arg(image);
        }
        Package::Installed if !remove => {
            let script = glib::user_data_dir().join("anyspeaker/shortcuts.sh");
            if script.is_symlink()
                || fs::read(&script).as_deref().ok()
                    != Some(include_bytes!("../packaging/linux/shortcuts.sh").as_slice())
            {
                return Err("Run bash install.sh again to restore the shortcut helper.".into());
            }
            command.arg(script).arg("install");
        }
        Package::Flatpak => {
            return Err(format!(
                "Run this in a desktop terminal.\n\n{}",
                flatpak_command(remove)
            ));
        }
        _ => return Err("Use bash install.sh to set up desktop shortcuts.".into()),
    }
    let output = command
        .env_remove("APPDIR")
        .env_remove("APPIMAGE")
        .output()
        .map_err(|e| format!("Could not start the shortcut helper. {e}"))?;
    if !output.status.success() {
        let detail = String::from_utf8_lossy(&output.stderr);
        return Err(format!("Could not change shortcuts. {}", detail.trim()));
    }
    Ok(String::from_utf8_lossy(&output.stdout).trim().to_owned())
}
