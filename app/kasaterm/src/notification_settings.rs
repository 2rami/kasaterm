use serde::{Deserialize, Serialize};
use std::sync::{OnceLock, RwLock};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Status {
    Working,
    Waiting,
    Error,
    Done,
    Program,
}

impl Status {
    pub(crate) const AGENT: [(Self, &str); 4] = [
        (Self::Working, "일하는 중"),
        (Self::Waiting, "기다림·막힘"),
        (Self::Error, "오류"),
        (Self::Done, "끝남"),
    ];

    pub(crate) fn desktop_ring(kind: &str) -> Self {
        if kind == "done" { Self::Done } else { Self::Waiting }
    }

    pub(crate) fn bit(self) -> u8 {
        1 << self as u8
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Channel {
    Desktop,
    Badge,
    Sound,
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct Delivery {
    pub(crate) desktop: bool,
    pub(crate) badge: bool,
    pub(crate) sound: bool,
}

impl Delivery {
    pub(crate) fn get(self, channel: Channel) -> bool {
        match channel {
            Channel::Desktop => self.desktop,
            Channel::Badge => self.badge,
            Channel::Sound => self.sound,
        }
    }

    fn set(&mut self, channel: Channel, value: bool) {
        match channel {
            Channel::Desktop => self.desktop = value,
            Channel::Badge => self.badge = value,
            Channel::Sound => self.sound = value,
        }
    }
}

#[derive(Clone, Copy, Debug, Serialize, Deserialize)]
pub(crate) struct Prefs {
    #[serde(flatten)]
    pub(crate) master: Delivery,
    pub(crate) volume: u8,
    pub(crate) program: bool,
    pub(crate) include_idle: bool,
    working: Delivery,
    waiting: Delivery,
    error: Delivery,
    done: Delivery,
}

impl Default for Prefs {
    fn default() -> Self {
        let enabled = Delivery { desktop: true, badge: true, sound: true };
        let silent = Delivery { desktop: false, badge: true, sound: false };
        Self {
            master: enabled,
            volume: 100,
            program: true,
            include_idle: true,
            working: Delivery { badge: false, ..silent },
            waiting: enabled,
            error: silent,
            done: enabled,
        }
    }
}

impl Prefs {
    pub(crate) fn status(self, status: Status) -> Delivery {
        match status {
            Status::Working => self.working,
            Status::Waiting => self.waiting,
            Status::Error => self.error,
            Status::Done => self.done,
            Status::Program => Delivery { desktop: self.program, badge: self.program, sound: self.program },
        }
    }

    pub(crate) fn allows(self, status: Status, channel: Channel) -> bool {
        self.master.get(channel) && self.status(status).get(channel)
    }

    pub(crate) fn badges(self, mask: u8) -> bool {
        [Status::Working, Status::Waiting, Status::Error, Status::Done, Status::Program]
            .into_iter().any(|status| mask & status.bit() != 0 && self.allows(status, Channel::Badge))
    }

    pub(crate) fn output(self, status: Option<Status>) -> Output {
        let allows = |channel| status.map_or_else(|| self.master.get(channel), |kind| self.allows(kind, channel));
        Output {
            desktop: allows(Channel::Desktop),
            volume: if allows(Channel::Sound) { self.volume } else { 0 },
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct Output {
    pub(crate) desktop: bool,
    pub(crate) volume: u8,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Change {
    Master(Channel, bool),
    State(Status, Channel, bool),
    Volume(u8),
    Program(bool),
    IncludeIdle(bool),
}

impl Change {
    fn apply(self, prefs: &mut Prefs) {
        match self {
            Self::Master(channel, value) => prefs.master.set(channel, value),
            Self::State(status, channel, value) => match status {
                Status::Working => prefs.working.set(channel, value),
                Status::Waiting => prefs.waiting.set(channel, value),
                Status::Error => prefs.error.set(channel, value),
                Status::Done => prefs.done.set(channel, value),
                Status::Program => {}
            },
            Self::Volume(value) => prefs.volume = value.min(100),
            Self::Program(value) => prefs.program = value,
            Self::IncludeIdle(value) => prefs.include_idle = value,
        }
    }
}

fn from_json(value: &serde_json::Value) -> Prefs {
    // Settings profiles can specify one field or one channel without resetting the others.
    let defaults = Prefs::default();
    let flag = |value: &serde_json::Value, key: &str, default| value[key].as_bool().unwrap_or(default);
    let delivery = |value: &serde_json::Value, defaults: Delivery| Delivery {
        desktop: flag(value, "desktop", defaults.desktop),
        badge: flag(value, "badge", defaults.badge),
        sound: flag(value, "sound", defaults.sound),
    };
    Prefs {
        master: delivery(value, defaults.master),
        volume: value["volume"].as_u64().map_or(defaults.volume, |v| v.min(100) as u8),
        program: flag(value, "program", defaults.program),
        include_idle: flag(value, "include_idle", defaults.include_idle),
        working: delivery(&value["working"], defaults.working),
        waiting: delivery(&value["waiting"], defaults.waiting),
        error: delivery(&value["error"], defaults.error),
        done: delivery(&value["done"], defaults.done),
    }
}

const KEY: &str = "notifications";

fn current() -> &'static RwLock<Prefs> {
    static PREFS: OnceLock<RwLock<Prefs>> = OnceLock::new();
    PREFS.get_or_init(|| RwLock::new(from_json(&crate::socket::read_settings()[KEY])))
}

pub(crate) fn prefs() -> Prefs {
    *current().read().unwrap_or_else(|err| err.into_inner())
}

pub(crate) fn save(change: Change) -> Result<(), String> {
    let path = crate::socket::settings_file_path().ok_or("설정 파일 위치를 찾을 수 없어요")?;
    let mut saved = prefs();
    kasa_device::account_sync::local::edit_json(&path, serde_json::json!({}), |settings| {
        saved = from_json(&settings[KEY]);
        change.apply(&mut saved);
        settings.as_object_mut().ok_or("설정은 JSON 객체여야 해요")?.insert(KEY.into(), serde_json::json!(saved));
        Ok(())
    })?;
    *current().write().unwrap_or_else(|err| err.into_inner()) = saved;
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_settings_keep_reports_and_badges_but_errors_stay_silent() {
        let defaults = from_json(&serde_json::Value::Null);
        assert!(defaults.output(Some(Status::Done)).desktop);
        assert!(defaults.output(Some(Status::Waiting)).desktop);
        assert!(!defaults.output(Some(Status::Working)).desktop);
        assert!(!defaults.output(Some(Status::Error)).desktop);
        assert!(defaults.badges(Status::Error.bit()));
    }

    #[test]
    fn each_channel_and_status_can_be_disabled_independently() {
        let prefs = from_json(&serde_json::json!({
            "desktop": false, "volume": 52, "error": {"badge": false}, "program": false,
        }));
        assert!(!prefs.output(Some(Status::Done)).desktop);
        assert_eq!(prefs.output(Some(Status::Done)).volume, 52);
        assert!(!prefs.badges(Status::Error.bit()));
        assert!(prefs.badges(Status::Error.bit() | Status::Waiting.bit()));
        assert!(!prefs.badges(Status::Program.bit()));
    }
}
