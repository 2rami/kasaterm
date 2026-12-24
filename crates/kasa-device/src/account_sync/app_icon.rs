use serde_json::{Value, json};

pub const KEY: &str = "app_icon";
const OWNER: &str = "app_icon_owner";
const PENDING: &str = "app_icon_pending";

pub const VARIANTS: &[&str] = &["original", "dark", "night", "rain", "rain_night", "snow", "sakura",
    "sunset", "raincoat", "winter", "summer", "hoodie", "pajama", "monochrome", "accent"];

#[derive(Clone, Debug, PartialEq, Eq)]
pub(super) struct Local {
    owner: Option<String>,
    pending: Option<String>,
}

impl Local {
    pub(super) fn read(settings: &Value) -> Self {
        Self {
            owner: settings[OWNER].as_str().map(str::to_owned),
            pending: settings[PENDING].as_str().map(str::to_owned),
        }
    }

    pub(super) fn pending_for(&self, account: &str) -> bool {
        self.owner.as_deref() == Some(account) && self.pending.is_some()
    }

    pub(super) fn unowned(&self) -> bool { self.owner.is_none() }

    pub(super) fn settle(&self, settings: &mut Value, before: &Value, account: &str, keep_pending: bool) {
        // A new choice can have the same icon but a different intent, even while a request is in flight.
        if *self != Self::read(before) {
            if let Some(value) = before.get(KEY) { settings[KEY] = value.clone(); }
            else { settings.as_object_mut().unwrap().remove(KEY); }
        } else if !keep_pending {
            settings[OWNER] = json!(account);
            settings.as_object_mut().unwrap().remove(PENDING);
        }
    }
}

/// 따로 쓰는 동안 고른 아이콘은 이 기기 것이다 — 다시 맞출 때 계정 것을 덮지 않는다.
pub(super) fn forget_pending(settings: &mut serde_json::Map<String, Value>) { settings.remove(PENDING); }

pub fn choose(path: &std::path::Path, icon: &str) -> Result<(), String> {
    if !VARIANTS.contains(&icon) { return Err("unknown app icon".into()); }
    let account = super::current_account();
    choose_for(path, icon, account)?;
    super::poke();
    Ok(())
}

pub(super) fn choose_for(path: &std::path::Path, icon: &str, account: Option<String>) -> Result<(), String> {
    super::local::edit_json(path, json!({}), |settings| {
        let object = settings.as_object_mut().ok_or("settings must be an object")?;
        object.insert(KEY.into(), json!(icon));
        if let Some(account) = account {
            object.insert(OWNER.into(), json!(account));
            object.insert(PENDING.into(), json!(uuid::Uuid::new_v4().to_string()));
        } else {
            object.remove(OWNER);
            object.remove(PENDING);
        }
        Ok(())
    })
}
