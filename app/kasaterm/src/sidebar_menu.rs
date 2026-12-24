//! 사이드바 이름 줄의 메뉴 — 무엇을 어떤 차례로 세울지 사람이 고른다(설정 「사이드바 메뉴」). 폰의 위쪽 메뉴와 같은 기본값·같은 그림이다.
use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Item {
    Find,
    Bell,
    Settings,
    NewRoom,
    /// 손이 갈 칸만 모아 보기.
    Activity,
    /// 다른 기기 화면과 업데이트.
    Screens,
    AddDevice,
}

const COUNT: usize = 7;

impl Item {
    const ALL: [Self; COUNT] = [Self::Find, Self::Bell, Self::Settings, Self::NewRoom, Self::Activity, Self::Screens, Self::AddDevice];

    pub(crate) fn id(self) -> &'static str {
        match self {
            Self::Find => "find",
            Self::Bell => "bell",
            Self::Settings => "settings",
            Self::NewRoom => "new-room",
            Self::Activity => "activity",
            Self::Screens => "screens",
            Self::AddDevice => "add-device",
        }
    }

    pub(crate) fn label(self) -> &'static str {
        match self {
            Self::Find => "찾기",
            Self::Bell => "알림",
            Self::Settings => "설정",
            Self::NewRoom => "새 방",
            Self::Activity => "활동 보기",
            Self::Screens => "기기 화면 · 업데이트",
            Self::AddDevice => "기기 추가",
        }
    }

    pub(crate) fn icon(self) -> &'static str {
        match self {
            Self::Find => "search",
            Self::Bell => "bell",
            Self::Settings => "gear",
            Self::NewRoom => "plus",
            Self::Activity => "eye",
            Self::Screens => "monitor",
            Self::AddDevice => "monitor-plus",
        }
    }
}

/// 메뉴의 차례와 그중 세우는 것. 안 세우는 것도 차례를 지녀 다시 켜면 그 자리로 돌아온다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Menu {
    order: [Item; COUNT],
    hidden: [bool; COUNT],
}

impl Default for Menu {
    fn default() -> Self {
        Self { order: Item::ALL, hidden: std::array::from_fn(|i| i >= 4) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edit {
    Show(Item, bool),
    /// 한 칸 왼쪽(`false`)·오른쪽(`true`)으로.
    Move(Item, bool),
    Reset,
}

impl Menu {
    /// 저장한 차례. 없거나 저장 뒤에 생긴 메뉴는 기본 차례·기본 보이기로 끝에 붙는다.
    pub(crate) fn load(settings: &Value) -> Self {
        let read = |key: &str| settings[key].as_array().map(|ids| ids.iter()
            .filter_map(|id| Item::ALL.into_iter().find(|item| Some(item.id()) == id.as_str())).collect::<Vec<_>>());
        let Some(mut order) = read("sidebar_menu_order") else { return Self::default() };
        let off = read("sidebar_menu_hidden").unwrap_or_default();
        let known = order.clone();
        for item in Item::ALL { if !order.contains(&item) { order.push(item); } }
        let mut seen = Vec::new();
        order.retain(|item| { let new = !seen.contains(item); seen.push(*item); new });
        let base = Self::default();
        let order: [Item; COUNT] = std::array::from_fn(|i| order[i]);
        Self { order, hidden: std::array::from_fn(|i| if known.contains(&order[i]) { off.contains(&order[i]) } else { !base.shows(order[i]) }) }
    }

    pub(crate) fn saved(self) -> [(&'static str, Value); 2] {
        let ids = |keep: &dyn Fn(usize) -> bool| json!(self.order.iter().enumerate().filter(|(i, _)| keep(*i)).map(|(_, item)| item.id()).collect::<Vec<_>>());
        [("sidebar_menu_order", ids(&|_| true)), ("sidebar_menu_hidden", ids(&|i| self.hidden[i]))]
    }

    /// 설정 화면이 늘어놓는 차례 — 세우는 것과 안 세우는 것을 다.
    pub(crate) fn all(self) -> impl Iterator<Item = (Item, bool)> {
        self.order.into_iter().zip(self.hidden.map(|h| !h))
    }

    pub(crate) fn shown(self) -> impl Iterator<Item = Item> {
        self.all().filter(|(_, on)| *on).map(|(item, _)| item)
    }

    pub(crate) fn shows(self, item: Item) -> bool {
        self.shown().any(|shown| shown == item)
    }

    pub(crate) fn edited(mut self, edit: Edit) -> Self {
        let at = |menu: &Self, item| menu.order.iter().position(|x| *x == item).unwrap_or(0);
        match edit {
            Edit::Show(item, on) => { let i = at(&self, item); self.hidden[i] = !on; }
            Edit::Move(item, later) => {
                let i = at(&self, item);
                let to = if later { (i + 1).min(COUNT - 1) } else { i.saturating_sub(1) };
                self.order.swap(i, to);
                self.hidden.swap(i, to);
            }
            Edit::Reset => self = Self::default(),
        }
        self
    }
}

/// 메뉴 하나의 폭.
pub(crate) const STEP: f32 = 25.0;
/// 좁아도 기기 이름에 남기는 폭.
const NAME_MIN: f32 = 72.0;

/// 이름 줄에 선 메뉴들의 누름 자리(왼쪽부터). 모자라면 뒤의 것부터 뺀다 — 앞에 둔 것이 더 자주 쓰는 것이다.
pub(crate) fn slots(menu: Menu, left: f32, top: f32, width: f32) -> Vec<(Item, (f32, f32, f32, f32))> {
    let room = ((width - 18.0 - NAME_MIN).max(0.0) / STEP) as usize;
    let items: Vec<Item> = menu.shown().take(room).collect();
    let x = left + width - 9.0 - STEP * items.len() as f32;
    items.into_iter().enumerate().map(|(i, item)| (item, (x + STEP * i as f32, top + 5.0, STEP, 26.0))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(menu: Menu) -> Vec<&'static str> { menu.shown().map(Item::id).collect() }

    #[test]
    fn the_menu_starts_with_the_four_the_phone_has() {
        assert_eq!(ids(Menu::default()), ["find", "bell", "settings", "new-room"]);
        assert_eq!(Menu::load(&json!({})), Menu::default());
    }

    #[test]
    fn choices_come_back_after_a_save() {
        let menu = Menu::default().edited(Edit::Show(Item::Activity, true)).edited(Edit::Show(Item::Bell, false)).edited(Edit::Move(Item::NewRoom, false));
        assert_eq!(ids(menu), ["find", "new-room", "settings", "activity"]);
        let saved: serde_json::Map<String, Value> = menu.saved().into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        assert_eq!(Menu::load(&Value::Object(saved)), menu);
        assert_eq!(menu.edited(Edit::Reset), Menu::default());
    }

    #[test]
    fn a_menu_added_later_keeps_its_default() {
        let menu = Menu::load(&json!({"sidebar_menu_order": ["new-room", "find", "gone", "find"], "sidebar_menu_hidden": ["find"]}));
        assert_eq!(ids(menu), ["new-room", "bell", "settings"]);
    }

    #[test]
    fn moving_past_either_end_changes_nothing() {
        let menu = Menu::default();
        assert_eq!(menu.edited(Edit::Move(Item::Find, false)), menu);
        assert_eq!(menu.edited(Edit::Move(Item::AddDevice, true)), menu);
    }

    #[test]
    fn the_device_name_always_keeps_its_place() {
        let every = Item::ALL.into_iter().skip(4).fold(Menu::default(), |menu, item| menu.edited(Edit::Show(item, true)));
        for width in [60.0, 104.0, 160.0, 240.0, 520.0] {
            let slots = slots(every, 10.0, 0.0, width);
            assert!(slots.iter().all(|(_, r)| r.0 >= 10.0 + NAME_MIN && r.0 + r.2 <= 10.0 + width), "{width}");
        }
        assert_eq!(slots(every, 0.0, 0.0, 520.0).len(), COUNT);
    }
}
