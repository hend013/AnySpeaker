#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]
mod audio;
mod capture;
#[path = "../../src/flow.rs"]
mod flow;
#[path = "../../src/protocol.rs"]
mod protocol;
#[path = "../../src/report.rs"]
mod report;
#[cfg(target_os = "linux")]
#[path = "../../src/route.rs"]
mod route;
mod rtc;
mod server;
mod ui;

use protocol::{APP_ID, TITLE};
use std::path::PathBuf;
type Result<T> = std::result::Result<T, String>;
const ICON: &[u8] = include_bytes!("../../assets/anyspeaker.png");

fn directory() -> Option<PathBuf> {
    #[cfg(target_os = "macos")]
    let base = PathBuf::from(std::env::var_os("HOME")?).join("Library/Application Support");
    #[cfg(windows)]
    let base = PathBuf::from(std::env::var_os("LOCALAPPDATA")?);
    #[cfg(target_os = "linux")]
    let base = std::env::var_os("XDG_STATE_HOME")
        .map(PathBuf::from)
        .or_else(|| Some(PathBuf::from(std::env::var_os("HOME")?).join(".local/state")))?;
    Some(base.join(APP_ID))
}

fn main() -> eframe::Result<()> {
    str0m::crypto::from_feature_flags().install_process_default();
    let runtime = tokio::runtime::Builder::new_multi_thread()
        .worker_threads(2)
        .enable_all()
        .build()
        .expect("Could not start network runtime");
    let control = server::Control::new();
    let link = server::lan().and_then(|ip| runtime.block_on(server::start(ip, control.clone())));
    let handle = control.clone();
    let result = ui::run(handle, link);
    control.stop(true);
    drop(runtime);
    result
}
