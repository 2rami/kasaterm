//! 링크로 볼 수 있는 칸을 가린다. 만들 때 한 번 정하지 않고 볼 때마다 지금 목록에서 다시 고른다 — 방이 바뀌고 칸이 닫힌다.
//!
//! 칸은 번호(`%12`)가 아니라 자리 열쇠(`surface_key`)로 기억한다. 번호는 닫힌 칸의 것이 새 칸에 다시 쓰인다.

use std::collections::{HashMap, HashSet};

use serde_json::{json, Value};

#[derive(Clone, Copy, Debug, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Scope {
    Pane,
    Room,
    Computer,
}

impl Scope {
    /// 칸 하나보다 넓으면 컴퓨터에서 숫자를 맞춰 보고 허락해야 열린다.
    pub fn needs_consent(self) -> bool {
        self != Scope::Pane
    }
}

pub(super) struct Reach {
    pub scope: Scope,
    /// 링크를 만든 칸.
    anchor: String,
    /// 지난번에 본 칸마다의 방. 방 번호는 자리 순서라 다음번엔 다른 방일 수 있어, 같은 때 같은 방이었는지만 본다.
    rooms: HashMap<String, u64>,
    /// 지난번에 나누던 방에 있던 칸.
    shared: HashSet<String>,
}

fn key(row: &Value) -> Option<&str> {
    row["surface_key"].as_str().filter(|key| !key.is_empty())
}

/// 이 컴퓨터에 살아 있는 칸인가. 다른 기기 칸의 거울은 그 기기 것이라 뺀다.
fn here(row: &&Value) -> bool {
    key(row).is_some() && row["closed"] != true && row["mirror_of"].is_null() && row["id"].as_str().is_some_and(|id| id.starts_with('%'))
}

impl Reach {
    pub fn new(scope: Scope, anchor: &str, rows: &[Value]) -> Option<Self> {
        let room = rows.iter().filter(here).find(|row| key(row) == Some(anchor))?["window"].as_u64();
        let mut reach = Self { scope, anchor: anchor.to_owned(), rooms: HashMap::new(), shared: HashSet::new() };
        reach.remember(rows, room);
        Some(reach)
    }

    /// 지금 볼 수 있는 칸. 없으면 나누던 자리가 사라진 것이라 링크를 닫는다.
    pub fn now(&mut self, rows: &[Value]) -> Option<Vec<Value>> {
        let alive: Vec<&Value> = rows.iter().filter(here).collect();
        let seen: Vec<&Value> = match self.scope {
            Scope::Computer => alive,
            Scope::Pane => alive.into_iter().filter(|row| key(row) == Some(&self.anchor)).collect(),
            Scope::Room => {
                let room = self.room(&alive)?;
                self.remember(rows, Some(room));
                alive.into_iter().filter(|row| row["window"].as_u64() == Some(room)).collect()
            }
        };
        if seen.is_empty() { return None; }
        let ids: HashSet<&str> = seen.iter().filter_map(|row| row["id"].as_str()).collect();
        Some(seen.iter().map(|row| {
            let mut row = (*row).clone();
            // 범위 밖 칸의 번호도 알려 주지 않는다.
            if row["tab_of"].as_str().is_some_and(|tab| !ids.contains(tab)) { row["tab_of"] = Value::Null; }
            row
        }).collect())
    }

    /// 나누던 방이 지금 몇 번째인가. 함께 있던 칸이 가장 많이 모인 방이다. 나누던 칸이 다른 방으로 옮겨 갔을 때 그 방 칸들이
    /// 딸려 보이지 않게, 다른 방에 있던 칸이 그만큼 섞였으면 같은 방으로 치지 않는다.
    fn room(&self, alive: &[&Value]) -> Option<u64> {
        let mut score: HashMap<u64, i64> = HashMap::new();
        for row in alive {
            let (Some(key), Some(room)) = (key(row), row["window"].as_u64()) else { continue };
            *score.entry(room).or_default() += match (self.shared.contains(key), self.rooms.contains_key(key)) {
                (true, _) => 1,
                (false, true) => -1,
                (false, false) => 0,
            };
        }
        score.into_iter().filter(|(_, score)| *score > 0).max_by_key(|(room, score)| (*score, std::cmp::Reverse(*room))).map(|(room, _)| room)
    }

    fn remember(&mut self, rows: &[Value], shared: Option<u64>) {
        self.rooms = rows.iter().filter(here).filter_map(|row| Some((key(row)?.to_owned(), row["window"].as_u64()?))).collect();
        self.shared = self.rooms.iter().filter(|(_, room)| Some(**room) == shared).map(|(key, _)| key.clone()).collect();
    }
}

/// 배치도(`/windows`)에서 볼 수 있는 칸만 남긴다. 다른 방은 이름도 싣지 않는다.
pub(super) fn windows(all: &Value, rows: &[Value]) -> Value {
    let ids: HashSet<&str> = rows.iter().filter_map(|row| row["id"].as_str()).collect();
    let visible = |id: &Value| id.as_str().is_some_and(|id| ids.contains(id));
    let kept: Vec<Value> = all["windows"].as_array().into_iter().flatten().filter_map(|window| {
        let panes: Vec<Value> = window["panes"].as_array()?.iter().filter_map(|pane| {
            let tabs: Vec<&Value> = pane["tabs"].as_array().into_iter().flatten().filter(|tab| visible(tab)).collect();
            if !visible(&pane["surface"]) && tabs.is_empty() { return None; }
            let front = if visible(&pane["surface"]) { &pane["surface"] } else { tabs[0] };
            let mut out = json!({ "surface": front });
            for at in ["x", "y", "w", "h"] { out[at] = pane[at].clone(); }
            if tabs.len() > 1 {
                out["tab_active"] = json!(tabs.iter().position(|tab| *tab == front).unwrap_or(0));
                out["tabs"] = json!(tabs);
            }
            Some(out)
        }).collect();
        if panes.is_empty() { return None; }
        let surfaces: Vec<&Value> = window["surfaces"].as_array().into_iter().flatten().filter(|id| visible(id)).collect();
        Some(json!({ "idx": window["idx"], "active": window["active"], "aspect": window["aspect"], "name": window["name"], "surfaces": surfaces, "panes": panes }))
    }).collect();
    json!({ "ok": true, "windows": kept })
}

/// 방 이름 목록(`/sessions`)은 자리 순서라, 못 보는 방은 빈칸으로 자리만 지킨다.
pub(super) fn labels(rows: &[Value]) -> Value {
    let mut labels: Vec<String> = Vec::new();
    for row in rows {
        let Some(at) = row["window"].as_u64().map(|at| at as usize).filter(|at| *at < 512) else { continue };
        if labels.len() <= at { labels.resize(at + 1, String::new()); }
        labels[at] = row["room_label"].as_str().unwrap_or_default().to_owned();
    }
    json!({ "labels": labels })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn row(id: &str, key: &str, window: u64) -> Value {
        json!({ "id": id, "surface_key": key, "window": window, "room_label": format!("방{window}"), "mirror_of": null, "closed": false, "tab_of": null })
    }

    fn ids(rows: Option<Vec<Value>>) -> Vec<String> {
        let mut ids: Vec<String> = rows.unwrap_or_default().iter().map(|r| r["id"].as_str().unwrap().to_owned()).collect();
        ids.sort();
        ids
    }

    #[test]
    fn one_pane_stays_one_pane_even_when_its_number_is_reused() {
        let mut reach = Reach::new(Scope::Pane, "a", &[row("%1", "a", 0), row("%2", "b", 0)]).unwrap();
        assert_eq!(ids(reach.now(&[row("%1", "a", 0), row("%2", "b", 0)])), ["%1"]);
        assert!(reach.now(&[row("%1", "new", 0), row("%2", "b", 0)]).is_none(), "번호를 물려받은 새 칸이 보였다");
    }

    #[test]
    fn a_room_follows_who_leaves_and_who_joins() {
        let mut reach = Reach::new(Scope::Room, "a", &[row("%1", "a", 1), row("%2", "b", 1), row("%3", "c", 0)]).unwrap();
        assert_eq!(ids(reach.now(&[row("%1", "a", 1), row("%2", "b", 1), row("%4", "d", 1), row("%3", "c", 0)])), ["%1", "%2", "%4"]);
        assert_eq!(ids(reach.now(&[row("%1", "a", 1), row("%2", "b", 0), row("%4", "d", 1), row("%3", "c", 0)])), ["%1", "%4"], "나간 칸이 남았다");
        // 앞 방이 닫혀 번호가 당겨져도 같은 방이다.
        assert_eq!(ids(reach.now(&[row("%1", "a", 0), row("%4", "d", 0)])), ["%1", "%4"]);
    }

    #[test]
    fn moving_the_shared_pane_elsewhere_does_not_open_that_room() {
        let before = [row("%1", "a", 0), row("%2", "b", 0), row("%3", "c", 1), row("%4", "d", 1)];
        let mut reach = Reach::new(Scope::Room, "a", &before).unwrap();
        assert_eq!(ids(reach.now(&[row("%1", "a", 1), row("%2", "b", 0), row("%3", "c", 1), row("%4", "d", 1)])), ["%2"]);
        let mut alone = Reach::new(Scope::Room, "a", &[row("%1", "a", 0), row("%3", "c", 1), row("%4", "d", 1)]).unwrap();
        assert!(alone.now(&[row("%1", "a", 0), row("%3", "c", 0), row("%4", "d", 0)]).is_none());
    }

    #[test]
    fn mirrors_closed_panes_and_phone_shells_stay_out() {
        let mut mirror = row("%5", "m", 0);
        mirror["mirror_of"] = json!("다른 기기");
        let mut closed = row("%6", "x", 0);
        closed["closed"] = json!(true);
        let mut tab = row("%1", "a", 0);
        tab["tab_of"] = json!("%5");
        let rows = [tab, mirror, closed, row("web-1", "w", 0), row("%7", "", 0)];
        let mut reach = Reach::new(Scope::Computer, "a", &rows).unwrap();
        let seen = reach.now(&rows).unwrap();
        assert_eq!(ids(Some(seen.clone())), ["%1"]);
        assert!(seen[0]["tab_of"].is_null());
        assert!(Reach::new(Scope::Pane, "m", &rows).is_none());
    }

    #[test]
    fn the_map_names_only_what_may_be_seen() {
        let all = json!({ "windows": [
            { "idx": 0, "name": "비밀 방", "cwd": "/secret", "surfaces": ["%9"], "panes": [{ "surface": "%9", "x": 0, "y": 0, "w": 1, "h": 1 }] },
            { "idx": 1, "name": "방1", "cwd": "/x", "aspect": 1.5, "surfaces": ["%1", "%2"], "panes": [
                { "surface": "%2", "tabs": ["%2", "%1"], "tab_active": 0, "x": 0, "y": 0, "w": 5, "h": 5 }] } ] });
        let seen = windows(&all, &[row("%1", "a", 1)]);
        let text = seen.to_string();
        assert!(!text.contains("비밀") && !text.contains("secret") && !text.contains("%9") && !text.contains("%2"), "{text}");
        assert_eq!(seen["windows"][0]["panes"][0]["surface"], "%1");
        assert_eq!(labels(&[row("%1", "a", 1)]), json!({ "labels": ["", "방1"] }));
    }
}
