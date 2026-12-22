//! 앱의 메뉴를 맥에서 NSMenu 로 연다. 메뉴를 여는 자리(우클릭·⋮·⋯)는 플랫폼 공통 그대로 열림 상태를 세우고,
//! 그리기 전에 `mac_promote_menus` 가 그 상태를 거둬 같은 항목 목록으로 NSMenu 를 연다 — 그래서 그리는 메뉴는 맥에서
//! 한 프레임도 안 그려지고, 열림 판정(`layer::popup_open`)도 메뉴가 열린 동안 서지 않는다.
//! 항목 목록·동작은 그리는 메뉴와 같은 함수를 쓴다.

use crate::macos_ui::menu::{Item, Shortcut};
use crate::macos_ui::menus::NativeMenu;
use crate::{ActionKind, App};

/// 그리는 메뉴의 아이콘 이름(lucide) → SF Symbols.
pub(crate) fn symbol(icon: &str) -> Option<&'static str> {
    Some(match icon {
        "paintbrush" => "paintbrush",
        "fullscreen" => "terminal",
        "plus" => "plus",
        "columns-2" => "rectangle.split.2x1",
        "rows-2" => "rectangle.split.1x2",
        "panel-top" => "rectangle.tophalf.inset.filled",
        "panel-top-dashed" => "rectangle.dashed",
        "maximize" => "arrow.up.left.and.arrow.down.right",
        "rotate-cw" => "arrow.clockwise",
        "external-link" => "macwindow.badge.plus",
        "x" => "xmark",
        "undo-2" => "arrow.uturn.backward",
        "power" => "power",
        "save" => "square.and.arrow.down",
        "trash-2" => "trash",
        "arrow-left-right" => "arrow.left.arrow.right",
        "arrow-right" => "arrow.right",
        "server" => "server.rack",
        "monitor" => "display",
        "columns-2-rooms" => "rectangle.split.3x1",
        "eye-off" => "eye.slash",
        "folder" => "folder",
        "git-branch" => "arrow.triangle.branch",
        "check" => "checkmark",
        "git-commit-horizontal" => "checkmark.circle",
        "arrow-up" => "arrow.up",
        "arrow-down" => "arrow.down",
        "github" => "arrow.triangle.pull",
        _ => return None,
    })
}

impl App {
    /// 그리는 메뉴의 열림 상태를 NSMenu 로 바꾼다. 그리기 직전(`RedrawRequested`)마다.
    pub(crate) fn mac_promote_menus(&mut self) {
        if let Some(pid) = self.handle_menu.take() {
            self.handle_menu_hits.clear();
            // ⋮·칸 머리를 누른 자리에 연다. 커서를 모르면(검증 실행의 강제 열기) 창 왼쪽 위 언저리.
            let at = if self.cursor_px.0 >= 0.0 { self.cursor_px } else { (80.0, 80.0) };
            let native = self.native_handle_menu(&pid);
            self.open_native_menu(native, at);
        }
        if let Some((x, y, wi, pane)) = self.sidebar_menu.take() {
            self.sidebar_menu_rects.clear();
            let native = self.native_sidebar_menu(wi, &pane);
            self.open_native_menu(native, (x, y));
        }
        self.promote_room_menu();
        self.promote_info_menus();
        self.promote_git_menus();
        if let Some((id, x, y)) = self.statusbar.clip_menu.take() {
            let mut native = NativeMenu::new();
            native.item(Item::new("", "복사"), move |app, _| app.copy_clip(id));
            native.item(Item::new("", "목록에서 삭제"), move |app, _| app.remove_clip(id));
            self.open_native_menu(native, (x, y));
        }
        if let Some(at) = self.file_tree.ctx_menu.take() {
            self.file_tree.ctx_menu_rects.clear();
            let mut native = NativeMenu::new();
            for (action, label, danger, sep_before) in crate::render::file_tree_column::ft_menu_items(&self.file_tree) {
                if sep_before {
                    native.separator();
                }
                native.item(Item::new("", label).danger(danger), move |app, _| app.run_ft_menu_action(action));
            }
            self.open_native_menu(native, at);
        }
    }

    fn native_handle_menu(&self, pid: &str) -> NativeMenu {
        let (header_visible, term_tab, chat) = {
            let ws = self.ws.lock().unwrap();
            let p = ws.panes.get(pid);
            (
                p.is_some_and(|p| p.has_header()),
                p.is_some_and(|p| p.tabs.get(p.active_tab).is_some_and(|t| t.term().is_some() || t.screen().is_some())),
                self.pane_view_toggle(&ws, pid),
            )
        };
        let zoomed = self.live_zoom() == Some(pid);
        let mut native = NativeMenu::new();
        for (icon, action) in crate::render::handle_menu_items(chat, header_visible, term_tab, self.lite) {
            let Some(tip) = crate::render::handle_menu_tip(action, chat, header_visible, zoomed) else { continue };
            let mut item = Item::new("", tip.label());
            item.symbol = symbol(icon);
            item.shortcut = tip.shortcut_label().as_deref().and_then(Shortcut::from_label);
            if action == ActionKind::Close {
                native.separator();
            }
            let pid = pid.to_string();
            native.item(item, move |app, event_loop| app.run_handle_menu_action(&pid, action, event_loop));
        }
        native
    }

    fn native_sidebar_menu(&self, wi: usize, pane: &str) -> NativeMenu {
        let pulse_label = crate::sidebar_pulse::menu_label(self.pulse.hidden);
        let menu = crate::render::sidebar::RowMenu {
            anchor: (0.0, 0.0),
            pane,
            room_is_list: self.room_body_is_list(wi),
            pulse_label,
            hidden: self.closed_panes.iter().any(|c| c.stashed && c.alive && c.pane_id == pane),
            undocked: self.aux.terminals.iter().any(|t| t.pane_id == pane),
            weather_on: self.weather.settings.enabled,
            weather_now: self.weather.pane_override(pane),
        };
        let weather_now = menu.weather_now;
        let mut native = NativeMenu::new();
        let mut weather = false;
        for (action, label) in crate::render::sidebar::row_menu_items(&menu) {
            let checked = action == crate::SidebarMenuAction::Weather(weather_now);
            if matches!(action, crate::SidebarMenuAction::Weather(_)) && !std::mem::replace(&mut weather, true) {
                native.separator();
            }
            let pane = pane.to_string();
            native.item(Item::new("", label).checked(checked), move |app, _| app.run_sidebar_menu_action(action, wi, &pane));
        }
        native
    }
}

impl App {
    /// git 칼럼의 경로·가지·커밋 ⌄ 메뉴. 머리(버튼) 바로 아래에 연다.
    fn promote_git_menus(&mut self) {
        use crate::git_panel::paint::{commit_menu_items, nested_repo_label, GIT_NESTED_MENU_ROWS, GIT_PATH_AUTO_LABEL};
        let below = |rect: Option<(f32, f32, f32, f32)>| rect.map(|(x, y, _, h)| (x, y + h + 2.0));
        let view = self.git.col_frame.clone().unwrap_or_default();
        if std::mem::take(&mut self.git.path_menu_open) {
            self.git.path_menu_rects.clear();
            self.git.path_menu_repo_rects.clear();
            if let Some(at) = below(self.git.path_hdr_rect) {
                let pinned = self.git.col_pinned_cwd.clone();
                let chosen = self.git_active_pane().and_then(|id| self.git.col_repo_choice.get(&id).cloned());
                let chosen = view.repos.iter().find(|r| Some(*r) == chosen.as_ref()).cloned();
                let mut native = NativeMenu::new();
                native.item(Item::new("", GIT_PATH_AUTO_LABEL).checked(pinned.is_none() && chosen.is_none()), |app, _| app.git_pin_repo(None));
                let nested: &[std::path::PathBuf] = if view.remote.is_none() { &view.repos } else { &[] };
                for (i, repo) in nested.iter().take(GIT_NESTED_MENU_ROWS).enumerate() {
                    let on = pinned.is_none() && chosen.as_ref() == Some(repo);
                    let repo = repo.clone();
                    native.item(Item::new("", nested_repo_label(i, &repo)).checked(on), move |app, _| app.git_choose_nested_repo(repo));
                }
                for repo in self.git_path_menu_repos(&view) {
                    let name = repo.file_name().and_then(|s| s.to_str()).unwrap_or("?").to_string();
                    let on = pinned.as_ref() == Some(&repo);
                    native.item(Item::new("", name).checked(on).detail(repo.display().to_string()), move |app, _| app.git_pin_repo(Some(repo)));
                }
                self.open_native_menu(native, at);
            }
        }
        if std::mem::take(&mut self.git.branch_menu_open) {
            self.git.branch_page_rects.clear();
            if let Some(at) = below(self.git.branch_hdr_rect) {
                // 가지 줄은 그리는 목록에서도 누를 거리가 없다(보기 전용) — 누르면 닫히기만 한다.
                let mut native = NativeMenu::new();
                let rows = crate::git_panel::sorted_branches(&view);
                let mut group = None;
                for branch in &rows {
                    if group != Some(branch.remote) {
                        group = Some(branch.remote);
                        let count = rows.iter().filter(|b| b.remote == branch.remote).count();
                        native.header(format!("{}  {count}", if branch.remote { "원격 브랜치" } else { "로컬 브랜치" }));
                    }
                    let icon = if branch.remote { "server.rack" } else { "arrow.triangle.branch" };
                    let item = Item::new("", branch.name.clone())
                        .symbol(icon)
                        .checked(branch.current)
                        .detail(crate::git_panel::branch_detail(&view, branch));
                    native.item(item, |_, _| {});
                }
                if rows.is_empty() {
                    native.note("브랜치 없음");
                }
                self.open_native_menu(native, at);
            }
        }
        if std::mem::take(&mut self.git.commit_menu_open) {
            self.git.commit_menu_rects.clear();
            if let Some((x, y, w, h)) = self.git.commit_caret_rect {
                let mut native = NativeMenu::new();
                for (icon, label, act) in commit_menu_items(&view) {
                    let mut item = Item::new("", label);
                    item.symbol = symbol(icon);
                    native.item(item, move |app, _| app.run_git_commit_action(act));
                }
                self.open_native_menu(native, ((x + w - 190.0).max(0.0), y + h + 4.0));
            }
        }
    }
}
