//! Desktop-only settings. Maintenance actions never enter the phone protocol.
use crate::{
    protocol::PROJECT,
    route::application::{self, Application, SELECTED},
    session::{self, State},
    update::{self, Access, Action, Check, Download, Package, VERSION},
    Result,
};
use gtk::{prelude::*, Align, Orientation, ResponseType};
use std::sync::atomic::Ordering;

pub(super) enum Finish {
    Quit,
    Maintain(Action),
    InstallZip(std::path::PathBuf),
}

impl Finish {
    pub(super) fn run(self) -> Result<()> {
        match self {
            Self::Quit => Ok(()),
            Self::Maintain(action) => action.run(),
            Self::InstallZip(folder) => crate::shortcuts::install_zip(&folder),
        }
    }
}

#[derive(Clone, Copy, PartialEq)]
enum Task {
    Shortcuts,
    Uninstall,
    Update,
}

// Keep browsers and file managers on their own libraries when GIO starts
// them directly. Flatpak delegates the same requests to the desktop portal.
async fn open_uri(uri: &str) -> Result<()> {
    let context = gio::AppLaunchContext::new();
    crate::maintenance::host_environment(|name, value| match value {
        Some(value) => context.setenv(name, value),
        None => context.unsetenv(name),
    });
    gio::AppInfo::launch_default_for_uri_future(uri, Some(&context))
        .await
        .map_err(|e| format!("Could not open {uri}. {e}"))
}

async fn show_folder(folder: &std::path::Path) -> Result<()> {
    open_uri(&gio::File::for_path(folder).uri()).await
}

fn link(uri: &str, label: &str) -> gtk::LinkButton {
    let button = gtk::LinkButton::with_label(uri, label);
    button.connect_activate_link(|button| {
        if let Some(uri) = button.uri() {
            glib::MainContext::default().spawn_local(async move {
                if let Err(error) = open_uri(&uri).await {
                    eprintln!("{error}");
                }
            });
        }
        glib::Propagation::Stop
    });
    button
}

fn menu_item(label: &str, icon: &str) -> gtk::Button {
    let image = gtk::Image::from_icon_name(Some(icon), gtk::IconSize::Menu);
    menu_row(label, &image)
}

fn menu_row(label: &str, image: &impl IsA<gtk::Widget>) -> gtk::Button {
    let item = gtk::Button::new();
    let row = gtk::Box::new(Orientation::Horizontal, 10);
    row.add(image);
    row.add(&gtk::Label::new(Some(label)));
    item.add(&row);
    item
}

fn audio_source(window: &gtk::Window, popover: &gtk::Popover, state: State) -> gtk::Button {
    let button = gtk::Button::new();
    button.set_widget_name("audio-source");
    let row = gtk::Box::new(Orientation::Horizontal, 8);
    let caption = gtk::Label::new(Some("Audio source"));
    caption.style_context().add_class("source-caption");
    row.add(&caption);
    let label = gtk::Label::new(Some("All applications"));
    label.set_xalign(1.);
    label.set_ellipsize(gtk::pango::EllipsizeMode::End);
    label.set_max_width_chars(18);
    row.pack_start(&label, true, true, 0);
    row.add(&crate::ui::symbol("go-next-symbolic", 16));
    button.add(&row);
    let idle = move || matches!(state.borrow().status(), "idle" | "warning");
    let available = idle.clone();
    let source = button.clone();
    popover.connect_show(move |_| {
        let selected = SELECTED.lock().unwrap().clone();
        let name = selected.as_ref().map_or("All applications", |a| &a.name);
        let name = crate::mixer::clean_name(name);
        label.set_text(&name);
        label.set_tooltip_text(Some(&name));
        if let Some(accessible) = source.accessible() {
            accessible.set_name(&format!("Audio source, {name}"));
        }
        source.set_sensitive(available());
        source.set_tooltip_text(Some(if source.is_sensitive() {
            "Choose all applications or one app that is playing audio."
        } else {
            "Stop playback to change the audio source."
        }));
    });
    let parent = window.downgrade();
    let popup = popover.downgrade();
    button.connect_clicked(move |_| {
        let Some(window) = parent.upgrade() else {
            return;
        };
        if let Some(popup) = popup.upgrade() {
            popup.popdown();
        }
        let idle = idle.clone();
        glib::MainContext::default().spawn_local(async move {
            let wizard = Wizard::new(&window, false);
            wizard.dialog.set_title("Audio source");
            wizard.releases.hide();
            if idle() {
                if let Some(choice) = wizard.choose_source().await {
                    // A paired phone can start playing while this dialog is open.
                    if idle() {
                        *SELECTED.lock().unwrap() = choice;
                    } else {
                        wizard
                            .page(
                                "Playback started",
                                "Stop playback to change the audio source.",
                                None,
                            )
                            .await;
                    }
                }
            } else {
                wizard
                    .page(
                        "Audio source",
                        "Stop playback to change the audio source.",
                        None,
                    )
                    .await;
            }
            wizard.dialog.close();
        });
    });
    button
}

pub fn button(
    window: &gtk::Window,
    native: &gtk::CheckButton,
    priority: &gtk::CheckButton,
    state: State,
    url: &str,
    notice: &gtk::Label,
    shortcuts_icon: &gtk::DrawingArea,
) -> (gtk::MenuButton, gtk::Button, gtk::Button) {
    let button = gtk::MenuButton::new();
    button.set_widget_name("settings-button");
    button.set_tooltip_text(Some("Settings"));
    if let Some(accessible) = button.accessible() {
        accessible.set_name("Settings");
    }
    let icon = crate::ui::symbol("emblem-system-symbolic", 22);
    button.set_image(Some(&icon));
    button.set_always_show_image(true);
    button.set_valign(Align::Center);

    let popover = gtk::Popover::new(Some(&button));
    popover.set_widget_name("settings-menu");
    popover.set_position(gtk::PositionType::Bottom);
    popover.set_constrain_to(gtk::PopoverConstraint::None);
    let content = gtk::Box::new(Orientation::Vertical, 0);
    content.set_widget_name("settings-content");
    let header = gtk::Box::new(Orientation::Horizontal, 12);
    let title = gtk::Label::new(Some("Settings"));
    title.set_widget_name("settings-title");
    header.add(&title);
    let done = gtk::Button::with_label("Done");
    done.set_widget_name("settings-done");
    let popup = popover.downgrade();
    done.connect_clicked(move |_| {
        if let Some(popup) = popup.upgrade() {
            popup.popdown();
        }
    });
    header.pack_end(&done, false, false, 0);
    content.add(&header);
    content.add(&gtk::Separator::new(Orientation::Horizontal));
    let menu = gtk::Box::new(Orientation::Vertical, 2);
    content.add(&crate::ui::scrollable(&menu, 650, 144));
    let heading = |text: &str| {
        let label = gtk::Label::new(Some(text));
        label.set_xalign(0.);
        label.style_context().add_class("section");
        label
    };
    menu.add(&heading("Privacy"));
    let share = gtk::CheckButton::with_label(crate::now::LABEL);
    crate::ui::switch_row(&share);
    share.set_widget_name("share-now-playing");
    share.set_active(state.borrow().sharing.enabled());
    let session = state.clone();
    share.connect_toggled(move |button| {
        session.borrow_mut().sharing.set_enabled(button.is_active());
    });
    menu.add(&share);
    let hint = gtk::Label::new(Some(crate::now::HINT));
    hint.set_xalign(0.);
    hint.style_context().add_class("caption");
    menu.add(&hint);
    menu.add(&gtk::Separator::new(Orientation::Horizontal));

    menu.add(&heading("Advanced capture"));
    menu.add(&audio_source(window, &popover, state.clone()));
    let low_power = gtk::CheckButton::with_label("Low power mode");
    crate::ui::switch_row(&low_power);
    low_power.set_widget_name("low-power");
    low_power.set_tooltip_text(Some("Reduce visualiser updates and encoder effort."));
    let enabled = state.borrow().low_power.clone();
    low_power.set_active(enabled.load(Ordering::Relaxed));
    low_power.connect_toggled(move |button| enabled.store(button.is_active(), Ordering::Relaxed));
    menu.add(&low_power);
    crate::ui::switch_row(native);
    menu.add(native);
    let hint = gtk::Label::new(Some(if crate::is_flatpak() {
        "Flatpak uses PulseAudio capture."
    } else {
        "Stop playback to change capture."
    }));
    hint.set_no_show_all(true);
    hint.set_xalign(0.);
    hint.style_context().add_class("caption");
    native
        .bind_property("sensitive", &hint, "visible")
        .invert_boolean()
        .sync_create()
        .build();
    menu.add(&hint);
    menu.add(&gtk::Separator::new(Orientation::Horizontal));

    menu.add(&heading("Network"));
    crate::ui::switch_row(priority);
    priority.set_widget_name("wifi-priority");
    menu.add(priority);
    let help = menu_item("Set up firewall…", "network-wireless-symbolic");
    help.set_widget_name("firewall-setup");
    let parent = window.downgrade();
    let popup = popover.downgrade();
    let status = state.clone();
    let address = crate::connection::address(url);
    let notice = notice.clone();
    refresh_notice(&notice, address);
    help.connect_clicked(move |_| {
        let Some(window) = parent.upgrade() else {
            return;
        };
        if let Some(popup) = popup.upgrade() {
            popup.popdown();
        }
        let opened = status.borrow().page_opened;
        let paired = status.borrow().counts().0 > 0;
        let notice = notice.clone();
        glib::MainContext::default().spawn_local(async move {
            let help = Wizard::new(&window, false);
            help.firewall(address, opened, paired).await;
            help.dialog.close();
            refresh_notice(&notice, address);
        });
    });
    menu.add(&help);
    menu.add(&gtk::Separator::new(Orientation::Horizontal));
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
        let folder = folder.clone();
        glib::MainContext::default().spawn_local(async move {
            if let Err(error) = show_folder(&folder).await {
                eprintln!("{error}");
            }
        });
    });
    menu.add(&logs);
    shortcuts_icon.set_widget_name("shortcuts-icon");
    for (item, task) in [
        (
            menu_row("Desktop shortcuts…", shortcuts_icon),
            Task::Shortcuts,
        ),
        (
            menu_item("Uninstall AnySpeaker…", "edit-delete-symbolic"),
            Task::Uninstall,
        ),
        (
            menu_item("Check for updates…", "view-refresh-symbolic"),
            Task::Update,
        ),
    ] {
        if task == Task::Uninstall {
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
                let wizard = Wizard::new(&window, task == Task::Uninstall);
                let action = match task {
                    Task::Shortcuts => wizard.shortcuts(Package::current()).await,
                    Task::Uninstall => wizard.uninstall().await,
                    Task::Update => wizard.upgrade().await,
                };
                match action {
                    Ok(Some(finish)) => {
                        window.set_sensitive(false);
                        state.borrow_mut().after_quit = Some(finish);
                        session::request_quit(&state);
                    }
                    Err(detail) if wizard.dialog.is_visible() => {
                        let title = if task == Task::Update {
                            "Update unavailable"
                        } else {
                            "Could not finish"
                        };
                        wizard.page(title, &detail, None).await;
                    }
                    _ => {}
                }
                wizard.dialog.close();
            });
        });
        menu.add(&item);
    }
    let version = link(PROJECT, &format!("Version {VERSION}"));
    version.set_widget_name("project-link");
    version.set_halign(Align::Center);
    version.set_tooltip_text(Some("Open hend013/AnySpeaker on GitHub"));
    menu.add(&version);
    content.show_all();
    popover.add(&content);
    button.set_popover(Some(&popover));
    (button, logs, help)
}

fn refresh_notice(label: &gtk::Label, address: Option<std::net::SocketAddrV4>) {
    let Some(address) = address else {
        return;
    };
    let label = label.downgrade();
    glib::MainContext::default().spawn_local(async move {
        let hint = gio::spawn_blocking(move || crate::firewall::pairing_hint(address))
            .await
            .ok()
            .flatten();
        if let Some(label) = label.upgrade() {
            label.set_text(
                &hint
                    .as_ref()
                    .map(|text| format!("{text}\nOpen Settings → Set up firewall."))
                    .unwrap_or_default(),
            );
            label.set_visible(hint.is_some());
        }
    });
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
        let releases = link(&format!("{PROJECT}/releases"), "View releases on GitHub ↗");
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

    // Cancel leaves the selection unchanged, including an unavailable player.
    async fn choose_source(&self) -> Option<Option<Application>> {
        let inputs = self
            .work("Audio source", "Looking for playback apps…", |_| {
                application::inputs()
            })
            .await;
        if !self.dialog.is_visible() {
            return None;
        }
        let mut apps = Vec::new();
        let detail = match inputs {
            Ok(inputs) => {
                apps.extend(inputs.into_iter().map(|i| i.app));
                "Play audio in an app before opening this list. Choose one app to stream it and adjust its volume independently. Other apps stay on the PC. Media controls and track sharing still follow the PC player.".to_owned()
            }
            Err(e) => format!("Could not list playback apps. {e}"),
        };
        let selected = SELECTED.lock().unwrap().clone();
        let unavailable = selected.as_ref().filter(|app| !apps.contains(app));
        apps.extend(unavailable.cloned());
        apps.sort_unstable();
        apps.dedup();
        let choices = gtk::ComboBoxText::new();
        choices.set_widget_name("audio-source-list");
        choices.append_text("All applications");
        let mut active = 0;
        for (i, app) in apps.iter().enumerate() {
            let id = if app.id.is_empty() {
                &app.binary
            } else {
                &app.id
            };
            let mut label = crate::mixer::clean_name(&app.name);
            if Some(app) == unavailable {
                label.push_str(" (no playback)");
            } else if !id.is_empty() && id != &app.name {
                label.push_str(" · ");
                label.push_str(&crate::mixer::clean_name(id));
            }
            choices.append_text(&label);
            if Some(app) == selected.as_ref() {
                active = i as u32 + 1;
            }
        }
        choices.set_active(Some(active));
        self.dialog.content_area().add(&choices);
        choices.show();
        if !self.page("Audio source", &detail, Some("Apply")).await {
            return None;
        }
        Some(
            choices
                .active()?
                .checked_sub(1)
                .map(|i| apps[i as usize].clone()),
        )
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

    fn copy_command(&self, command: String) {
        self.copy_button("Copy command", command);
    }

    fn copy_button(&self, label: &str, command: String) {
        let copy = gtk::Button::with_label(label);
        copy.connect_clicked(move |button| {
            let clipboard = gtk::Clipboard::get(&gtk::gdk::SELECTION_CLIPBOARD);
            clipboard.set_text(&command);
            clipboard.store();
            button.set_label("Copied");
        });
        self.dialog.content_area().add(&copy);
        copy.show();
    }

    async fn firewall(&self, address: Option<std::net::SocketAddrV4>, opened: bool, paired: bool) {
        self.dialog.set_title("Set up firewall");
        self.releases.hide();
        let guide = link(
            &format!("{PROJECT}/blob/main/docs/FIREWALL.md"),
            "Firewall guide ↗",
        );
        guide.set_halign(Align::Start);
        self.dialog.content_area().add(&guide);
        guide.show();
        let Some(address) = address else {
            self.page("Set up firewall", &crate::connection::help(opened), None)
                .await;
            return;
        };
        let title = format!("Listening on {address}");
        let plan = self
            .work(&title, "Checking your network and firewall…", move |_| {
                crate::firewall::inspect(address)
            })
            .await;
        if !self.dialog.is_visible() {
            return;
        }
        let plan = match plan {
            Ok(plan) => plan,
            Err(error) => {
                let message = format!("{error}\n\n{}", crate::connection::help(opened));
                self.page(&title, &message, None).await;
                return;
            }
        };
        self.review_firewall(&title, plan, opened, paired).await;
    }

    async fn review_firewall(
        &self,
        title: &str,
        plan: crate::firewall::Plan,
        opened: bool,
        paired: bool,
    ) {
        use crate::{
            firewall::{Mode, Ports},
            protocol::PORT,
        };
        let progress = if paired {
            "A device is paired."
        } else if opened {
            "Player page requested."
        } else {
            "No player page request yet."
        };
        let backend = match &plan.mode {
            Mode::Ufw => "UFW is active.".into(),
            Mode::Firewalld(zone) => format!("firewalld uses the {zone} zone."),
            Mode::Manual(detail) => {
                format!("{detail} Use the host terminal only if UFW is active.")
            }
        };
        let scope = &plan.scope;
        if plan.ports.protocols().is_empty() {
            self.page(title,&format!("{progress} UFW already lists access for TCP and UDP {PORT} on this network.\n\nRetry Auto on your phone. If it still falls back to Adaptive, check Wi-Fi isolation, VPN settings and other firewall rules."),None).await;
            return;
        }
        let manual = matches!(plan.mode, Mode::Manual(_));
        let detail = format!(
            "{progress} {backend}\n\nOnly allow access on a trusted network. These rules let every device on {} reach this PC through {}. They stay in place and can also match networks with the same addresses.",
            scope.subnet, scope.interface
        );
        let tcp = gtk::CheckButton::with_label(&format!(
            "Pairing and Adaptive · TCP {PORT}{}",
            if plan.ports.tcp { "" } else { " · Rule found" }
        ));
        let udp = gtk::CheckButton::with_label(&format!(
            "WebRTC · UDP {PORT}{}",
            if plan.ports.udp { "" } else { " · Rule found" }
        ));
        tcp.set_active(plan.ports.tcp && (!paired || !plan.ports.udp));
        udp.set_active(plan.ports.udp);
        tcp.set_sensitive(plan.ports.tcp);
        udp.set_sensitive(plan.ports.udp);
        for check in [&tcp, &udp] {
            self.dialog.content_area().add(check);
            check.show();
            let other = if check == &tcp {
                udp.downgrade()
            } else {
                tcp.downgrade()
            };
            let next = self.next.clone();
            check.connect_toggled(move |button| {
                next.set_sensitive(
                    button.is_active() || other.upgrade().is_some_and(|b| b.is_active()),
                )
            });
        }
        let action = if manual {
            "Show UFW command"
        } else {
            "Allow access"
        };
        if !self.page(title, &detail, Some(action)).await {
            return;
        }
        let ports = Ports {
            tcp: tcp.is_active(),
            udp: udp.is_active(),
        };
        tcp.hide();
        udp.hide();
        if manual {
            if let Ok(command) = crate::ufw::manual(scope, ports) {
                self.copy_command(command.clone());
                self.page("Review on the host PC",&format!("Check sudo ufw status first. Only add missing rules on a trusted network.\n\n{command}\n\nTo undo a rule you added, replace ‘ufw allow’ with ‘ufw delete allow’."),None).await;
            }
            return;
        }
        // The desktop authentication dialog owns cancellation until the
        // helper returns. Never report a cancelled action still in progress.
        self.dialog.set_deletable(false);
        self.cancel.hide();
        self.next.hide();
        self.title.set_text("Setting up access");
        self.body
            .set_text("Approve or cancel the request in the desktop authentication prompt.");
        self.spinner.show();
        self.spinner.start();
        let result = gio::spawn_blocking(move || plan.apply(ports)).await;
        if !self.dialog.is_visible() {
            return;
        }
        self.spinner.stop();
        self.spinner.hide();
        self.dialog.set_deletable(true);
        self.cancel.show();
        match result.unwrap_or_else(|_| Err("Check the firewall settings before retrying.".into()))
        {
            Ok(undo) => {
                let retry = if ports.udp {
                    "Scan the QR code or select Auto again on the phone to retry WebRTC."
                } else {
                    "Scan the QR code again to pair."
                };
                let detail = if undo.is_empty() {
                    format!("The selected rules already exist. {retry}")
                } else {
                    self.copy_button("Copy undo commands", undo.join("\n"));
                    format!("{retry}\n\nSave the undo commands to remove the new rules before changing networks or uninstalling.")
                };
                self.page("Firewall rules ready", &detail, None).await;
            }
            Err(error) => {
                if let Some((message, commands)) =
                    error.split_once("\n\nTo undo changes made so far, run\n")
                {
                    self.copy_button("Copy undo commands", commands.to_string());
                    self.page("Setup incomplete",&format!("{message}\n\nCopy the undo commands to remove the rules already added."),None).await;
                } else {
                    self.page("Setup incomplete", &error, None).await;
                }
            }
        }
    }

    async fn shortcuts(&self, package: Package) -> Result<Option<Finish>> {
        self.dialog.set_title("Desktop shortcuts");
        self.releases.hide();
        let image = matches!(package, Package::AppImage(_));
        let flatpak = matches!(package, Package::Flatpak);
        match &package {
            Package::Zip(folder) => {
                let install = self.page("Install for your account?",
                    "This will stop playback, restore PC audio and install this copy of AnySpeaker over any previous ZIP installation. It adds menu and desktop shortcuts, then reopens the app. On GNOME it also pins AnySpeaker to the Dash. Sign out and back in once for Quick Settings.",
                    Some("Install and restart")).await;
                return Ok(install.then(|| Finish::InstallZip(folder.clone())));
            }
            Package::Source => {
                self.page("Install for your account", "Build the release binary and run bash install.sh from the project folder to add shortcuts.", None).await;
                return Ok(None);
            }
            _ => {}
        }
        let mut detail = String::from("Add AnySpeaker to the applications menu and your desktop folder where available. On GNOME this also pins it to the Dash and sets up Quick Settings and the top-bar button.");
        if image {
            detail.push_str("\n\nKeep the AppImage in its current location. If you move it, add shortcuts again.");
        } else if flatpak {
            detail = "Flatpak already adds AnySpeaker to the applications menu. For the desktop folder, GNOME Dash, Quick Settings and top-bar button, run the optional setup command outside Flatpak.".into();
        }
        self.title.set_text("Open AnySpeaker from your desktop");
        self.body.set_text(&detail);
        self.next.set_label(if flatpak {
            "Show setup command"
        } else {
            "Add shortcuts"
        });
        let remove = gtk::Button::with_label(if flatpak {
            "Removal command"
        } else {
            "Remove shortcuts"
        });
        self.dialog
            .add_action_widget(&remove, ResponseType::Other(1));
        remove.set_visible(
            flatpak
                || (image
                    && glib::user_data_dir()
                        .join("anyspeaker-appimage/launcher.sha256")
                        .is_file()),
        );
        let removing = match self.dialog.run_future().await {
            ResponseType::Accept => false,
            ResponseType::Other(1) => true,
            _ => return Ok(None),
        };
        remove.hide();
        if flatpak {
            let command = crate::shortcuts::flatpak_command(removing);
            let message = format!("Run this command in a terminal on your desktop while the Flatpak is installed. On GNOME, sign out and back in once.\n\n{command}");
            self.body.set_selectable(true);
            self.copy_command(command);
            self.page(
                if removing {
                    "Remove extra shortcuts"
                } else {
                    "Add extra shortcuts"
                },
                &message,
                None,
            )
            .await;
        } else {
            self.next.hide();
            self.cancel.hide();
            self.spinner.show();
            self.spinner.start();
            let result =
                gio::spawn_blocking(move || crate::shortcuts::change(package, removing)).await;
            if self.dialog.is_visible() {
                self.spinner.stop();
                self.spinner.hide();
                self.cancel.show();
                let message = result.map_err(|_| "The shortcut helper stopped unexpectedly.")??;
                self.page("Desktop shortcuts", &message, None).await;
            }
        }
        Ok(None)
    }

    async fn upgrade(&self) -> Result<Option<Finish>> {
        let package = Package::current();
        let filename = package.filename();
        let mut check = self
            .work(
                "Checking for updates",
                "Looking for the latest release on GitHub…",
                move |c| Access::Public.check(c, filename),
            )
            .await?;
        if matches!(check, Check::NoAccess) {
            if matches!(package, Package::Flatpak) {
                self.page(
                    "No public release found",
                    "Open the release page in your browser to check for private releases.",
                    None,
                )
                .await;
                return Ok(None);
            }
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
                    move |c| Access::GitHubCli.check(c, filename),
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
        if matches!(package, Package::Source) || !cfg!(target_arch = "x86_64") {
            self.page(
                &title,
                "Open the release on GitHub to download the new version or rebuild from source.",
                None,
            )
            .await;
            return Ok(None);
        }
        let size = update.size();
        if matches!(package, Package::Flatpak) {
            self.releases.set_uri(&format!(
                "{PROJECT}/releases/download/v{version}/{filename}"
            ));
            self.releases
                .set_label("Download Flatpak in your browser ↗");
            let message = format!("Download the {size} bundle, quit AnySpeaker and open the file in your software manager to reinstall.");
            let quit = self.page(&title, &message, Some("Quit AnySpeaker")).await;
            return Ok(quit.then_some(Finish::Quit));
        }
        if !self.page(&title, &format!("You’re running {VERSION}. The Linux update is {size}. You can keep listening while it downloads."), Some("Download update")).await {
            return Ok(None);
        }
        let download = self
            .work(
                "Downloading update",
                &format!("AnySpeaker will verify the {size} download against GitHub’s checksum."),
                move |c| update.download(c),
            )
            .await?;
        match download {
            Download::Installer(action) => {
                let ready = self.page(
                    &format!("Ready to install {version}"),
                    "The download matches GitHub’s checksum. AnySpeaker will stop playback, restore PC audio and restart with a new pairing link.",
                    Some("Install and restart"),
                ).await;
                Ok(ready.then_some(Finish::Maintain(action)))
            }
            Download::File { name, bytes } => {
                let next = if matches!(package, Package::AppImage(_)) {
                    "Replace your AppImage with the new one and mark it executable."
                } else {
                    "Extract the ZIP, then open AnySpeaker or run install.sh."
                };
                let message = format!("{name} matches GitHub’s checksum. {next}");
                if !self
                    .page(
                        "Download verified",
                        &message,
                        Some("Save to Downloads and quit"),
                    )
                    .await
                {
                    return Ok(None);
                }
                let folder = self
                    .work("Saving update", "Writing to Downloads…", move |c| {
                        update::save(&name, &bytes, c)
                    })
                    .await?;
                show_folder(&folder).await?;
                Ok(Some(Finish::Quit))
            }
        }
    }

    async fn uninstall(&self) -> Result<Option<Finish>> {
        match Package::current() {
            Package::Installed => {
                let confirmed = self.page(
                    "Uninstall AnySpeaker?",
                    "This will stop playback, restore PC audio and remove the app and its launcher from your account. Saved diagnostics and firewall settings will stay in place.",
                    Some("Uninstall"),
                ).await;
                Ok(confirmed.then_some(Finish::Maintain(Action::Uninstall)))
            }
            Package::Flatpak => {
                let command = format!("flatpak uninstall --user {}", crate::FLATPAK_ID);
                self.body.set_selectable(true);
                let message = format!("If you added extra shortcuts, remove them first in Desktop shortcuts. Then quit AnySpeaker and use your software manager or run this command in a terminal.\n\n{command}");
                self.copy_command(command);
                let quit = self
                    .page("Remove the Flatpak", &message, Some("Quit AnySpeaker"))
                    .await;
                Ok(quit.then_some(Finish::Quit))
            }
            Package::AppImage(path) | Package::Zip(path) => {
                let folder = path.parent().ok_or("Could not find the app folder.")?;
                let shortcuts = if glib::user_data_dir()
                    .join("anyspeaker-appimage/launcher.sha256")
                    .is_file()
                    && path.is_file()
                {
                    "Remove any AppImage shortcuts in Desktop shortcuts first. "
                } else {
                    ""
                };
                let message = format!("{shortcuts}After quitting, delete this copy. Saved diagnostics and firewall settings will stay in place.\n\n{}", path.display());
                if !self
                    .page("Remove AnySpeaker", &message, Some("Show folder and quit"))
                    .await
                {
                    return Ok(None);
                }
                show_folder(folder).await?;
                Ok(Some(Finish::Quit))
            }
            Package::Source => {
                self.page("No installation record", "Open the installed app to remove it. This copy and any separate installation will stay in place.", None).await;
                Ok(None)
            }
        }
    }
}

#[test]
#[ignore = "run with bash tests/desktop.sh and an isolated audio server"]
fn capture_settings() {
    let runtime = std::env::var("ANYSPEAKER_TEST_RUNTIME").unwrap();
    assert_eq!(
        std::env::var("PULSE_SERVER").unwrap(),
        format!("unix:{runtime}/pulse/native")
    );
    gtk::init().unwrap();
    let parent = gtk::Window::new(gtk::WindowType::Toplevel);
    let state = State::default();
    let native = crate::ui::direct_capture_option();
    let (settings, _, _) = button(
        &parent,
        &native,
        &crate::ui::wifi_priority_option(),
        state.clone(),
        "http://127.0.0.1/",
        &gtk::Label::new(None),
        &gtk::DrawingArea::new(),
    );
    parent.add(&settings);
    let menu = native.parent().unwrap().downcast::<gtk::Box>().unwrap();
    let power = menu
        .children()
        .into_iter()
        .find(|w| w.widget_name() == "low-power")
        .unwrap()
        .downcast::<gtk::CheckButton>()
        .unwrap();
    assert!(!power.is_active());
    native.set_sensitive(false);
    assert!(power.is_sensitive());
    power.set_active(true);
    assert!(state.borrow().low_power.load(Ordering::Relaxed));
    power.set_active(false);
    assert!(!state.borrow().low_power.load(Ordering::Relaxed));

    // A temporarily closed player must stay selected until an explicit change.
    *SELECTED.lock().unwrap() = Some(Application {
        name: "Test player".into(),
        id: "org.test.Player".into(),
        binary: "test".into(),
    });
    glib::MainContext::default().block_on(async {
        let wizard = Wizard::new(&parent, false);
        let dialog = wizard.dialog.clone();
        let chooser = glib::MainContext::default().spawn_local(async move {
            loop {
                glib::timeout_future(std::time::Duration::from_millis(10)).await;
                if let Some(list) = dialog
                    .content_area()
                    .children()
                    .into_iter()
                    .find_map(|w| w.downcast::<gtk::ComboBoxText>().ok())
                {
                    let selected = list.active_text().unwrap();
                    list.set_active(Some(0));
                    dialog.response(ResponseType::Accept);
                    return selected;
                }
            }
        });
        assert_eq!(wizard.choose_source().await, Some(None));
        assert!(chooser.await.unwrap().starts_with("Test player"));
        wizard.dialog.close();
    });
    *SELECTED.lock().unwrap() = None;

    // No pairing, audio or animation timer is running to drive shutdown.
    assert!(!state.borrow().needs_poll());
    let monitor = crate::monitor_session(&state);
    glib::idle_add_local_once(move || session::request_quit(&state));
    gtk::main();
    monitor.abort();
}

#[test]
#[ignore = "run with bash tests/desktop.sh on a graphical desktop"]
fn shortcut_dialog() {
    gtk::init().unwrap();
    let parent = gtk::Window::new(gtk::WindowType::Toplevel);
    glib::MainContext::default().block_on(async {
        for package in [
            Package::Installed,
            Package::AppImage("test.AppImage".into()),
            Package::Zip("test".into()),
        ] {
            let wizard = Wizard::new(&parent, false);
            let cancel = wizard.cancel.clone();
            glib::idle_add_local_once(move || cancel.emit_clicked());
            assert!(wizard.shortcuts(package).await.unwrap().is_none());
            wizard.dialog.close();
        }
        let wizard = Wizard::new(&parent, false);
        let next = wizard.next.clone();
        glib::idle_add_local_once(move || next.emit_clicked());
        let zip = match Package::current() {
            Package::Zip(folder) => folder,
            _ => "extracted ZIP".into(),
        };
        let finish = wizard.shortcuts(Package::Zip(zip.clone())).await.unwrap();
        assert!(matches!(finish, Some(Finish::InstallZip(folder)) if folder == zip));
        wizard.dialog.close();

        // Simulate TCP already allowed and a missing WebRTC rule. Closing
        // the review must never reach the host authorization path.
        let wizard = Wizard::new(&parent, false);
        let review = wizard.dialog.clone();
        let next = wizard.next.clone();
        let display = wizard.body.clone();
        let inspect = glib::MainContext::default().spawn_local(async move {
            glib::timeout_future(std::time::Duration::from_millis(60)).await;
            let checks: Vec<_> = review
                .content_area()
                .children()
                .into_iter()
                .filter_map(|c| c.downcast::<gtk::CheckButton>().ok())
                .collect();
            assert_eq!(checks.len(), 2);
            assert!(!checks[0].is_sensitive() && !checks[0].is_active());
            assert!(checks[1].is_sensitive() && checks[1].is_active());
            assert!(display.text().contains("192.168.1.0/24"));
            assert!(display.text().contains("wlan0"));
            assert_eq!(next.label().as_deref(), Some("Allow access"));
            checks[1].set_active(false);
            assert!(!next.is_sensitive());
            review.response(ResponseType::Cancel);
        });
        let plan = crate::firewall::Plan {
            scope: crate::lan_scope::Scope {
                interface: "wlan0".into(),
                address: "192.168.1.8".parse().unwrap(),
                subnet: "192.168.1.0/24".into(),
            },
            mode: crate::firewall::Mode::Ufw,
            ports: crate::firewall::Ports {
                tcp: false,
                udp: true,
            },
        };
        wizard
            .review_firewall("Listening on 192.168.1.8:8090", plan, true, true)
            .await;
        inspect.await.unwrap();
        wizard.dialog.close();

        // Both actions only display a command. No host command runs here.
        for remove in [false, true] {
            let wizard = Wizard::new(&parent, false);
            let dialog = wizard.dialog.clone();
            glib::idle_add_local_once(move || {
                dialog.response(if remove {
                    ResponseType::Other(1)
                } else {
                    ResponseType::Accept
                });
                glib::idle_add_local_once(move || dialog.response(ResponseType::Cancel));
            });
            assert!(wizard.shortcuts(Package::Flatpak).await.unwrap().is_none());
            assert!(wizard
                .body
                .text()
                .ends_with(&crate::shortcuts::flatpak_command(remove)));
            wizard.dialog.close();
        }
    });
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
