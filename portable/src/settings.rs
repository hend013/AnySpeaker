//! Desktop maintenance is reachable only through local UI actions.
use crate::{
    connection,
    palette::Palette,
    protocol::PROJECT,
    release::{Access, Check, VERSION},
    server::{Control, Preferences, Status},
    update::{self, Download},
    Result,
};
use eframe::egui::{self, Button, RichText};
use std::future::Future;
use std::{
    path::{Path, PathBuf},
    process::Command,
};
use tokio::{sync::oneshot, task::JoinHandle};

#[derive(Default)]
pub struct Settings {
    page: Option<Page>,
}

enum Page {
    Help,
    Remove,
    Check(Check),
    Ready(Download),
    Saved(PathBuf),
    Busy(Job),
    Message(String, String),
}

struct Job {
    title: &'static str,
    result: oneshot::Receiver<Result<Page>>,
    task: JoinHandle<()>,
}

impl Drop for Job {
    fn drop(&mut self) {
        self.task.abort();
    }
}

fn work(title: &'static str, run: impl Future<Output = Result<Page>> + Send + 'static) -> Page {
    let (sender, result) = oneshot::channel();
    let task = tokio::spawn(async move {
        let _ = sender.send(run.await);
    });
    Page::Busy(Job {
        title,
        result,
        task,
    })
}

fn check(access: Access) -> Page {
    work("Checking GitHub for updates…", async move {
        update::check(access).await.map(Page::Check)
    })
}

fn open_folder(path: &Path) -> Result<()> {
    Command::new("xdg-open")
        .arg(path)
        .spawn()
        .map(|_| ())
        .map_err(|e| e.to_string())
}

fn quit(ctx: &egui::Context, control: &Control) {
    control.stop(true);
    ctx.send_viewport_cmd(egui::ViewportCommand::Close);
}

fn removal(ui: &mut egui::Ui, control: &Control, p: &Palette) -> Result<()> {
    ui.heading("Uninstall AnySpeaker?");
    ui.label("Playback will stop. Saved diagnostics and firewall settings will stay in place.");
    if update::installed() {
        ui.label("Remove the app and launcher installed for your account.");
        if crate::theme::action(
            ui,
            "Uninstall",
            [112., 34.],
            [p.danger, p.danger_hover, p.on_danger],
        )
        .clicked()
        {
            control.schedule(crate::maintenance::Action::Uninstall);
            quit(ui.ctx(), control);
        }
    } else if crate::is_flatpak() {
        ui.label(
            "Remove the app in your software manager, or run this in a terminal after quitting.",
        );
        let command = format!("flatpak uninstall --user {}", crate::FLATPAK_ID);
        ui.monospace(&command);
        if ui.button("Copy command").clicked() {
            ui.ctx().copy_text(command);
        }
        if ui.button("Quit AnySpeaker").clicked() {
            quit(ui.ctx(), control);
        }
    } else {
        ui.label("Delete the AppImage or extracted portable copy after quitting.");
        if ui.button("Show folder and quit").clicked() {
            let file = std::env::var_os("APPIMAGE")
                .map(PathBuf::from)
                .or_else(|| std::env::current_exe().ok())
                .ok_or("Could not find the app.")?;
            open_folder(file.parent().ok_or("Could not find the app folder.")?)?;
            quit(ui.ctx(), control);
        }
    }
    Ok(())
}

fn advanced(ui: &mut egui::Ui, prefs: &mut Preferences, playing: bool) {
    ui.strong("Advanced capture");
    ui.add_enabled_ui(!playing, |ui| {
        if !crate::is_flatpak() {
            ui.checkbox(&mut prefs.capture.direct, "Direct PipeWire capture")
                .on_hover_text("Use pw-record to read the AnySpeaker output.");
        }
        ui.label(RichText::new(prefs.capture.name()).weak());
    });
    if playing {
        ui.small("Stop playback to change capture.");
    }
}

impl Settings {
    pub fn menu(
        &mut self,
        ui: &mut egui::Ui,
        prefs: &mut Preferences,
        playing: bool,
        control: &crate::server::Control,
    ) {
        ui.menu_button(RichText::new("⚙").size(21.), |ui| {
            ui.set_min_width(215.);
            ui.spacing_mut().item_spacing.y = 6.;
            ui.strong("Privacy");
            let mut sharing = control.sharing_enabled();
            if ui.checkbox(&mut sharing, crate::now::LABEL).changed() {
                control.share_now_playing(sharing);
            }
            ui.small(crate::now::HINT);
            ui.separator();
            advanced(ui, prefs, playing);
            ui.separator();
            ui.strong("AnySpeaker");
            if ui.button("Connection help…").clicked() {
                self.page = Some(Page::Help);
                ui.close();
            }
            let folder = crate::directory().filter(|dir| dir.join(crate::report::FILE).is_file());
            if ui
                .add_enabled(folder.is_some(), Button::new("Open diagnostics folder"))
                .on_disabled_hover_text("Share a playback report from your phone first.")
                .clicked()
            {
                if let Some(path) = folder {
                    if let Err(e) = open_folder(&path) {
                        self.page = Some(Page::Message("Could not open diagnostics".into(), e));
                    }
                }
                ui.close();
            }
            ui.separator();
            if ui.button("Uninstall AnySpeaker…").clicked() {
                self.page = Some(Page::Remove);
                ui.close();
            }
            if ui
                .button("Check for updates…")
                .on_hover_text("Contact GitHub for the latest stable release.")
                .clicked()
            {
                self.page = Some(check(Access::Public));
                ui.close();
            }
            ui.separator();
            if ui
                .hyperlink_to(format!("Version {VERSION}"), PROJECT)
                .clicked()
            {
                ui.close();
            }
        })
        .response
        .on_hover_text("Settings");
    }

    pub fn show(
        &mut self,
        ctx: &egui::Context,
        control: &Control,
        state: &Status,
        link: &Result<String>,
        palette: &Palette,
    ) {
        let Some(mut page) = self.page.take() else {
            return;
        };
        if let Page::Busy(job) = &mut page {
            use oneshot::error::TryRecvError;
            match job.result.try_recv() {
                Ok(Ok(result)) => page = result,
                Ok(Err(e)) => page = Page::Message("Update unavailable".into(), e),
                Err(TryRecvError::Closed) => {
                    page = Page::Message("Update interrupted".into(), "Try again later.".into())
                }
                Err(TryRecvError::Empty) => {}
            }
        }
        let modal = egui::Modal::new(egui::Id::unique("settings-dialog"))
            .frame(
                egui::Frame::popup(&ctx.global_style())
                    .inner_margin(16.)
                    .corner_radius(14.),
            )
            .show(ctx, |ui| {
                ui.set_width(296.);
                ui.spacing_mut().item_spacing.y = 10.;
                let result = egui::ScrollArea::vertical()
                    .max_height((ctx.content_rect().height() - 115.).max(120.))
                    .auto_shrink([false, true])
                    .show(ui, |ui| {
                        content(ui, &mut page, control, state, link, palette)
                    })
                    .inner;
                ui.separator();
                let dismiss = if matches!(
                    page,
                    Page::Message(..) | Page::Help | Page::Check(Check::Current(_))
                ) {
                    "Close"
                } else {
                    "Cancel"
                };
                if ui.button(dismiss).clicked() {
                    ui.close();
                }
                result
            });
        if !modal.should_close() {
            self.page = Some(match modal.inner {
                Ok(()) => page,
                Err(detail) => Page::Message("Could not finish".into(), detail),
            });
        }
    }
}

fn content(
    ui: &mut egui::Ui,
    page: &mut Page,
    control: &Control,
    state: &Status,
    link: &Result<String>,
    palette: &Palette,
) -> Result<()> {
    match page {
        Page::Help => {
            ui.heading("Connection help");
            if let Some(address) = link.as_ref().ok().and_then(|url| connection::address(url)) {
                ui.strong(format!("Listening on {address}"));
                ui.label(connection::help(state.page_opened));
            } else {
                ui.label("No local listener. Connect to private Wi-Fi or Ethernet, close other copies of AnySpeaker and reopen the app.");
            }
        }
        Page::Remove => removal(ui, control, palette)?,
        Page::Message(title, body) => {
            ui.heading(&*title);
            ui.label(&*body);
            ui.hyperlink_to("View releases on GitHub", format!("{PROJECT}/releases"));
        }
        Page::Busy(job) => {
            ui.heading(job.title);
            ui.spinner();
            ui.label("You can keep listening.");
        }
        Page::Check(Check::NoAccess) => {
            ui.heading("No public release found");
            if crate::is_flatpak() {
                ui.label("Check the release page in your browser. Flatpak cannot use GitHub CLI on your computer.");
            } else {
                ui.label("If this project is private, AnySpeaker can check for updates using your signed-in GitHub CLI.");
            }
            if !crate::is_flatpak() && ui.button("Use GitHub CLI").clicked() {
                *page = check(Access::GitHubCli);
            }
            ui.hyperlink_to("View releases on GitHub", format!("{PROJECT}/releases"));
        }
        Page::Check(Check::Current(latest)) => {
            ui.heading("You’re up to date");
            ui.label(format!(
                "You’re running AnySpeaker {VERSION}. The latest stable release is {latest}."
            ));
        }
        Page::Check(Check::Available(update)) => {
            ui.heading(format!("AnySpeaker {} is available", update.version));
            ui.label(format!("Installed version {VERSION}"));
            ui.label(format!(
                "{} · {:.1} MB",
                update.asset.name,
                update.asset.size as f64 / 1_000_000.
            ));
            ui.hyperlink_to(
                "Release notes",
                format!("{PROJECT}/releases/tag/v{}", update.version),
            );
            if crate::is_flatpak() {
                ui.label("Download the bundle in your browser, quit AnySpeaker and open the file with your software manager to reinstall.");
                ui.hyperlink_to(
                    "Download Flatpak",
                    format!(
                        "{PROJECT}/releases/download/v{}/{}",
                        update.version, update.asset.name
                    ),
                );
                if ui.button("Quit AnySpeaker").clicked() {
                    quit(ui.ctx(), control);
                }
            } else if ui.button("Download update").clicked() {
                let update = update.clone();
                *page = work("Downloading and verifying…", async move {
                    update::download(update).await.map(Page::Ready)
                });
            }
        }
        Page::Ready(Download::Installer(_)) => {
            ui.heading("Ready to install");
            ui.label("The checksum matches. Playback will stop, computer audio will return and the updated app will restart with a new link.");
            if ui.button("Install and restart").clicked() {
                let Page::Ready(Download::Installer(action)) = std::mem::replace(page, Page::Help)
                else {
                    unreachable!()
                };
                control.schedule(action);
                quit(ui.ctx(), control);
            }
        }
        Page::Ready(Download::File { name, .. }) => {
            ui.heading("Download verified");
            ui.label(format!("{name} matches GitHub’s SHA-256 checksum."));
            ui.label(if update::filename().ends_with(".AppImage") {
                "Replace your AppImage with the new one, mark it executable and open it."
            } else {
                "Extract the new archive, then open the portable app or run install.sh."
            });
            if ui.button("Save to Downloads and quit").clicked() {
                let Page::Ready(Download::File { name, bytes }) =
                    std::mem::replace(page, Page::Help)
                else {
                    unreachable!()
                };
                *page = work("Saving update…", async move {
                    let file = tokio::task::spawn_blocking(move || update::save(&name, &bytes))
                        .await
                        .map_err(|_| "Could not save update.")??;
                    Ok(Page::Saved(file))
                });
            }
        }
        Page::Saved(file) => {
            open_folder(file.parent().ok_or("Could not open Downloads.")?)?;
            quit(ui.ctx(), control);
        }
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;
    #[tokio::test]
    async fn cancel_stops_background_work() {
        let (started, ready) = oneshot::channel();
        let (alive, dropped) = oneshot::channel::<()>();
        let page = work("Test", async move {
            started.send(()).unwrap();
            let result = std::future::pending().await;
            drop(alive);
            result
        });
        ready.await.unwrap();
        drop(page);
        assert!(
            tokio::time::timeout(std::time::Duration::from_secs(1), dropped)
                .await
                .unwrap()
                .is_err()
        );
    }
}
