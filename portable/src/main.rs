#[cfg(not(target_os = "linux"))]
compile_error!("AnySpeaker currently supports Linux only.");

#[path = "../../src/appearance.rs"]
mod appearance;
#[path = "../../src/artwork.rs"]
mod artwork;
mod audio;
mod capture;
#[path = "../../src/connection.rs"]
mod connection;
#[path = "../../src/controls.rs"]
mod controls;
#[path = "../../src/cover.rs"]
mod cover;
#[path = "../../src/flow.rs"]
mod flow;
#[path = "../../src/indicator.rs"]
mod indicator;
#[path = "../../src/maintenance.rs"]
mod maintenance;
#[path = "../../src/mixer.rs"]
mod mixer;
mod network;
#[path = "../../src/now.rs"]
mod now;
#[path = "../../src/palette.rs"]
mod palette;
#[path = "../../src/player/mod.rs"]
mod player;
#[path = "../../src/protocol.rs"]
mod protocol;
#[path = "../../src/release.rs"]
mod release;
#[path = "../../src/remote.rs"]
mod remote;
#[path = "../../src/report.rs"]
mod report;
#[path = "../../src/route.rs"]
mod route;
#[path = "../../src/rtc.rs"]
mod rtc;
mod server;
mod settings;
mod theme;
#[path = "../../src/transport.rs"]
mod transport;
mod tray;
mod ui;
mod update;
mod wayland;

use protocol::{APP_ID, TITLE};
use std::path::PathBuf;
type Result<T> = std::result::Result<T, String>;

const FLATPAK_ID: &str = "io.github.hend013.AnySpeaker";

fn is_flatpak() -> bool {
    std::env::var("FLATPAK_ID").as_deref() == Ok(FLATPAK_ID)
}

fn directory() -> Option<PathBuf> {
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
    let _volume = control.snapshot().master.watch();
    let link = server::lan().and_then(|ip| runtime.block_on(server::start(ip, control.clone())));
    let handle = control.clone();
    let result = {
        let _runtime = runtime.enter();
        ui::run(handle, link)
    };
    control.stop(true);
    drop(runtime);
    if let Some(action) = control.take_action() {
        if let Err(e) = action.run() {
            eprintln!("{e}");
        }
    }
    result
}
