//! Select one desktop application by its audio server properties. The name,
//! process and sink IDs stay local and are never accepted from a listener.
use super::{pulse, Result};
use std::{
    collections::HashMap,
    sync::Mutex,
    time::{Duration, Instant},
};

// The picker never waits on the routing lock or a sound server command.
// The first worker snapshots the choice for the duration of the route.
pub(crate) static SELECTED: Mutex<Option<Application>> = Mutex::new(None);

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
pub(crate) struct Application {
    pub name: String,
    pub id: String,
    pub binary: String,
}

pub(crate) struct Input {
    pub(super) index: u32,
    pub(super) sink: u32,
    pub app: Application,
}

fn input(value: &serde_json::Value) -> Option<Input> {
    let number = |field: &str| u32::try_from(value[field].as_u64()?).ok();
    let property = |key: &str| {
        value["properties"][key]
            .as_str()
            .unwrap_or_default()
            .trim()
            .to_owned()
    };
    let mut app = Application {
        name: property("application.name"),
        id: property("application.id"),
        binary: property("application.process.binary"),
    };
    if app.name.is_empty() {
        app.name = if app.id.is_empty() {
            &app.binary
        } else {
            &app.id
        }
        .clone();
    }
    if app.name.is_empty() {
        return None;
    }
    Some(Input {
        index: number("index")?,
        sink: number("sink")?,
        app,
    })
}

pub(crate) fn inputs() -> Result<Vec<Input>> {
    let json = pulse(&["--format=json", "list", "sink-inputs"])?;
    let list: Vec<serde_json::Value> =
        serde_json::from_str(&json).map_err(|e| format!("Could not read playback apps: {e}"))?;
    Ok(list.iter().filter_map(input).collect())
}

pub(super) struct Selection {
    app: Application,
    // Track the original output per playback stream, including pinned apps.
    // Remember moved IDs until they disappear to respect manual rerouting.
    origins: HashMap<u32, u32>,
}

impl Selection {
    pub fn new(app: Application) -> Self {
        Self {
            app,
            origins: HashMap::new(),
        }
    }

    pub fn follow(&mut self, destination: &str) -> Result<bool> {
        let inputs = inputs()?;
        self.origins
            .retain(|id, _| inputs.iter().any(|i| i.index == *id && i.app == self.app));
        let started = Instant::now();
        for stream in inputs.iter().filter(|i| i.app == self.app) {
            if self.origins.contains_key(&stream.index) {
                continue;
            }
            if started.elapsed() > Duration::from_secs(2) {
                return Err("Timed out moving the selected application".to_owned());
            }
            pulse(&["move-sink-input", &stream.index.to_string(), destination])?;
            self.origins.insert(stream.index, stream.sink);
        }
        Ok(!self.origins.is_empty())
    }

    pub fn restore(
        &self,
        temporary: &str,
        previous: &str,
        current: &str,
        warnings: &mut Vec<String>,
    ) -> Result<()> {
        if self.origins.is_empty() {
            return Ok(());
        }
        let sinks = pulse(&["list", "short", "sinks"])?;
        let names: HashMap<u32, &str> = sinks
            .lines()
            .filter_map(|line| {
                let mut fields = line.split_whitespace();
                Some((fields.next()?.parse().ok()?, fields.next()?))
            })
            .collect();
        let started = Instant::now();
        for stream in inputs()? {
            if stream.app != self.app || names.get(&stream.sink) != Some(&temporary) {
                continue;
            }
            let Some(origin) = self.origins.get(&stream.index) else {
                continue;
            };
            // Preserve pinned outputs. Other streams follow the latest default.
            let target = names
                .get(origin)
                .copied()
                .filter(|name| *name != previous && *name != temporary)
                .unwrap_or(current);
            if started.elapsed() > Duration::from_secs(2) {
                return Err("Timed out restoring the selected application".to_owned());
            }
            if let Err(e) = pulse(&["move-sink-input", &stream.index.to_string(), target]) {
                warnings.push(e);
            }
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn application_matches_reopened_streams_but_not_similarly_named_players() {
        let sample = json!({"index":31,"sink":20,"properties":{
            "application.name":"Music","application.process.binary":"player",
            "application.id":"org.example.Player","application.process.id":"1024",
            "media.name":"A track"
        }});
        let app = input(&sample).unwrap().app;
        let mut next = sample.clone();
        next["index"] = json!(99);
        next["properties"]["application.process.id"] = json!("2048");
        next["properties"]["media.name"] = json!("New track");
        assert_eq!(app, input(&next).unwrap().app);
        next["properties"]["application.id"] = json!("org.example.Alternative");
        assert_ne!(app, input(&next).unwrap().app);
        next["properties"] = json!({"media.name":"Music"});
        assert!(input(&next).is_none());
    }
}
