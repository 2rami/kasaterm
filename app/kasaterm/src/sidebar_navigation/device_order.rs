#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub(super) struct Order {
    pub(super) keys: Vec<String>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Side {
    Before,
    After,
}

impl Order {
    pub(super) fn new(keys: impl IntoIterator<Item = String>) -> Self {
        let mut order = Self::default();
        for key in keys {
            if !order.keys.contains(&key) { order.keys.push(key); }
        }
        order
    }

    pub(super) fn visible(&self, live: &[String]) -> Vec<String> {
        Self::new(self.keys.iter().filter(|key| live.contains(key)).chain(live.iter()).cloned()).keys
    }

    pub(super) fn moved(&self, live: &[String], source: &str, target: &str, side: Side) -> Option<Self> {
        if source == target || !live.iter().any(|key| key == source) || !live.iter().any(|key| key == target) {
            return None;
        }
        // A temporarily missing device must retain its saved place when it returns.
        let mut next = Self::new(self.keys.iter().chain(live).cloned());
        next.keys.retain(|key| key != source);
        let index = next.keys.iter().position(|key| key == target)? + usize::from(side == Side::After);
        next.keys.insert(index, source.to_string());
        (next.visible(live) != self.visible(live)).then_some(next)
    }
}

/// 끄는 탭이 끼어들 자리 — 커서와 가장 가까운 탭의 앞이나 뒤. 탭 줄에서 한 탭 높이 넘게 벗어나면 놓지 않은 것이다.
pub(super) fn insertion(tabs: &[(String, (f32, f32, f32, f32))], source: &str, (x, y): (f32, f32)) -> Option<(String, Side, (f32, f32, f32, f32))> {
    let away = |r: &(f32, f32, f32, f32)| ((r.0 - x).max(x - r.0 - r.2).max(0.0), (r.1 - y).max(y - r.1 - r.3).max(0.0));
    let (key, r) = tabs.iter().filter(|(key, _)| key != source)
        .min_by(|(_, a), (_, b)| { let (a, b) = (away(a), away(b)); (a.1, a.0).partial_cmp(&(b.1, b.0)).unwrap() })?;
    if away(r).1 > r.3 || away(r).0 > r.2 { return None; }
    Some((key.clone(), if x < r.0 + r.2 * 0.5 { Side::Before } else { Side::After }, *r))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn keys(values: &[&str]) -> Vec<String> { values.iter().map(|s| s.to_string()).collect() }

    #[test]
    fn local_and_remote_devices_move_in_both_directions() {
        let live = keys(&["", "mini", "pc"]);
        let order = Order::default().moved(&live, "pc", "", Side::Before).unwrap();
        assert_eq!(order.visible(&live), keys(&["pc", "", "mini"]));
        let order = order.moved(&live, "", "mini", Side::After).unwrap();
        assert_eq!(order.visible(&live), keys(&["pc", "mini", ""]));
        assert!(order.moved(&live, "pc", "mini", Side::Before).is_none());
    }

    #[test]
    fn snapshot_refresh_and_new_devices_do_not_reset_saved_order() {
        let order = Order::new(keys(&["pc", "", "mini", "pc"]));
        assert_eq!(order.visible(&keys(&["", "mini", "pc", "new"])), keys(&["pc", "", "mini", "new"]));
        assert_eq!(order.visible(&keys(&["", "mini"])), keys(&["", "mini"]));
        assert_eq!(order.visible(&keys(&["", "mini", "pc"])), keys(&["pc", "", "mini"]));
    }

    #[test]
    fn reordering_does_not_discard_missing_device_preferences() {
        let order = Order::new(keys(&["", "missing", "mini", "pc"]));
        let moved = order.moved(&keys(&["", "mini", "pc"]), "pc", "", Side::Before).unwrap();
        assert_eq!(moved.keys, keys(&["pc", "", "missing", "mini"]));
        assert!(order.moved(&keys(&["", "mini"]), "pc", "", Side::Before).is_none());
    }

    #[test]
    fn a_dragged_tab_lands_before_or_after_the_nearest_tab() {
        let tabs: Vec<_> = ["", "mini", "pc"].iter().enumerate().map(|(i, k)| (k.to_string(), (i as f32 * 60.0, 10.0, 60.0, 40.0))).collect();
        assert_eq!(insertion(&tabs, "pc", (5.0, 20.0)).map(|(k, s, _)| (k, s)), Some(("".into(), Side::Before)));
        assert_eq!(insertion(&tabs, "", (170.0, 20.0)).map(|(k, s, _)| (k, s)), Some(("pc".into(), Side::After)));
        assert_eq!(insertion(&tabs, "mini", (70.0, 20.0)).map(|(k, s, _)| (k, s)), Some(("".into(), Side::After)), "제 자리 위에서는 이웃 옆");
        assert!(insertion(&tabs, "pc", (5.0, 200.0)).is_none(), "탭 줄에서 멀면 놓지 않은 것이다");
    }
}
