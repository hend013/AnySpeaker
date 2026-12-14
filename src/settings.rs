//! Desktop-only settings. Maintenance actions never enter the phone protocol.
use crate::{
    protocol::PROJECT,
    session::{self, State},
    update::{self, Access, Action, Check, VERSION},
    Result,
};
use gtk::{prelude::*, Align, Orientation, ResponseType};

fn menu_item(label: &str, icon: &str) -> gtk::Button {
    let item = gtk::Button::new();
    let row = gtk::Box::new(Orientation::Horizontal, 10);
    row.add(&gtk::Image::from_icon_name(Some(icon), gtk::IconSize::Menu));
    row.add(&gtk::Label::new(Some(label)));
    item.add(&row);
    item
}

pub fn button(
    window: &gtk::Window,
    native: &gtk::CheckButton,
    state: State,
    url: &str,
) -> (gtk::MenuButton, gtk::Button) {
    let button = gtk::MenuButton::new();
    button.set_widget_name("settings-button");
    button.set_tooltip_text(Some("Settings"));
    if let Some(accessible) = button.accessible() {
        accessible.set_name("Settings");
    }
    let icon = gtk::Image::from_icon_name(Some("emblem-system-symbolic"), gtk::IconSize::Button);
    icon.set_pixel_size(18);
    button.set_image(Some(&icon));
    button.set_always_show_image(true);
    button.set_valign(Align::Center);

    let popover = gtk::Popover::new(Some(&button));
    popover.set_widget_name("settings-menu");
    popover.set_position(gtk::PositionType::Bottom);
    popover.set_constrain_to(gtk::PopoverConstraint::None);
    let menu = gtk::Box::new(Orientation::Vertical, 4);
    menu.set_border_width(10);
    let heading = |text: &str| {
        let label = gtk::Label::new(Some(text));
        label.set_xalign(0.);
        label.style_context().add_class("section");
        label
    };
    menu.add(&heading("Advanced capture"));
    menu.add(native);
    let hint = gtk::Label::new(Some("Stop playback to change capture."));
    hint.set_no_show_all(true);
    hint.style_context().add_class("caption");
    native
        .bind_property("sensitive", &hint, "visible")
        .invert_boolean()
        .sync_create()
        .build();
    menu.add(&hint);
    menu.add(&gtk::Separator::new(Orientation::Horizontal));

    menu.add(&heading("AnySpeaker"));
    let help = menu_item("Connection help…", "network-wireless-symbolic");
    let parent = window.downgrade();
    let popup = popover.downgrade();
    let status = state.clone();
    let address = crate::connection::address(url);
    help.connect_clicked(move |_| {
        let Some(window) = parent.upgrade() else {
            return;
        };
        if let Some(popup) = popup.upgrade() {
            popup.popdown();
        }
        let detail = crate::connection::help(status.borrow().page_opened);
        let title = address
            .map(|a| format!("Listening on {a}"))
            .unwrap_or_else(|| "Connection help".into());
        glib::MainContext::default().spawn_local(async move {
            let help = Wizard::new(&window, false);
            help.dialog.set_title("Connection help");
            help.releases.hide();
            help.page(&title, &detail, None).await;
            help.dialog.close();
        });
    });
    menu.add(&help);
    let folder = session::diagnostics_directory();
    let logs = menu_item("Open diagnostics folder", "folder-open-symbolic");
    logs.set_widget_name("open-diagnostics");
    logs.set_sensitive(folder.join(crate::report::FILE).is_file());
    logs.set_tooltip_text(Some(
        "Available after you share a playback report from your phone.",
    ));
    let popup = popover.downgrade();
    logs.connect_clicked(move |_| {
        if let Some(popover) = popup.upgrade() {
            popover.popdown();
        }
        gio::AppInfo::launch_default_for_uri_async(
            &gio::File::for_path(&folder).uri(),
            None::<&gio::AppLaunchContext>,
            None::<&gio::Cancellable>,
            |result| {
                if let Err(e) = result {
                    eprintln!("Could not open diagnostics folder: {e}");
                }
            },
        );
    });
    menu.add(&logs);
    menu.add(&gtk::Separator::new(Orientation::Horizontal));
    for (label, icon, remove) in [
        ("Uninstall AnySpeaker…", "edit-delete-symbolic", true),
        ("Check for updates…", "view-refresh-symbolic", false),
    ] {
        let item = menu_item(label, icon);
        if remove {
            item.style_context().add_class("remove");
        }
        let parent = window.downgrade();
        let popup = popover.downgrade();
        let state = state.clone();
        item.connect_clicked(move |_| {
            let Some(window) = parent.upgrade() else {
                return;
            };
            if let Some(popover) = popup.upgrade() {
                popover.popdown();
            }
            let state = state.clone();
            glib::MainContext::default().spawn_local(async move {
                let wizard = Wizard::new(&window, remove);
                let action = if remove {
                    wizard.uninstall().await
                } else {
                    wizard.upgrade().await
                };
                match action {
                    Ok(Some(action)) => {
                        window.set_sensitive(false);
                        state.borrow_mut().after_quit = Some(action);
                        session::request_quit(&state);
                    }
                    Err(detail) if wizard.dialog.is_visible() => {
                        wizard.page("Update unavailable", &detail, None).await;
                    }
                    _ => {}
                }
                wizard.dialog.close();
            });
        });
        menu.add(&item);
    }
    let version = gtk::LinkButton::with_label(PROJECT, &format!("Version {VERSION}"));
    version.set_widget_name("project-link");
    version.set_halign(Align::Center);
    version.set_tooltip_text(Some("Open hend013/AnySpeaker on GitHub"));
    menu.add(&version);
    menu.show_all();
    popover.add(&menu);
    button.set_popover(Some(&popover));
    (button, logs)
}

struct Wizard {
    dialog: gtk::Dialog,
    title: gtk::Label,
    body: gtk::Label,
    spinner: gtk::Spinner,
    releases: gtk::LinkButton,
    cancel: gtk::Button,
    next: gtk::Button,
}

impl Wizard {
    fn new(parent: &gtk::Window, remove: bool) -> Self {
        let dialog = gtk::Dialog::with_buttons(
            Some(if remove {
                "Uninstall AnySpeaker"
            } else {
                "AnySpeaker updates"
            }),
            Some(parent),
            gtk::DialogFlags::MODAL | gtk::DialogFlags::DESTROY_WITH_PARENT,
            &[],
        );
        dialog.set_widget_name("maintenance");
        dialog.set_resizable(false);
        let content = dialog.content_area();
        content.set_spacing(12);
        content.set_border_width(18);
        let title = gtk::Label::new(None);
        title.set_widget_name("maintenance-title");
        let body = gtk::Label::new(None);
        for label in [&title, &body] {
            label.set_xalign(0.);
            label.set_line_wrap(true);
            label.set_line_wrap_mode(gtk::pango::WrapMode::WordChar);
            label.set_max_width_chars(42);
            label.set_size_request(320, -1);
            content.add(label);
        }
        let spinner = gtk::Spinner::new();
        spinner.set_size_request(24, 24);
        content.add(&spinner);
        let releases = gtk::LinkButton::with_label(
            &format!("{PROJECT}/releases"),
            "View releases on GitHub ↗",
        );
        releases.set_halign(Align::Start);
        content.add(&releases);
        let cancel = gtk::Button::with_label("Cancel");
        let next = gtk::Button::new();
        next.style_context()
            .add_class(if remove { "remove" } else { "proceed" });
        dialog.add_action_widget(&cancel, ResponseType::Cancel);
        dialog.add_action_widget(&next, ResponseType::Accept);
        dialog.show_all();
        releases.set_visible(!remove);
        spinner.hide();
        Self {
            dialog,
            title,
            body,
            spinner,
            releases,
            cancel,
            next,
        }
    }

    async fn page(&self, title: &str, body: &str, next: Option<&str>) -> bool {
        self.title.set_text(title);
        self.body.set_text(body);
        self.cancel
            .set_label(if next.is_some() { "Cancel" } else { "Close" });
        self.next.set_visible(next.is_some());
        self.next.set_label(next.unwrap_or_default());
        self.cancel.grab_focus();
        self.dialog.run_future().await == ResponseType::Accept
    }

    async fn work<T: Send + 'static>(
        &self,
        title: &str,
        detail: &str,
        work: impl FnOnce(&gio::Cancellable) -> Result<T> + Send + 'static,
    ) -> Result<T> {
        self.title.set_text(title);
        self.body.set_text(detail);
        self.next.hide();
        self.spinner.show();
        self.spinner.start();
        let cancel = gio::Cancellable::new();
        let token = cancel.clone();
        let handler = self.dialog.connect_response(move |dialog, _| {
            token.cancel();
            dialog.hide();
        });
        let token = cancel.clone();
        let result = gio::spawn_blocking(move || work(&token)).await;
        // Closing the dialog from its title bar also destroys its handlers.
        if cancel.is_cancelled() {
            return Err("Cancelled".into());
        }
        self.dialog.disconnect(handler);
        self.spinner.stop();
        self.spinner.hide();
        result.map_err(|_| "The update check failed.")?
    }

    async fn upgrade(&self) -> Result<Option<Action>> {
        let mut check = self
            .work(
                "Checking for updates",
                "Looking for the latest release on GitHub…",
                |c| Access::Public.check(c),
            )
            .await?;
        if matches!(check, Check::NoAccess) {
            if !self.page(
                "Check with your GitHub account?",
                "GitHub didn’t return a public release. For a private project, AnySpeaker can use your signed-in GitHub CLI to check for updates and download them.",
                Some("Use GitHub CLI"),
            ).await {
                return Ok(None);
            }
            check = self
                .work(
                    "Checking for updates",
                    "Looking for releases with GitHub CLI…",
                    |c| Access::GitHubCli.check(c),
                )
                .await?;
        }
        let update = match check {
            Check::NoAccess => return Err("GitHub could not find a release.".into()),
            Check::Current(latest) => {
                self.page("You’re up to date", &format!("You’re running AnySpeaker {VERSION}. The latest GitHub release is {latest}."), None).await;
                return Ok(None);
            }
            Check::Available(update) => update,
        };
        let version = update.version.clone();
        let title = format!("AnySpeaker {version} is available");
        self.releases
            .set_uri(&format!("{PROJECT}/releases/tag/v{version}"));
        if !update::installed() || !cfg!(target_arch = "x86_64") {
            self.page(&title, "This copy isn’t an installed Linux x64 app. Open the release on GitHub for installation instructions.", None).await;
            return Ok(None);
        }
        let size = update.size();
        if !self.page(&title, &format!("You’re running {VERSION}. The Linux update is {size}. You can keep listening while it downloads."), Some("Download update")).await {
            return Ok(None);
        }
        let action = self
            .work(
                "Downloading update",
                &format!("AnySpeaker will verify the {size} download against GitHub’s checksum."),
                move |c| update.download(c),
            )
            .await?;
        let ready = self.page(
            &format!("Ready to install {version}"),
            "The download matches GitHub’s checksum. AnySpeaker will stop playback, restore PC audio and restart with a new pairing link.",
            Some("Install and restart"),
        ).await;
        Ok(ready.then_some(action))
    }

    async fn uninstall(&self) -> Result<Option<Action>> {
        if !update::installed() {
            self.page("No installation record", "Open the installed app to remove it. This copy and any separate installation will stay in place.", None).await;
            return Ok(None);
        }
        let confirmed = self.page(
            "Uninstall AnySpeaker?",
            "This will stop playback, restore PC audio and remove the app and its launcher from your account. Saved diagnostics and firewall settings will stay in place.",
            Some("Uninstall"),
        ).await;
        Ok(confirmed.then_some(Action::Uninstall))
    }
}

#[test]
#[ignore = "run with bash tests/desktop.sh on a graphical desktop"]
fn cancel_update() {
    use std::time::{Duration, Instant};
    gtk::init().unwrap();
    let parent = gtk::Window::new(gtk::WindowType::Toplevel);
    glib::MainContext::default().block_on(async {
        for close in [false, true] {
            let wizard = Wizard::new(&parent, false);
            let dialog = wizard.dialog.clone();
            glib::idle_add_local_once(move || {
                if close {
                    dialog.close();
                } else {
                    dialog.response(ResponseType::Cancel);
                }
            });
            let result = wizard
                .work("Checking for updates", "Test", |cancel| {
                    let start = Instant::now();
                    while !cancel.is_cancelled() && start.elapsed() < Duration::from_secs(2) {
                        std::thread::sleep(Duration::from_millis(10));
                    }
                    Ok(())
                })
                .await;
            assert_eq!(result.unwrap_err(), "Cancelled");
            assert!(!wizard.dialog.is_visible());
            wizard.dialog.close();
        }
    });
}
