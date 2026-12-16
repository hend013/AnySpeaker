//! The active listener controls one already-running Linux media player.
//! All D-Bus calls run on a worker, away from audio and WebSocket dispatch.
use gio::glib::{
    variant::{ObjectPath, ToVariant},
    Variant,
};
use std::{
    collections::HashMap,
    sync::Arc,
    time::{Duration, Instant},
};

const PATH: &str = "/org/mpris/MediaPlayer2";
const INTERFACE: &str = "org.mpris.MediaPlayer2.Player";
const ROOT_INTERFACE: &str = "org.mpris.MediaPlayer2";
const NO_TRACK: &str = "/org/mpris/MediaPlayer2/TrackList/NoTrack";
type Properties = HashMap<String, Variant>;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Action {
    Status,
    PlayPause,
    Play,
    Pause,
    Previous,
    Next,
}

// Media controls work even when sharing is off. Keep this reply limited to
// capabilities and playback state regardless of the privacy setting.
#[derive(Debug, Default, serde::Serialize)]
pub struct Status {
    pub available: bool,
    pub playing: bool,
    pub paused: bool,
    pub previous: bool,
    pub next: bool,
    pub toggle: bool,
    pub error: Option<&'static str>,
}

#[derive(Default)]
pub struct Player {
    selected: Option<Target>,
}

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum State {
    Stopped,
    Paused,
    Playing,
}

impl State {
    fn read(properties: &Properties) -> Option<Self> {
        match properties.get("PlaybackStatus")?.str()? {
            "Playing" => Some(Self::Playing),
            "Paused" => Some(Self::Paused),
            "Stopped" => Some(Self::Stopped),
            _ => None,
        }
    }
}

fn can(properties: &Properties, key: &str) -> bool {
    properties.get(key).and_then(Variant::get::<bool>) == Some(true)
}

struct Controls {
    state: State,
    play: bool,
    pause: bool,
    previous: bool,
    next: bool,
}

impl Controls {
    fn read(properties: &Properties) -> Option<Self> {
        if !can(properties, "CanControl") {
            return None;
        }
        Some(Self {
            state: State::read(properties)?,
            play: can(properties, "CanPlay"),
            pause: can(properties, "CanPause"),
            previous: can(properties, "CanGoPrevious"),
            next: can(properties, "CanGoNext"),
        })
    }

    fn method(&self, action: Action) -> Option<&'static str> {
        match action {
            Action::PlayPause if self.state != State::Playing && !self.play => None,
            Action::PlayPause if self.pause => Some("PlayPause"),
            // MPRIS PlayPause requires CanPause even for a stopped stream.
            Action::PlayPause if self.state != State::Playing && self.play => Some("Play"),
            Action::Play if self.play => Some("Play"),
            Action::Pause if self.pause => Some("Pause"),
            Action::Previous if self.previous => Some("Previous"),
            Action::Next if self.next => Some("Next"),
            _ => None,
        }
    }

    fn status(&self, error: Option<&'static str>) -> Status {
        Status {
            available: true,
            playing: self.state == State::Playing,
            paused: self.state == State::Paused,
            previous: self.previous,
            next: self.next,
            toggle: self.method(Action::PlayPause).is_some(),
            error,
        }
    }
}

// A local handle to the displayed player. The well-known name persists
// through pause, while the unique owner distinguishes a restarted app.
#[derive(Clone)]
pub struct Target {
    name: String,
    owner: String,
}

struct Snapshot {
    name: String,
    owner: String,
    properties: Properties,
}

// Use the actual sender of GetAll. A replacement app can acquire the same
// well-known name and reuse the same track paths between two calls.
fn inspect(bus: &gio::DBusConnection, name: &str) -> Option<Snapshot> {
    let request = gio::DBusMessage::new_method_call(
        Some(name),
        PATH,
        Some("org.freedesktop.DBus.Properties"),
        "GetAll",
    );
    request.set_body(&(INTERFACE,).to_variant());
    request.set_flags(gio::DBusMessageFlags::NO_AUTO_START);
    let (reply, _) = bus
        .send_message_with_reply_sync(
            &request,
            gio::DBusSendMessageFlags::NONE,
            180,
            gio::Cancellable::NONE,
        )
        .ok()?;
    let owner = reply.sender()?;
    if reply.message_type() != gio::DBusMessageType::MethodReturn
        || !gio::dbus_is_unique_name(&owner)
    {
        return None;
    }
    let (properties,) = reply.body()?.get::<(Properties,)>()?;
    Some(Snapshot {
        name: name.to_owned(),
        owner: owner.to_string(),
        properties,
    })
}

// Sort the previous target first, then by bus name for repeatable ties.
// Stop at the first playing player. Bound discovery even if many apps hang.
fn discover(
    bus: &gio::DBusConnection,
    preferred: Option<&str>,
    include_read_only: bool,
) -> Option<Snapshot> {
    let started = Instant::now();
    let reply = bus
        .call_sync(
            Some("org.freedesktop.DBus"),
            "/org/freedesktop/DBus",
            "org.freedesktop.DBus",
            "ListNames",
            None,
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            180,
            gio::Cancellable::NONE,
        )
        .ok()?;
    // ListNames also includes every unrelated service and unique bus name.
    // Only copy the handful of MPRIS candidates.
    let mut names: Vec<_> = reply
        .try_child_value(0)?
        .iter()
        .filter_map(|v| {
            let name = v.str()?;
            name.starts_with("org.mpris.MediaPlayer2.")
                .then(|| name.to_owned())
        })
        .collect();
    names.sort_unstable_by(|a, b| {
        (Some(a.as_str()) != preferred, a).cmp(&(Some(b.as_str()) != preferred, b))
    });
    let mut best = None;
    let mut best_state = None;
    for name in names {
        if started.elapsed() >= Duration::from_millis(500) {
            break;
        }
        let Some(snapshot) = inspect(bus, &name) else {
            continue;
        };
        if !include_read_only && !can(&snapshot.properties, "CanControl") {
            continue;
        }
        let Some(state) = State::read(&snapshot.properties) else {
            continue;
        };
        if state == State::Playing {
            return Some(snapshot);
        }
        if best_state.is_none_or(|old| state > old) {
            best = Some(snapshot);
            best_state = Some(state);
        }
    }
    best
}

impl Player {
    fn preferred(&self) -> Option<&str> {
        self.selected.as_ref().map(|target| target.name.as_str())
    }

    pub fn request(&mut self, action: Action, shared: Option<&Target>) -> Status {
        let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
            return Status::default();
        };
        // Bind clicks to the displayed player, even with track sharing off.
        // Keep a vanished target until the next poll so a second click
        // cannot silently control a replacement under the same bus name.
        let target = match action {
            Action::Status => shared,
            _ => shared.or(self.selected.as_ref()),
        };
        let selected = match target {
            Some(target) => inspect(&bus, &target.name).filter(|s| s.owner == target.owner),
            None => discover(&bus, self.preferred(), false),
        };
        let Some((name, owner, controls)) =
            selected.and_then(|s| Some((s.name, s.owner, Controls::read(&s.properties)?)))
        else {
            return Status {
                error: (action != Action::Status).then_some("No media player available."),
                ..Status::default()
            };
        };
        self.selected = Some(Target {
            name,
            owner: owner.clone(),
        });
        if action == Action::Status {
            return controls.status(None);
        }
        let Some(method) = controls.method(action) else {
            return controls.status(Some("This control is unavailable."));
        };
        if bus
            .call_sync(
                Some(&owner),
                PATH,
                INTERFACE,
                method,
                None,
                None,
                gio::DBusCallFlags::NO_AUTO_START,
                400,
                gio::Cancellable::NONE,
            )
            .is_err()
        {
            return controls.status(Some("The media player did not respond."));
        }
        inspect(&bus, &owner)
            .and_then(|s| Controls::read(&s.properties))
            .unwrap_or(controls)
            .status(None)
    }

    // The sharing worker polls once for all listeners. A read-only player
    // can still publish metadata even though it cannot accept commands.
    pub fn now_playing(&mut self, previous: Option<&Track>) -> Option<Track> {
        let bus = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE).ok()?;
        self.current_track(&bus, previous)
    }

    fn current_track(
        &mut self,
        bus: &gio::DBusConnection,
        previous: Option<&Track>,
    ) -> Option<Track> {
        let snapshot = discover(bus, self.preferred(), true)?;
        self.selected = Some(Target {
            name: snapshot.name.clone(),
            owner: snapshot.owner.clone(),
        });
        let mut track = Track::read(snapshot, previous.and_then(|t| t.art_url.as_ref()))?;
        // The human-readable Identity is optional. Never substitute a bus
        // name, desktop entry, track path or media URL for a missing field.
        track.source = bus
            .call_sync(
                Some(&track.owner),
                PATH,
                "org.freedesktop.DBus.Properties",
                "Get",
                Some(&(ROOT_INTERFACE, "Identity").to_variant()),
                Some(gio::glib::VariantTy::new("(v)").unwrap()),
                gio::DBusCallFlags::NO_AUTO_START,
                180,
                gio::Cancellable::NONE,
            )
            .ok()
            .and_then(|reply| reply.child_value(0).as_variant())
            .and_then(|identity| text(string(&identity)?));
        Some(track)
    }
}

// This type deliberately has no Serialize implementation. Only display
// fields may be sent to listeners. The artwork URL is for the desktop loader.
#[derive(Clone)]
pub struct Track {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub source: Option<String>,
    pub playing: bool,
    pub paused: bool,
    pub position_ms: Option<u64>,
    pub duration_ms: Option<u64>,
    pub rate: f64,
    pub can_seek: bool,
    // Embedded artwork can be several MiB. Share it with the thumbnail
    // task while retaining the original for track comparisons.
    pub art_url: Option<Arc<str>>,
    player: String,
    owner: String,
    track_id: Option<ObjectPath>,
}

// Variant::str also accepts D-Bus object paths and signatures. Only strings
// are valid presentation fields or artwork references.
fn string(value: &Variant) -> Option<&str> {
    value.is::<String>().then(|| value.str()).flatten()
}

fn text(value: &str) -> Option<String> {
    let cleaned: String = value
        .trim()
        .chars()
        .filter(|c| !c.is_control())
        .take(512)
        .collect();
    (!cleaned.is_empty()).then_some(cleaned)
}

fn millis(value: &Variant) -> Option<u64> {
    Some(u64::try_from(value.get::<i64>()?).ok()? / 1000)
}

impl Track {
    pub fn target(&self) -> Target {
        Target {
            name: self.player.clone(),
            owner: self.owner.clone(),
        }
    }

    fn read(snapshot: Snapshot, previous_art: Option<&Arc<str>>) -> Option<Self> {
        let properties = &snapshot.properties;
        let state = State::read(properties)?;
        if state == State::Stopped {
            return None;
        }
        let metadata = properties.get("Metadata")?.get::<Properties>()?;
        let title = metadata.get("xesam:title").and_then(string).and_then(text);
        let album = metadata.get("xesam:album").and_then(string).and_then(text);
        let artist = metadata.get("xesam:artist").and_then(|v| {
            if let Some(name) = string(v) {
                return text(name);
            }
            if !v.is::<Vec<String>>() {
                return None;
            }
            let names: Vec<_> = v
                .iter()
                .take(16)
                .filter_map(|v| text(string(&v)?))
                .collect();
            text(&names.join(", "))
        });
        let art_url = metadata
            .get("mpris:artUrl")
            .and_then(string)
            .filter(|url| {
                let limit = if url.starts_with("data:") {
                    crate::artwork::MAX_BYTES.div_ceil(3) * 4 + 32
                } else {
                    16 * 1024
                };
                !url.is_empty() && url.len() <= limit
            })
            // Compare directly with the borrowed D-Bus string. A data URI
            // can otherwise require a fresh multi-MiB copy on every poll.
            .map(|url| match previous_art {
                Some(art) if art.as_ref() == url => art.clone(),
                _ => Arc::from(url),
            });
        let duration_ms = metadata
            .get("mpris:length")
            .and_then(millis)
            .filter(|ms| *ms > 0);
        if title.is_none()
            && album.is_none()
            && artist.is_none()
            && art_url.is_none()
            && duration_ms.is_none()
        {
            return None;
        }
        let position_ms = properties
            .get("Position")
            .and_then(millis)
            .map(|ms| ms.min(duration_ms.unwrap_or(ms)));
        let rate = properties
            .get("Rate")
            .and_then(Variant::get::<f64>)
            .filter(|rate| rate.is_finite() && *rate != 0.0)
            .unwrap_or(1.0);
        let track_id = metadata
            .get("mpris:trackid")
            .and_then(Variant::get::<ObjectPath>)
            .filter(|path| path.as_str() != NO_TRACK);
        Some(Self {
            title,
            artist,
            album,
            art_url,
            source: None,
            playing: state == State::Playing,
            paused: state == State::Paused,
            position_ms,
            duration_ms,
            rate,
            can_seek: track_id.is_some()
                && duration_ms.is_some()
                && can(properties, "CanControl")
                && can(properties, "CanSeek"),
            player: snapshot.name,
            owner: snapshot.owner,
            track_id,
        })
    }

    pub fn same_track(&self, other: &Self) -> bool {
        self.player == other.player
            && self.owner == other.owner
            && self.track_id == other.track_id
            && self.title == other.title
            && self.album == other.album
            && self.artist == other.artist
            && self.source == other.source
            && self.art_url == other.art_url
    }

    pub fn seek(&self, ms: u64) -> bool {
        if !self.can_seek || self.duration_ms.is_none_or(|end| ms > end) {
            return false;
        }
        let Some(track_id) = &self.track_id else {
            return false;
        };
        let Ok(bus) = gio::bus_get_sync(gio::BusType::Session, gio::Cancellable::NONE) else {
            return false;
        };
        let mut player = Player {
            selected: Some(self.target()),
        };
        let Some(fresh) = player.current_track(&bus, Some(self)) else {
            return false;
        };
        if !self.same_track(&fresh)
            || !fresh.can_seek
            || fresh.duration_ms.is_none_or(|end| ms > end)
        {
            return false;
        }
        // The validated duration came from a signed, microsecond MPRIS
        // length, so this conversion is exact and cannot overflow.
        let position = (ms * 1000) as i64;
        bus.call_sync(
            Some(&self.owner),
            PATH,
            INTERFACE,
            "SetPosition",
            Some(&(track_id, position).to_variant()),
            None,
            gio::DBusCallFlags::NO_AUTO_START,
            400,
            gio::Cancellable::NONE,
        )
        .is_ok()
    }
}

#[cfg(test)]
type Mock = (
    gio::OwnerId,
    [gio::RegistrationId; 2],
    std::sync::mpsc::Receiver<String>,
);

#[cfg(test)]
pub fn mock(bus: &gio::DBusConnection) -> Mock {
    mock_player(bus, "org.mpris.MediaPlayer2.AnySpeakerMock", true)
}

#[cfg(test)]
fn mock_player(bus: &gio::DBusConnection, name: &str, playing: bool) -> Mock {
    use std::sync::{Arc, Mutex};
    let info = gio::DBusNodeInfo::for_xml(
        "<node>
         <interface name='org.mpris.MediaPlayer2'>
         <property name='Identity' type='s' access='read'/>
         </interface>
         <interface name='org.mpris.MediaPlayer2.Player'>
         <method name='Play'/><method name='Pause'/><method name='PlayPause'/>
         <method name='Previous'/><method name='Next'/>
         <method name='SetPosition'>
         <arg type='o' direction='in'/><arg type='x' direction='in'/>
         </method>
         <property name='PlaybackStatus' type='s' access='read'/>
         <property name='Metadata' type='a{sv}' access='read'/>
         <property name='CanSeek' type='b' access='read'/>
         <property name='Position' type='x' access='read'/>
         <property name='Rate' type='d' access='read'/>
         <property name='CanControl' type='b' access='read'/>
         <property name='CanPlay' type='b' access='read'/>
         <property name='CanPause' type='b' access='read'/>
         <property name='CanGoNext' type='b' access='read'/>
         <property name='CanGoPrevious' type='b' access='read'/>
         </interface></node>",
    )
    .unwrap();
    let (tx, rx) = std::sync::mpsc::channel();
    struct MockState {
        playing: bool,
        position: i64,
        second: bool,
    }
    let player = Arc::new(Mutex::new(MockState {
        playing,
        position: 12_000_000,
        second: false,
    }));
    let controls = player.clone();
    let art = format!(
        "data:image/png;base64,{}",
        gio::glib::base64_encode(include_bytes!("../assets/anyspeaker.png"))
    );
    let id = |second| {
        ObjectPath::try_from(if second {
            "/demo/second"
        } else {
            "/demo/first"
        })
        .unwrap()
    };
    let identity = bus
        .register_object(PATH, &info.lookup_interface(ROOT_INTERFACE).unwrap())
        .property(|_, _, _, _, _| "Mock Player".to_variant())
        .build()
        .unwrap();
    let object = bus
        .register_object(PATH, &info.lookup_interface(INTERFACE).unwrap())
        .method_call(move |_, _, _, _, method, args, invocation| {
            let mut state = controls.lock().unwrap();
            let mut call = method.to_string();
            match method {
                "PlayPause" => state.playing = !state.playing,
                "Play" => state.playing = true,
                "Pause" => state.playing = false,
                "Next" | "Previous" => {
                    state.second = method == "Next";
                    state.position = 0;
                }
                "SetPosition" => {
                    let (track_id, micros) = args.get::<(ObjectPath, i64)>().unwrap();
                    assert_eq!(track_id, id(state.second));
                    state.position = micros;
                    call = format!("SetPosition:{}", micros / 1000);
                }
                _ => (),
            }
            let _ = tx.send(call);
            invocation.return_value(None);
        })
        .property(move |_, _, _, _, property| {
            let state = player.lock().unwrap();
            match property {
                "Metadata" => HashMap::from([
                    ("mpris:trackid", id(state.second).to_variant()),
                    ("mpris:length", 180_000_000_i64.to_variant()),
                    ("mpris:artUrl", art.to_variant()),
                    (
                        "xesam:title",
                        if state.second {
                            "Day Trip"
                        } else {
                            "Night Drive"
                        }
                        .to_variant(),
                    ),
                    ("xesam:artist", vec!["Test Artist", "Guest"].to_variant()),
                    ("xesam:album", "Test Album".to_variant()),
                    ("xesam:url", "file:///private/path".to_variant()),
                ])
                .to_variant(),
                "Rate" => 1_f64.to_variant(),
                "Position" => state.position.to_variant(),
                "PlaybackStatus" => if state.playing { "Playing" } else { "Paused" }.to_variant(),
                _ => true.to_variant(),
            }
        })
        .build()
        .unwrap();
    let owner = gio::bus_own_name_on_connection(
        bus,
        name,
        gio::BusNameOwnerFlags::DO_NOT_QUEUE,
        |_, _| {},
        |_, _| {},
    );
    (owner, [object, identity], rx)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn capabilities_and_privacy() {
        let mut properties = HashMap::from([
            ("PlaybackStatus".into(), "Stopped".to_variant()),
            ("CanControl".into(), true.to_variant()),
            ("CanPlay".into(), true.to_variant()),
            ("CanGoPrevious".into(), false.to_variant()),
            ("CanGoNext".into(), true.to_variant()),
            ("Metadata".into(), "private track title".to_variant()),
        ]);
        let controls = Controls::read(&properties).unwrap();
        assert_eq!(controls.method(Action::PlayPause), Some("Play"));
        assert_eq!(controls.method(Action::Pause), None);
        assert_eq!(controls.method(Action::Next), Some("Next"));
        assert_eq!(controls.method(Action::Previous), None);
        let status = controls.status(None);
        assert!(status.toggle && status.available);
        assert!(!serde_json::to_string(&status).unwrap().contains("private"));
        properties.insert("PlaybackStatus".into(), "Playing".to_variant());
        assert!(!Controls::read(&properties).unwrap().status(None).toggle);
        properties.insert("CanControl".into(), false.to_variant());
        assert!(Controls::read(&properties).is_none());
    }

    #[test]
    fn reuse_only_identical_artwork_during_polling() {
        let read = |uri: &str, prior: Option<&Arc<str>>| {
            let metadata = Properties::from([("mpris:artUrl".into(), uri.to_variant())]);
            let snapshot = Snapshot {
                name: "org.mpris.MediaPlayer2.Test".into(),
                owner: ":1.2".into(),
                properties: Properties::from([
                    ("PlaybackStatus".into(), "Playing".to_variant()),
                    ("Metadata".into(), metadata.to_variant()),
                ]),
            };
            Track::read(snapshot, prior).unwrap()
        };
        let first = read("data:image/png;base64,AAAA", None);
        let prior = first.art_url.as_ref().unwrap();
        let same = read(prior, Some(prior));
        assert!(Arc::ptr_eq(prior, same.art_url.as_ref().unwrap()));
        let changed = read("data:image/png;base64,AAAB", Some(prior));
        assert!(!first.same_track(&changed));
        assert_eq!(
            changed.art_url.as_deref(),
            Some("data:image/png;base64,AAAB")
        );
    }

    #[test]
    fn partial_metadata_stays_read_only_without_a_valid_seek_target() {
        let read = |properties: &Properties| {
            Track::read(
                Snapshot {
                    name: "org.mpris.MediaPlayer2.Test".into(),
                    owner: ":1.2".into(),
                    properties: properties.clone(),
                },
                None,
            )
        };
        let mut properties = Properties::from([
            ("PlaybackStatus".into(), "Playing".to_variant()),
            ("Position".into(), (-1_i64).to_variant()),
            ("Rate".into(), f64::NAN.to_variant()),
            ("CanControl".into(), false.to_variant()),
            ("CanSeek".into(), true.to_variant()),
        ]);
        assert!(read(&properties).is_none());
        let mut metadata = Properties::from([
            ("xesam:url".into(), "file:///private/path".to_variant()),
            (
                "xesam:title".into(),
                ObjectPath::try_from("/private").unwrap().to_variant(),
            ),
            ("mpris:length".into(), (-1_i64).to_variant()),
        ]);
        properties.insert("Metadata".into(), metadata.to_variant());
        assert!(read(&properties).is_none());
        metadata.insert("xesam:title".into(), "  Test video  ".to_variant());
        metadata.insert("mpris:length".into(), 1_500_999_i64.to_variant());
        metadata.insert(
            "mpris:trackid".into(),
            ObjectPath::try_from("/one").unwrap().to_variant(),
        );
        properties.insert("Metadata".into(), metadata.to_variant());
        let track = read(&properties).unwrap();
        assert_eq!(track.title.as_deref(), Some("Test video"));
        assert_eq!(track.position_ms, None);
        assert_eq!(track.duration_ms, Some(1500));
        assert_eq!(track.rate, 1.);
        assert!(!track.can_seek);
        properties.insert("CanControl".into(), true.to_variant());
        properties.insert("Position".into(), 2_000_000_i64.to_variant());
        let track = read(&properties).unwrap();
        assert!(track.can_seek);
        assert_eq!(track.position_ms, track.duration_ms);
        for id in [
            ObjectPath::try_from(NO_TRACK).unwrap().to_variant(),
            "/wrong_type".to_variant(),
        ] {
            metadata.insert("mpris:trackid".into(), id);
            properties.insert("Metadata".into(), metadata.to_variant());
            assert!(!read(&properties).unwrap().can_seek);
        }
        properties.insert("PlaybackStatus".into(), "Stopped".to_variant());
        assert!(read(&properties).is_none());
    }

    #[test]
    #[ignore = "run with bash tests/remote.sh on a private D-Bus session"]
    fn media_buttons() {
        assert_eq!(std::env::var("ANYSPEAKER_TEST_MPRIS").as_deref(), Ok("1"));
        gio::glib::MainContext::default().block_on(async {
            let bus = gio::bus_get_future(gio::BusType::Session).await.unwrap();
            let (owner, object, calls) = mock(&bus);
            // A second, paused player comes first in alphabetical order.
            let other = gio::DBusConnection::for_address_sync(
                &std::env::var("DBUS_SESSION_BUS_ADDRESS").unwrap(),
                gio::DBusConnectionFlags::MESSAGE_BUS_CONNECTION
                    | gio::DBusConnectionFlags::AUTHENTICATION_CLIENT,
                None,
                gio::Cancellable::NONE,
            )
            .unwrap();
            let (second, other_object, other_calls) =
                mock_player(&other, "org.mpris.MediaPlayer2.A", false);
            let (mut player, original) = gio::spawn_blocking(move || {
                let mut player = Player::default();
                let status = player.request(Action::Status, None);
                assert!(status.playing);
                assert!(!serde_json::to_string(&status)
                    .unwrap()
                    .contains("Night Drive"));
                let track = player.now_playing(None).unwrap();
                assert_eq!(track.title.as_deref(), Some("Night Drive"));
                assert_eq!(track.artist.as_deref(), Some("Test Artist, Guest"));
                assert_eq!(track.album.as_deref(), Some("Test Album"));
                assert_eq!(track.source.as_deref(), Some("Mock Player"));
                assert!(track
                    .art_url
                    .as_ref()
                    .unwrap()
                    .starts_with("data:image/png;base64,"));
                assert_eq!(track.duration_ms, Some(180000));
                assert_eq!(track.position_ms, Some(12000));
                assert!(track.playing && !track.paused && track.can_seek);
                assert!(!track.seek(180001));
                assert!(!track.seek(u64::MAX));
                assert!(track.seek(12567));
                assert_eq!(calls.try_recv().unwrap(), "SetPosition:12567");
                let moved = player.now_playing(Some(&track)).unwrap();
                assert!(track.same_track(&moved));
                assert!(Arc::ptr_eq(
                    track.art_url.as_ref().unwrap(),
                    moved.art_url.as_ref().unwrap()
                ));
                assert_eq!(moved.position_ms, Some(12567));
                for (action, method, playing) in [
                    (Action::Pause, "Pause", false),
                    (Action::Previous, "Previous", false),
                    (Action::Play, "Play", true),
                    (Action::Next, "Next", true),
                    (Action::PlayPause, "PlayPause", false),
                ] {
                    let status = player.request(action, Some(&track.target()));
                    assert!(status.available && status.error.is_none());
                    assert_eq!(status.playing, playing);
                    assert_eq!(calls.try_recv().unwrap(), method);
                    // Polling must not switch players as soon as we pause.
                    assert_eq!(player.request(Action::Status, None).playing, playing);
                    let current = player.now_playing(Some(&track)).unwrap();
                    assert_eq!(current.paused, !playing);
                    if action == Action::Pause {
                        assert!(track.same_track(&current));
                    } else if action == Action::Next {
                        assert_eq!(current.title.as_deref(), Some("Day Trip"));
                        assert!(!track.same_track(&current));
                        assert!(!track.seek(15000));
                        assert!(calls.try_recv().is_err());
                    }
                }
                (player, track)
            })
            .await
            .unwrap();
            for id in object {
                bus.unregister_object(id).unwrap();
            }
            gio::bus_unown_name(owner);
            // Simulate a replacement app taking the same well-known name.
            // The second player already has a different unique D-Bus owner.
            let name = "org.mpris.MediaPlayer2.AnySpeakerMock";
            let result = other
                .call_sync(
                    Some("org.freedesktop.DBus"),
                    "/org/freedesktop/DBus",
                    "org.freedesktop.DBus",
                    "RequestName",
                    Some(&(name, 4u32).to_variant()),
                    None,
                    gio::DBusCallFlags::NO_AUTO_START,
                    1000,
                    gio::Cancellable::NONE,
                )
                .unwrap();
            assert_eq!(result.get::<(u32,)>(), Some((1,)));
            gio::spawn_blocking(move || {
                // Never redirect an in-flight click to another player.
                assert!(!original.seek(5000));
                for _ in 0..2 {
                    let status = player.request(Action::Next, None);
                    assert!(!status.available && status.error.is_some());
                }
                let status = player.request(Action::Next, Some(&original.target()));
                assert!(!status.available && status.error.is_some());
                assert!(other_calls.try_recv().is_err());
                assert!(player.request(Action::Status, None).available);
                assert!(player.request(Action::Play, None).playing);
                assert_eq!(other_calls.try_recv().unwrap(), "Play");
            })
            .await
            .unwrap();
            for id in other_object {
                other.unregister_object(id).unwrap();
            }
            gio::bus_unown_name(second);
        });
    }
}
