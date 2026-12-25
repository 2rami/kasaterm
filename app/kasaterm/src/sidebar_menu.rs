//! 사이드바의 메뉴 — 무엇을 어떤 차례로, 기기 이름 옆과 맨 아래 줄 가운데 어디에 세울지 사람이 고른다(설정 「사이드바 메뉴」).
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
    const ALL: [Self; COUNT] = [Self::Find, Self::NewRoom, Self::Bell, Self::Settings, Self::Activity, Self::Screens, Self::AddDevice];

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

/// 메뉴가 서는 자리.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Place {
    /// 기기 이름 옆.
    Top,
    /// 사이드바 맨 아래 줄.
    Bottom,
    Off,
}

impl Place {
    pub(crate) const CHOICES: [(Self, &'static str); 3] = [(Self::Top, "이름 옆"), (Self::Bottom, "맨 아래"), (Self::Off, "숨기기")];
}

impl Item {
    fn home(self) -> Place {
        match self {
            Self::Find | Self::NewRoom => Place::Top,
            Self::Bell | Self::Settings => Place::Bottom,
            // 시스템 메뉴가 없는 쪽은 기기 목록 끝의 「기기 화면 · 업데이트」가 없어 여기 둔다. 기기 추가는 그 판의 「기기 설정」에 있다.
            Self::Screens if cfg!(not(target_os = "macos")) => Place::Bottom,
            _ => Place::Off,
        }
    }
}

/// 메뉴의 차례와 저마다 서는 자리. 안 세우는 것도 차례를 지녀 다시 켜면 그 자리로 돌아온다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct Menu {
    order: [Item; COUNT],
    places: [Place; COUNT],
}

impl Default for Menu {
    fn default() -> Self {
        Self { order: Item::ALL, places: Item::ALL.map(Item::home) }
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Edit {
    Put(Item, Place),
    /// 한 칸 왼쪽(`false`)·오른쪽(`true`)으로.
    Move(Item, bool),
    /// 같은 줄에 보이는 이웃과 자리를 바꾼다 — 화면에서 고르면 숨긴 것을 세지 않아야 한 번에 한 칸 움직인다.
    Swap(Item, bool),
    Reset,
}

impl Menu {
    /// 저장한 차례. 없거나 저장 뒤에 생긴 메뉴는 기본 자리로 끝에 붙는다.
    pub(crate) fn load(settings: &Value) -> Self {
        let read = |key: &str| settings[key].as_array().map(|ids| ids.iter()
            .filter_map(|id| Item::ALL.into_iter().find(|item| Some(item.id()) == id.as_str())).collect::<Vec<_>>());
        let Some(mut order) = read("sidebar_menu_order") else { return Self::default() };
        let (off, low) = (read("sidebar_menu_hidden").unwrap_or_default(), read("sidebar_menu_bottom"));
        let known = order.clone();
        for item in Item::ALL { if !order.contains(&item) { order.push(item); } }
        let mut seen = Vec::new();
        order.retain(|item| { let new = !seen.contains(item); seen.push(*item); new });
        let order: [Item; COUNT] = std::array::from_fn(|i| order[i]);
        let place = |item: Item| match &low {
            _ if !known.contains(&item) => item.home(),
            _ if off.contains(&item) => Place::Off,
            Some(low) => if low.contains(&item) { Place::Bottom } else { Place::Top },
            // 아래 줄이 없던 버전이 적은 것 — 켜 둔 것만 알고 자리는 모른다.
            None => if item.home() == Place::Off { Place::Top } else { item.home() },
        };
        Self { order, places: order.map(place) }
    }

    pub(crate) fn saved(self) -> [(&'static str, Value); 3] {
        let ids = |keep: &dyn Fn(Place) -> bool| json!(self.all().filter(|(_, place)| keep(*place)).map(|(item, _)| item.id()).collect::<Vec<_>>());
        [("sidebar_menu_order", ids(&|_| true)), ("sidebar_menu_hidden", ids(&|p| p == Place::Off)), ("sidebar_menu_bottom", ids(&|p| p == Place::Bottom))]
    }

    /// 설정 화면이 늘어놓는 차례 — 안 세우는 것까지 다.
    pub(crate) fn all(self) -> impl Iterator<Item = (Item, Place)> {
        self.order.into_iter().zip(self.places)
    }

    pub(crate) fn at(self, place: Place) -> impl Iterator<Item = Item> {
        self.all().filter(move |(_, at)| *at == place).map(|(item, _)| item)
    }

    /// 같은 줄에서 바로 왼쪽(`false`)·오른쪽(`true`)에 선 메뉴.
    pub(crate) fn neighbor(self, item: Item, later: bool) -> Option<Item> {
        let place = self.all().find(|(other, _)| *other == item)?.1;
        let row: Vec<Item> = self.at(place).collect();
        let i = row.iter().position(|other| *other == item)?;
        if later { row.get(i + 1) } else { i.checked_sub(1).and_then(|i| row.get(i)) }.copied()
    }

    pub(crate) fn edited(mut self, edit: Edit) -> Self {
        let at = |menu: &Self, item| menu.order.iter().position(|x| *x == item).unwrap_or(0);
        match edit {
            Edit::Put(item, place) => self.places[at(&self, item)] = place,
            Edit::Move(item, later) => {
                let i = at(&self, item);
                let to = if later { (i + 1).min(COUNT - 1) } else { i.saturating_sub(1) };
                self.order.swap(i, to);
                self.places.swap(i, to);
            }
            Edit::Swap(item, later) => if let Some(other) = self.neighbor(item, later) {
                let (i, j) = (at(&self, item), at(&self, other));
                self.order.swap(i, j);
                self.places.swap(i, j);
            },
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
    let items: Vec<Item> = menu.at(Place::Top).take(room).collect();
    let x = left + width - 9.0 - STEP * items.len() as f32;
    items.into_iter().enumerate().map(|(i, item)| (item, (x + STEP * i as f32, top + 5.0, STEP, 26.0))).collect()
}

/// 맨 아래 줄에 선 메뉴들 — 오른쪽 끝에 붙고 왼쪽은 사용량이 쓴다.
pub(crate) fn foot_slots(menu: Menu, left: f32, line_y: f32, width: f32) -> Vec<(Item, (f32, f32, f32, f32))> {
    const W: f32 = 30.0;
    let room = ((width - 12.0).max(0.0) / W) as usize;
    let items: Vec<Item> = menu.at(Place::Bottom).take(room).collect();
    let x = left + width - 6.0 - W * items.len() as f32;
    items.into_iter().enumerate().map(|(i, item)| (item, (x + W * i as f32, line_y + (crate::SIDEBAR_TRAY_H - 28.0) * 0.5, W, 28.0))).collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ids(menu: Menu, place: Place) -> Vec<&'static str> { menu.at(place).map(Item::id).collect() }

    #[test]
    fn find_and_new_room_sit_by_the_name_and_the_rest_below() {
        assert_eq!(ids(Menu::default(), Place::Top), ["find", "new-room"]);
        assert_eq!(ids(Menu::default(), Place::Bottom)[..2], ["bell", "settings"]);
        assert_eq!(Menu::load(&json!({})), Menu::default());
    }

    #[test]
    fn choices_come_back_after_a_save() {
        let menu = Menu::default().edited(Edit::Put(Item::Activity, Place::Top)).edited(Edit::Put(Item::Bell, Place::Off)).edited(Edit::Move(Item::NewRoom, false));
        assert_eq!(ids(menu, Place::Top), ["new-room", "find", "activity"]);
        let saved: serde_json::Map<String, Value> = menu.saved().into_iter().map(|(k, v)| (k.to_string(), v)).collect();
        assert_eq!(Menu::load(&Value::Object(saved)), menu);
        assert_eq!(menu.edited(Edit::Reset), Menu::default());
    }

    #[test]
    fn a_choice_saved_before_the_bottom_row_keeps_what_was_on() {
        let menu = Menu::load(&json!({"sidebar_menu_order": ["new-room", "find", "gone", "find", "settings", "activity"], "sidebar_menu_hidden": ["find"]}));
        assert_eq!(ids(menu, Place::Top), ["new-room", "activity"]);
        assert_eq!(ids(menu, Place::Bottom)[..2], ["settings", "bell"]);
    }

    #[test]
    fn swapping_skips_what_is_hidden_and_stays_in_its_row() {
        let menu = Menu::default().edited(Edit::Put(Item::NewRoom, Place::Off)).edited(Edit::Put(Item::Activity, Place::Top));
        assert_eq!(ids(menu, Place::Top), ["find", "activity"]);
        let swapped = menu.edited(Edit::Swap(Item::Find, true));
        assert_eq!(ids(swapped, Place::Top), ["activity", "find"]);
        assert_eq!(ids(swapped, Place::Bottom), ids(menu, Place::Bottom));
        assert_eq!(menu.edited(Edit::Swap(Item::Find, false)), menu, "맨 왼쪽은 그대로");
        assert_eq!(menu.neighbor(Item::Activity, true), None);
    }

    #[test]
    fn moving_past_either_end_changes_nothing() {
        let menu = Menu::default();
        assert_eq!(menu.edited(Edit::Move(Item::Find, false)), menu);
        assert_eq!(menu.edited(Edit::Move(Item::AddDevice, true)), menu);
    }

    #[test]
    fn every_seat_stays_inside_and_the_device_name_keeps_its_place() {
        let all = |place| Item::ALL.into_iter().fold(Menu::default(), |menu, item| menu.edited(Edit::Put(item, place)));
        for width in [60.0, 104.0, 160.0, 240.0, 520.0] {
            assert!(slots(all(Place::Top), 10.0, 0.0, width).iter().all(|(_, r)| r.0 >= 10.0 + NAME_MIN && r.0 + r.2 <= 10.0 + width), "{width}");
            assert!(foot_slots(all(Place::Bottom), 10.0, 0.0, width).iter().all(|(_, r)| r.0 >= 10.0 && r.0 + r.2 <= 10.0 + width && r.1 >= 0.0 && r.1 + r.3 <= crate::SIDEBAR_TRAY_H), "{width}");
        }
        assert_eq!(slots(all(Place::Top), 0.0, 0.0, 520.0).len(), COUNT);
    }
}
