//! 네이티브 설정 화면의 방 수명 계약.
//!
//! 설정은 터미널 위에 덮는 웹뷰가 아니라 `windows` 목록 안의 내부 방이다. 다만
//! 셸을 가진 사용자 방과 달리 PTY·cwd·캐릭터·복원 기록이 전혀 없다. 이 차이를
//! 문자열 라벨이 아니라 `PaneContent::Settings`와 이 상태로 표현해야 새 기능이
//! 설정 방을 평범한 터미널 anchor로 오인하지 않는다.

use super::*;

/// BSP 트리에만 앉는 설정 화면의 유일한 leaf id. PTY id는 `%N`이라 충돌하지 않는다.
pub(crate) const SETTINGS_PANE_ID: &str =
    crate::internal_room::InternalRoomKind::Settings.pane_id();

/// 다음 렌더 단계가 웹 문맥 없이 읽을 수 있는 설정 화면 스냅샷.
#[allow(dead_code)] // 다음 단계의 native painter가 이 typed snapshot을 소비한다.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) struct SettingsSceneSnapshot {
    pub(crate) category: SettingsCat,
}

/// 설정 방 고유 상태. 방 인덱스는 일부러 저장하지 않는다.
///
/// 방 순서를 바꾸거나 앞쪽 방을 닫으면 인덱스는 흔들리지만 marker leaf는 그대로다.
/// 돌아갈 자리도 같은 이유로 window index가 아니라 pane id를 기억한다.
pub(crate) struct SettingsScene {
    category: SettingsCat,
    pub(crate) appearance_jump: Option<SettingsCat>,
    pub(crate) appearance_shell: crate::native_settings::appearance_shell::PreviewShell,
    pub(crate) weather_phase: crate::weather::indicator::Phase,
    return_pane: Option<String>,
    cache: crate::native_settings::SettingsCache,
    scroll: f32,
    scroll_max: f32,
    navigation_scroll: f32,
    pub(crate) query: String,
    hits: Vec<crate::native_settings::Hit>,
    keyboard_focus: Option<crate::native_settings::Target>,
    keyboard_anchor: Option<crate::native_settings::Rect>,
    pending_field_focus: Option<SettingsInput>,
    activation_keys: std::collections::HashSet<winit::keyboard::NamedKey>,
    view_height: f32,
    caret_rect: Option<crate::native_settings::Rect>,
    first_run: bool,
    /// 첫 실행 마법사를 설정 방이 아니라 사용자 방 위 모달로 띄웠다.
    onboarding_modal: bool,
    onboarding: crate::native_onboarding::State,
    field_backup: Option<crate::native_settings::FieldBackup>,
    field_dirty: bool,
    inspected_theme: Option<String>,
    dynamic_at: Option<std::time::Instant>,
    picker_drag: Option<(SettingsAction, crate::native_settings::Rect)>,
    pub(crate) range_drag: Option<crate::native_settings::RangeDrag>,
    sprite_slot: Option<(String, usize)>,
    field_select_all: bool,
    media: Arc<crate::settings_media::SettingsMediaCache>,
    media_started: std::time::Instant,
    multiline_layouts: Vec<crate::native_settings::MultilineLayout>,
    motion_preview_visible: bool,
    /// 제공자+계정 id별 사용량 상세 펼침. 같은 id가 Claude/Codex에 있어도 갈라진다.
    account_usage_expanded: std::collections::HashSet<String>,
    /// 펼쳐진 선택 상자와 그 목록의 스크롤.
    dropdown: Option<crate::native_settings::DropdownId>,
    dropdown_scroll: f32,
    dropdown_scroll_max: f32,
    disclosures: std::collections::HashSet<&'static str>,
}

impl Default for SettingsScene {
    fn default() -> Self {
        Self {
            category: SettingsCat::NAV[0],
            appearance_jump: None,
            appearance_shell: Default::default(),
            weather_phase: crate::weather::indicator::Phase::Working,
            return_pane: None,
            cache: crate::native_settings::SettingsCache::default(),
            scroll: 0.0,
            scroll_max: 0.0,
            navigation_scroll: 0.0,
            query: String::new(),
            hits: Vec::new(),
            keyboard_focus: None,
            keyboard_anchor: None,
            pending_field_focus: None,
            activation_keys: std::collections::HashSet::new(),
            view_height: 0.0,
            caret_rect: None,
            first_run: crate::onboarding::launch_pending(),
            onboarding_modal: false,
            onboarding: crate::native_onboarding::State::default(),
            field_backup: None,
            field_dirty: false,
            inspected_theme: None,
            dynamic_at: None,
            picker_drag: None,
            range_drag: None,
            sprite_slot: None,
            field_select_all: false,
            media: Arc::new(crate::settings_media::SettingsMediaCache::default()),
            media_started: std::time::Instant::now(),
            multiline_layouts: Vec::new(),
            motion_preview_visible: false,
            account_usage_expanded: std::collections::HashSet::new(),
            dropdown: None,
            dropdown_scroll: 0.0,
            dropdown_scroll_max: 0.0,
            disclosures: std::collections::HashSet::new(),
        }
    }
}

impl SettingsScene {
    pub(crate) fn disclosures(&self) -> &std::collections::HashSet<&'static str> {
        &self.disclosures
    }

    pub(crate) fn toggle_disclosure(&mut self, id: &'static str) {
        self.invalidate_hits();
        if !self.disclosures.remove(id) {
            self.disclosures.insert(id);
        }
    }
    #[allow(dead_code)] // 다음 단계의 native painter 진입점.
    pub(crate) fn snapshot(&self) -> SettingsSceneSnapshot {
        SettingsSceneSnapshot {
            category: self.category,
        }
    }

    pub(crate) fn enter(&mut self, category: Option<SettingsCat>, return_pane: Option<String>) {
        if let Some(category) = category {
            self.query.clear();
            self.set_category(category);
        }
        if return_pane.as_deref().is_some_and(|id| id != SETTINGS_PANE_ID) {
            self.return_pane = return_pane;
        }
    }

    pub(crate) fn return_pane(&self) -> Option<&str> {
        self.return_pane.as_deref()
    }

    pub(crate) fn cache(&self) -> &crate::native_settings::SettingsCache {
        &self.cache
    }

    pub(crate) fn refresh_cache(&mut self) {
        self.cache.refresh();
    }

    pub(crate) fn refresh_palette_cache(&mut self) {
        self.cache.refresh_palette();
    }

    pub(crate) fn refresh_media_cache(&mut self, plan: &crate::settings_media::MediaPlan) {
        if let Some(media) = Arc::get_mut(&mut self.media) {
            media.ensure(plan);
        } else {
            let mut media = crate::settings_media::SettingsMediaCache::default();
            media.ensure(plan);
            self.media = Arc::new(media);
        }
        self.media_started = std::time::Instant::now();
    }

    pub(crate) fn invalidate_media_cache(&mut self) {
        if let Some(media) = Arc::get_mut(&mut self.media) {
            media.invalidate();
        } else {
            self.media = Arc::new(crate::settings_media::SettingsMediaCache::default());
        }
    }

    pub(crate) fn media(&self) -> Arc<crate::settings_media::SettingsMediaCache> {
        self.media.clone()
    }

    pub(crate) fn media_elapsed(&self) -> std::time::Duration {
        self.media_started.elapsed()
    }

    pub(crate) fn set_account_cache(
        &mut self,
        accounts: Vec<crate::native_settings::AccountChoice>,
        shared: (Vec<crate::native_settings::SharedChoice>, Option<String>),
    ) {
        self.cache.set_accounts(accounts, shared);
    }

    pub(crate) fn refresh_device_cache(&mut self) {
        self.cache.refresh_devices();
    }

    pub(crate) fn account_usage_expanded(&self) -> &std::collections::HashSet<String> {
        &self.account_usage_expanded
    }

    pub(crate) fn toggle_account_usage(&mut self, key: String) {
        if !self.account_usage_expanded.remove(&key) {
            self.account_usage_expanded.insert(key);
        }
    }

    pub(crate) fn category(&self) -> SettingsCat {
        self.category
    }

    pub(crate) fn set_category(&mut self, category: SettingsCat) {
        self.appearance_jump = SettingsCat::APPEARANCE_SECTIONS.contains(&category).then_some(category);
        let category = match category {
            SettingsCat::Shell => SettingsCat::General,
            SettingsCat::Weather | SettingsCat::Statusbar => SettingsCat::Appearance,
            _ => category,
        };
        if category != SettingsCat::Appearance { self.appearance_shell.close(); }
        if self.category != category || category == SettingsCat::Appearance {
            self.category = category;
            self.scroll = 0.0;
            self.hits.clear();
            self.keyboard_focus = None;
            self.caret_rect = None;
            self.close_dropdown();
        }
    }

    pub(crate) fn dropdown(&self) -> Option<crate::native_settings::DropdownId> {
        self.dropdown.clone()
    }

    pub(crate) fn dropdown_scroll(&self) -> f32 {
        self.dropdown_scroll
    }

    pub(crate) fn toggle_dropdown(&mut self, id: crate::native_settings::DropdownId) {
        self.invalidate_hits();
        self.dropdown = if self.dropdown.as_ref() == Some(&id) { None } else { Some(id) };
        self.dropdown_scroll = 0.0;
        self.dropdown_scroll_max = 0.0;
    }

    /// 열려 있던 것을 닫았으면 `true`.
    pub(crate) fn close_dropdown(&mut self) -> bool {
        let was_open = self.dropdown.take().is_some();
        if was_open { self.invalidate_hits(); }
        self.dropdown_scroll = 0.0;
        self.dropdown_scroll_max = 0.0;
        was_open
    }

    pub(crate) fn dropdown_scroll_by(&mut self, delta: f32) -> bool {
        let next = (self.dropdown_scroll + delta).clamp(0.0, self.dropdown_scroll_max);
        let changed = (next - self.dropdown_scroll).abs() > f32::EPSILON;
        self.dropdown_scroll = next;
        if changed { self.invalidate_hits(); }
        changed
    }

    pub(crate) fn scroll(&self) -> f32 {
        self.scroll
    }

    pub(crate) fn navigation_scroll(&self) -> f32 {
        self.navigation_scroll
    }

    pub(crate) fn scroll_navigation(&mut self, delta: f32, max: f32) -> bool {
        let next = (self.navigation_scroll + delta).clamp(0.0, max.max(0.0));
        let changed = (next - self.navigation_scroll).abs() > f32::EPSILON;
        self.navigation_scroll = next;
        if changed { self.invalidate_hits(); }
        changed
    }

    pub(crate) fn scroll_by(&mut self, delta: f32) -> bool {
        let next = (self.scroll + delta).clamp(0.0, self.scroll_max);
        let changed = (next - self.scroll).abs() > f32::EPSILON;
        self.scroll = next;
        if changed { self.invalidate_hits(); }
        changed
    }

    pub(crate) fn finish_appearance_jump(&mut self, scroll: f32) -> bool {
        self.appearance_jump = None;
        let next = scroll.clamp(0.0, self.scroll_max);
        let changed = (next - self.scroll).abs() > f32::EPSILON;
        // Keep hit areas matched to the frame already on screen until the destination is painted.
        self.scroll = next;
        changed
    }

    pub(crate) fn invalidate_hits(&mut self) {
        self.hits.clear();
        self.keyboard_focus = None;
        self.caret_rect = None;
    }

    pub(crate) fn keyboard_focus(&self) -> Option<&crate::native_settings::Target> {
        self.keyboard_focus.as_ref()
    }

    pub(crate) fn keyboard_anchor(&self) -> Option<crate::native_settings::Rect> { self.keyboard_anchor }

    pub(crate) fn arm_activation_key(&mut self, key: winit::keyboard::NamedKey) {
        self.activation_keys.insert(key);
    }

    pub(crate) fn consume_activation_key(&mut self, key: winit::keyboard::NamedKey, pressed: bool, repeat: bool) -> bool {
        if !pressed { self.activation_keys.remove(&key) }
        else if repeat { self.activation_keys.contains(&key) }
        else { self.activation_keys.remove(&key); false }
    }

    pub(crate) fn prepare_field_focus(&mut self, field: SettingsInput) { self.pending_field_focus = Some(field); }

    pub(crate) fn field_is_current(&self, field: SettingsInput) -> bool {
        self.pending_field_focus == Some(field)
            || self.hits.iter().any(|hit| hit.target == crate::native_settings::Target::Focus(field))
            || (field == SettingsInput::AccentHex && self.hits.iter().any(|hit| {
                hit.target == crate::native_settings::Target::Setting(SettingsAction::PickerSV(field))
            }))
    }

    pub(crate) fn set_keyboard_focus(&mut self, target: Option<crate::native_settings::Target>) {
        self.keyboard_focus = target;
        if let Some(rect) = self.keyboard_hit().map(|hit| hit.layout_rect) {
            self.keyboard_anchor = Some(rect);
        }
    }

    pub(crate) fn keyboard_hit(&self) -> Option<&crate::native_settings::Hit> {
        let target = self.keyboard_focus.as_ref()?;
        crate::native_settings::keyboard_hits(&self.hits).into_iter()
            .find(|hit| crate::native_settings::same_keyboard_target(&hit.target, target)
                || (self.keyboard_anchor == Some(hit.layout_rect)
                    && crate::native_settings::same_stepper_target(&hit.target, target)))
    }

    pub(crate) fn advance_keyboard_focus(&mut self, reverse: bool) -> Option<crate::native_settings::Hit> {
        let choices = crate::native_settings::keyboard_hits(&self.hits);
        if choices.is_empty() { self.keyboard_focus = None; return None; }
        let current = self.keyboard_focus.as_ref().and_then(|target| choices.iter()
            .position(|hit| crate::native_settings::same_keyboard_target(&hit.target, target)));
        let index = match (current, reverse) {
            (Some(index), true) => (index + choices.len() - 1) % choices.len(),
            (Some(index), false) => (index + 1) % choices.len(),
            (None, true) => choices.len() - 1,
            (None, false) => 0,
        };
        let hit = (*choices[index]).clone();
        self.keyboard_focus = Some(hit.target.clone());
        self.keyboard_anchor = Some(hit.layout_rect);
        Some(hit)
    }

    pub(crate) fn scroll_page(&mut self, forward: bool) -> bool {
        let distance = self.view_height.max(40.0) * 0.8;
        self.scroll_by(if forward { distance } else { -distance })
    }

    /// 등록된 클릭 영역 전부. 화면을 눌러 보지 않고도 「눌릴 수 없는 것」을 셀 수
    /// 있게 검사 하네스에 연다(`KASATERM_AUTOHITAUDIT_MS`).
    pub(crate) fn hits(&self) -> &[crate::native_settings::Hit] {
        &self.hits
    }

    pub(crate) fn hit_at(&self, x: f32, y: f32) -> Option<&crate::native_settings::Hit> {
        self.hits.iter().rev().find(|hit| {
            let (rx, ry, rw, rh) = hit.rect;
            x >= rx && x < rx + rw && y >= ry && y < ry + rh
        })
    }

    pub(crate) fn multiline_layout(
        &self,
        field: SettingsInput,
    ) -> Option<&crate::native_settings::MultilineLayout> {
        self.multiline_layouts
            .iter()
            .find(|layout| layout.field == field)
    }

    pub(crate) fn motion_preview_visible(&self) -> bool {
        self.motion_preview_visible
    }

    pub(crate) fn finish_paint(
        &mut self,
        hits: Vec<crate::native_settings::Hit>,
        dropdown_scroll_max: f32,
        content_h: f32,
        view_h: f32,
        caret_rect: Option<crate::native_settings::Rect>,
        multiline_layouts: Vec<crate::native_settings::MultilineLayout>,
        motion_preview_visible: bool,
    ) {
        self.dropdown_scroll_max = dropdown_scroll_max.max(0.0);
        self.dropdown_scroll = self.dropdown_scroll.clamp(0.0, self.dropdown_scroll_max);
        self.scroll_max = (content_h - view_h).max(0.0);
        self.scroll = self.scroll.clamp(0.0, self.scroll_max);
        self.hits = hits;
        self.pending_field_focus = None;
        self.view_height = view_h;
        self.keyboard_focus = self.keyboard_hit().map(|hit| hit.target.clone());
        self.keyboard_anchor = self.keyboard_hit().map(|hit| hit.layout_rect);
        self.caret_rect = caret_rect;
        self.multiline_layouts = multiline_layouts;
        self.motion_preview_visible = motion_preview_visible;
    }

    pub(crate) fn caret_rect(&self) -> Option<crate::native_settings::Rect> {
        self.caret_rect
    }

    pub(crate) fn first_run(&self) -> bool {
        self.first_run
    }

    pub(crate) fn finish_onboarding(&mut self) {
        self.first_run = false;
        self.onboarding_modal = false;
    }

    pub(crate) fn onboarding_modal(&self) -> bool {
        self.first_run && self.onboarding_modal
    }

    pub(crate) fn onboarding(&self) -> &crate::native_onboarding::State {
        &self.onboarding
    }

    pub(crate) fn onboarding_mut(&mut self) -> &mut crate::native_onboarding::State {
        &mut self.onboarding
    }

    pub(crate) fn reset_scroll(&mut self) {
        self.scroll = 0.0;
        self.invalidate_hits();
    }

    pub(crate) fn inspected_theme(&self) -> Option<&str> {
        self.inspected_theme.as_deref()
    }

    pub(crate) fn toggle_inspected_theme(&mut self, id: String) {
        if self.inspected_theme.as_deref() == Some(id.as_str()) {
            self.inspected_theme = None;
        } else {
            self.inspected_theme = Some(id);
        }
    }

    pub(crate) fn dynamic_refresh_due(&mut self) -> bool {
        let due = self
            .dynamic_at
            .is_none_or(|at| at.elapsed() >= std::time::Duration::from_secs(2));
        if due {
            self.dynamic_at = Some(std::time::Instant::now());
        }
        due
    }

    pub(crate) fn begin_picker_drag(
        &mut self,
        action: SettingsAction,
        rect: crate::native_settings::Rect,
    ) {
        self.picker_drag = Some((action, rect));
    }

    pub(crate) fn picker_drag(&self) -> Option<(SettingsAction, crate::native_settings::Rect)> {
        self.picker_drag.clone()
    }

    pub(crate) fn end_picker_drag(&mut self) -> bool {
        self.picker_drag.take().is_some()
    }

    pub(crate) fn sprite_slot(&self) -> Option<(&str, usize)> {
        self.sprite_slot.as_ref().map(|(motion, frame)| (motion.as_str(), *frame))
    }

    pub(crate) fn toggle_sprite_slot(&mut self, motion: String, frame: usize) {
        if self.sprite_slot.as_ref().is_some_and(|(picked, at)| picked == &motion && *at == frame) {
            self.sprite_slot = None;
        } else {
            self.sprite_slot = Some((motion, frame));
        }
    }

    pub(crate) fn arm_field_backup(&mut self, backup: crate::native_settings::FieldBackup) {
        self.field_backup = Some(backup);
        self.field_dirty = false;
        self.field_select_all = false;
    }

    pub(crate) fn field_backup_matches(&self, field: SettingsInput) -> bool {
        self.field_backup
            .as_ref()
            .is_some_and(|backup| backup.field == field)
    }

    pub(crate) fn field_backup(&self) -> Option<crate::native_settings::FieldBackup> {
        self.field_backup.clone()
    }

    pub(crate) fn mark_field_dirty(&mut self) {
        self.field_dirty = true;
    }

    pub(crate) fn select_all_field(&mut self) {
        self.field_select_all = true;
    }

    pub(crate) fn clear_field_selection(&mut self) {
        self.field_select_all = false;
    }

    pub(crate) fn field_select_all(&self) -> bool {
        self.field_select_all
    }

    pub(crate) fn take_field_select_all(&mut self) -> bool {
        std::mem::take(&mut self.field_select_all)
    }

    pub(crate) fn take_field_backup(
        &mut self,
    ) -> (Option<crate::native_settings::FieldBackup>, bool) {
        (self.field_backup.take(), std::mem::take(&mut self.field_dirty))
    }

    pub(crate) fn leave(&mut self) {
        self.appearance_shell.close();
        self.return_pane = None;
        self.hits.clear();
        self.caret_rect = None;
        self.field_backup = None;
        self.field_dirty = false;
        self.inspected_theme = None;
        self.dynamic_at = None;
        self.picker_drag = None;
        self.range_drag = None;
        self.sprite_slot = None;
        self.field_select_all = false;
        self.media = Arc::new(crate::settings_media::SettingsMediaCache::default());
        self.multiline_layouts.clear();
        self.motion_preview_visible = false;
    }
}

#[cfg(test)]
pub(crate) fn is_settings_layout(layout: &kasa_pty::PtyLayout) -> bool {
    crate::internal_room::is_layout(
        layout,
        crate::internal_room::InternalRoomKind::Settings,
    )
}

#[cfg(test)]
pub(crate) fn should_persist_layout(layout: &kasa_pty::PtyLayout) -> bool {
    crate::internal_room::should_persist_layout(layout)
}

/// 설정 marker를 대상으로 삼으면 안 되는 pane 구조 변경 종류.
pub(crate) use crate::internal_room::InternalMutation as SettingsMutation;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum SettingsToggle {
    OpenOrFocus,
    ReturnToUser,
}

fn settings_toggle(active: bool, category: Option<SettingsCat>) -> SettingsToggle {
    if active && category.is_none() {
        SettingsToggle::ReturnToUser
    } else {
        SettingsToggle::OpenOrFocus
    }
}

#[cfg(test)]
pub(crate) fn pane_operation_allowed(pane: &str, _mutation: SettingsMutation) -> bool {
    crate::internal_room::pane_operation_allowed(pane, _mutation)
}

/// 렌더가 이미 `Workspace` lock을 잡은 채 호출할 수 있으므로 sentinel 비교만 한다.
/// Settings pane은 생성 시 이 고정 id를 쓰며 다른 id로 바뀌지 않는다.
#[cfg(test)]
pub(crate) fn is_settings_pane(pane: &str) -> bool {
    crate::internal_room::InternalRoomKind::from_pane(pane)
        == Some(crate::internal_room::InternalRoomKind::Settings)
}

/// 복원 파일에 내부 방이 잘못 실렸던 개발판도 안전하게 읽기 위한 표식 판정.
/// 정식 저장 경로는 이 노드를 애초에 쓰지 않는다.
#[cfg(test)]
pub(crate) fn is_saved_settings_window(node: &serde_json::Value) -> bool {
    crate::internal_room::is_saved_window(node)
}

impl App {
    /// 현재 세션에 있는 설정 방. marker를 찾아 매번 계산하므로 reorder에 강하다.
    pub(crate) fn settings_room_index(&self) -> Option<usize> {
        self.internal_room_index(crate::internal_room::InternalRoomKind::Settings)
    }

    pub(crate) fn settings_room_active(&self) -> bool {
        self.internal_room_active(crate::internal_room::InternalRoomKind::Settings)
    }

    /// 첫 실행 안내 패널이 사용자 방 오른쪽에 떠 있다. 설정 방에서 열었으면 방이 그린다.
    pub(crate) fn onboarding_modal(&self) -> bool {
        self.settings_scene.onboarding_modal() && !self.settings_room_active()
    }

    /// 안내 패널 자리 — 오른쪽 기둥(창이 좁아 기둥이 작업 영역을 덮으면 창 전체).
    pub(crate) fn onboarding_panel_rect(&self) -> Option<crate::native_settings::Rect> {
        if !self.onboarding_modal() {
            return None;
        }
        let window = self.window.as_ref()?;
        let scale = self.effective_scale();
        let size = window.inner_size();
        let (w, h) = (size.width as f32 / scale, size.height as f32 / scale);
        let panel_w = if self.side_column_covers_workspace() { w } else { self.git_col_w() };
        Some((w - panel_w, crate::TITLE_HEIGHT, panel_w, (h - crate::TITLE_HEIGHT - self.status_h()).max(1.0)))
    }

    /// 패널이 키를 받는가 — 패널의 입력칸·선택 상자를 쓰는 동안만. 그 밖의 키는 실제 칸으로 간다.
    pub(crate) fn onboarding_takes_keys(&self) -> bool {
        self.onboarding_modal() && (self.settings_input.is_some() || self.settings_scene.dropdown().is_some())
    }

    /// 안내 패널이 열리고 닫힐 때 칸 폭이 바뀐다 — 셸에 새 크기를 알린다.
    pub(crate) fn reflow_for_onboarding_panel(&mut self) {
        let (cols, rows) = self.window_cells();
        self.resize_backend(cols, rows);
        self.chrome_dirty = true;
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
    }

    /// 설정 화면이 그리기·입력을 받는다 — 설정 방이거나 첫 실행 모달.
    pub(crate) fn settings_scene_live(&self) -> bool {
        self.settings_room_active() || self.onboarding_modal()
    }

    /// 첫 실행은 설정 방으로 넘기지 않고 실제 첫 칸 옆에 안내 패널을 띄운다 — 설정 안에서 시작하는 것처럼 보였고,
    /// 미리보기보다 진짜 칸에서 에이전트를 켜는 것이 먼저다(2026-11-29).
    pub(crate) fn open_onboarding_modal(&mut self) -> bool {
        if !self.settings_scene.first_run() || self.windows.is_empty() {
            return false;
        }
        let return_pane = self.active_user_pane();
        self.settings_scene.enter(None, return_pane);
        self.settings_scene.onboarding_modal = true;
        self.settings_scene.refresh_cache();
        self.refresh_native_settings_dynamic_cache();
        self.refresh_native_settings_media_cache();
        self.begin_native_onboarding();
        self.reflow_for_onboarding_panel();
        true
    }

    #[allow(dead_code)] // 다음 단계의 native painter 진입점.
    pub(crate) fn settings_scene_snapshot(&self) -> Option<SettingsSceneSnapshot> {
        self.settings_room_active()
            .then(|| self.settings_scene.snapshot())
    }

    /// pane 구조를 바꾸기 직전에 통과해야 하는 단일 관문. enum 인자를 강제해 새
    /// 호출자가 단순 "settings 아님" 검사를 복사하지 않고 작업 종류를 명시하게 한다.
    /// 파일·웹처럼 요청 pane이 없거나 이미 사라졌으면 현재 pane으로 폴백하는
    /// 진입점용. 반환된 값은 항상 BSP의 바깥 leaf이고 Settings marker가 아니다.
    pub(crate) fn resolve_user_mutation_anchor(
        &self,
        requested: Option<&str>,
        mutation: SettingsMutation,
    ) -> anyhow::Result<String> {
        let anchor = {
            let ws = self.ws.lock().unwrap();
            let resolve = |pane: &str| {
                if ws.panes.contains_key(pane) {
                    Some(pane.to_string())
                } else {
                    ws.outer_for_pty(pane)
                }
            };
            requested
                .and_then(resolve)
                .or_else(|| {
                    ws.active_pane.as_deref().map(|pane| {
                        ws.outer_for_pty(pane)
                            .unwrap_or_else(|| pane.to_string())
                    })
                })
        }
        .ok_or_else(|| anyhow::anyhow!("기준 pane 이 없다"))?;
        self.ensure_user_mutation_target(&anchor, mutation)?;
        Ok(anchor)
    }

    pub(crate) fn user_room_count(&self) -> usize {
        self.windows.len().saturating_sub(self.internal_room_count())
    }

    /// 기어/⌘, 진입점. 이미 만든 방이 있으면 그것을 재사용하고, 없을 때만 PTY 없는
    /// marker 방을 하나 만든다.
    pub(crate) fn open_settings_room(&mut self, category: Option<SettingsCat>) -> bool {
        // lite 의 설정은 「색」 한 칸뿐이다 — 어느 딥링크로 들어와도 모양 페이지로.
        let category = if self.lite { Some(SettingsCat::Appearance) } else { category };
        // 아로나/보드 자식 웹뷰가 떠 있으면 native 방 위를 계속 덮는다. 설정으로
        // 들어가는 순간 먼저 걷어 한 화면의 소유자를 하나로 만든다.
        self.close_inline_web();
        let return_pane = self.active_user_pane();
        self.settings_scene.enter(category, return_pane);
        // HTTP/모바일이 설정 방이 닫힌 동안 값을 바꿀 수 있다. `ready`는 한 번
        // 그렸다는 뜻일 뿐 최신이라는 뜻이 아니므로, 재진입마다 파일을 다시 읽는다.
        self.settings_scene.refresh_cache();
        self.refresh_native_settings_dynamic_cache();
        self.refresh_native_settings_media_cache();

        if let Some(idx) = self.settings_room_index() {
            if idx != self.active_window {
                self.switch_window(idx);
            }
            self.begin_native_onboarding();
            self.chrome_dirty = true;
            if let Some(window) = self.window.as_ref() {
                window.request_redraw();
            }
            self.prime_hit_areas();
            return true;
        }

        if self.windows.is_empty() {
            // 정상 부팅은 언제나 사용자 방 하나를 먼저 만든다. 이 가드는 설정 방만
            // 남는 상태를 만들지 않는 마지막 안전망이다.
            return false;
        }

        self.commit_room_rename();
        self.zoomed_pane = None;
        self.windows[self.active_window] = self.pty_layout.take();
        self.windows.push(None);
        self.active_window = self.windows.len() - 1;
        self.win_tab_reveal(self.active_window);

        let mut tab = PaneTab::default();
        tab.content = PaneContent::Settings;
        tab.title = Some(crate::internal_room::InternalRoomKind::Settings.label().to_string());
        tab.title_pinned = true;
        let pane = PaneState {
            tabs: vec![tab],
            dirty: true,
            ..Default::default()
        };
        {
            let mut ws = self.ws.lock().unwrap();
            ws.panes.insert(SETTINGS_PANE_ID.to_string(), pane);
            ws.active_pane = Some(SETTINGS_PANE_ID.to_string());
        }
        self.pty_layout = Some(kasa_pty::PtyLayout::single(SETTINGS_PANE_ID));
        self.window_labels_at = None;
        self.chrome_dirty = true;
        self.publish_pty_layout();
        self.begin_native_onboarding();
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
        self.prime_hit_areas();
        true
    }

    /// 방금 연 화면의 클릭 영역을 지금 채운다.
    ///
    /// 클릭 영역은 **그리면서** 등록된다. 여는 즉시 한 프레임 그려 두지 않으면 그
    /// 사이에 온 클릭이 어느 영역에도 안 맞아 통째로 사라진다 — 사람 눈에는
    /// 「열자마자 누르면 가끔 안 먹는다」가 된다(2026-09-05 지적 「설정창 열릴 때
    /// 뭔가 안 눌리는 것」). `request_redraw` 는 다음 프레임을 예약할 뿐이라
    /// 그 공백을 못 메운다 — 실측으로 12~96ms 였고, 사람의 두 번째 클릭이 충분히
    /// 들어오는 틈이다.
    pub(crate) fn prime_hit_areas(&mut self) {
        self.render_frame();
    }

    pub(crate) fn toggle_settings_room(&mut self, category: Option<SettingsCat>) {
        match settings_toggle(self.settings_room_active(), category) {
            SettingsToggle::ReturnToUser => {
                self.return_from_settings_room();
            }
            SettingsToggle::OpenOrFocus => {
                self.open_settings_room(category);
            }
        }
    }

    /// 기어/⌘,로 설정에서 빠져나갈 때는 방을 보관한 채 마지막 사용자 방만 다시
    /// 앞으로 가져온다. 삭제는 ⌘W·×·Esc가 `close_settings_room`으로 명시한다.
    pub(crate) fn return_from_settings_room(&mut self) -> bool {
        let Some(settings_idx) = self.settings_room_index() else {
            return false;
        };
        if settings_idx != self.active_window {
            return false;
        }
        let target = self
            .settings_scene
            .return_pane()
            .and_then(|pane| self.window_of_pane(pane))
            .filter(|idx| *idx != settings_idx)
            .or_else(|| (0..self.windows.len()).find(|idx| *idx != settings_idx));
        let Some(target) = target else {
            return false;
        };
        self.native_settings_blur();
        self.switch_window(target);
        true
    }

    /// 설정 방만 즉시 걷고 마지막 사용자 pane의 방으로 돌아간다. 작업 확인창을 띄울
    /// 대상도, 죽일 PTY도 없다.
    pub(crate) fn close_settings_room(&mut self) -> bool {
        let Some(settings_idx) = self.settings_room_index() else {
            return false;
        };
        if self.user_room_count() == 0 {
            return false;
        }
        self.native_settings_blur();

        let was_active = settings_idx == self.active_window;
        let return_idx = self
            .settings_scene
            .return_pane()
            .and_then(|pane| self.window_of_pane(pane))
            .filter(|idx| *idx != settings_idx)
            .or_else(|| (0..self.windows.len()).find(|idx| *idx != settings_idx));

        if was_active {
            self.pty_layout.take();
        }
        self.windows.remove(settings_idx);
        {
            let mut ws = self.ws.lock().unwrap();
            ws.panes.remove(SETTINGS_PANE_ID);
            ws.pid_to_pane.remove(SETTINGS_PANE_ID);
            ws.pane_room.remove(SETTINGS_PANE_ID);
            ws.pane_character.remove(SETTINGS_PANE_ID);
            ws.pane_window.remove(SETTINGS_PANE_ID);
        }

        if was_active {
            let old_target = return_idx.unwrap_or(0);
            let target = old_target.saturating_sub(usize::from(old_target > settings_idx));
            self.active_window = target.min(self.windows.len().saturating_sub(1));
            self.pty_layout = self.windows[self.active_window].take();
            let preferred = self.settings_scene.return_pane().map(str::to_string);
            let focus = preferred.filter(|pane| {
                self.pty_layout
                    .as_ref()
                    .is_some_and(|layout| layout.leaves().contains(&pane.as_str()))
            });
            let focus = focus.or_else(|| {
                self.pty_layout
                    .as_ref()
                    .and_then(|layout| layout.leaves().first().map(|pane| pane.to_string()))
            });
            self.ws.lock().unwrap().active_pane = focus;
            self.handoff_ime_to_active_surface();
        } else if settings_idx < self.active_window {
            self.active_window -= 1;
        }

        // 설정 방 뒤의 사용자 인덱스가 한 칸 당겨지므로 인덱스를 키로 쓰는 chrome
        // 상태도 같은 규칙으로 옮긴다.
        let remap = |idx: usize| {
            crate::internal_room::remap_after_removal(idx, settings_idx).unwrap_or(0)
        };
        self.window_name_override = std::mem::take(&mut self.window_name_override)
            .into_iter()
            .filter(|(idx, _)| *idx != settings_idx)
            .map(|(idx, name)| (remap(idx), name))
            .collect();
        self.window_alert = std::mem::take(&mut self.window_alert)
            .into_iter()
            .filter(|idx| *idx != settings_idx)
            .map(remap)
            .collect();
        self.collapsed_windows = std::mem::take(&mut self.collapsed_windows)
            .into_iter()
            .filter(|idx| *idx != settings_idx)
            .map(remap)
            .collect();
        self.room_list_body = std::mem::take(&mut self.room_list_body)
            .into_iter()
            .filter(|(idx, _)| *idx != settings_idx)
            .map(|(i, v)| (remap(i), v))
            .collect();
        self.expand_anim = self
            .expand_anim
            .filter(|(idx, _, _)| *idx != settings_idx)
            .map(|(idx, opening, at)| (remap(idx), opening, at));
        for closed in &mut self.closed_panes {
            closed.window = remap(closed.window);
        }

        self.settings_scene.leave();
        self.window_labels_at = None;
        self.win_tab_reveal(self.active_window);
        self.chrome_dirty = true;
        let (cols, rows) = self.window_cells();
        self.resize_backend(cols, rows);
        self.publish_pty_layout();
        if let Some(window) = self.window.as_ref() {
            window.request_redraw();
        }
        true
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn explicit_settings_links_clear_a_filter_that_could_hide_the_destination() {
        let mut scene = SettingsScene::default();
        scene.query = "계정".into();
        scene.set_category(SettingsCat::Accounts);
        assert_eq!(scene.query, "계정");
        scene.enter(Some(SettingsCat::Appearance), None);
        assert!(scene.query.is_empty());
        assert_eq!(scene.category(), SettingsCat::Appearance);
    }

    #[test]
    fn detail_groups_start_closed_and_retain_state_across_categories() {
        let mut scene = SettingsScene::default();
        assert!(scene.disclosures().is_empty());
        scene.toggle_disclosure("agent");
        scene.set_category(SettingsCat::Appearance);
        assert!(scene.disclosures().contains("agent"));
        scene.toggle_disclosure("agent");
        assert!(scene.disclosures().is_empty());
    }

    #[test]
    fn marker_finds_singleton_after_room_reorder() {
        let user_a = kasa_pty::PtyLayout::single("%1");
        let settings = kasa_pty::PtyLayout::single(SETTINGS_PANE_ID);
        let user_b = kasa_pty::PtyLayout::single("%2");
        let mut rooms = vec![user_a, settings, user_b];
        assert_eq!(rooms.iter().position(is_settings_layout), Some(1));
        rooms.swap(0, 2);
        assert_eq!(rooms.iter().position(is_settings_layout), Some(1));
        rooms.swap(1, 2);
        assert_eq!(rooms.iter().position(is_settings_layout), Some(2));
        assert_eq!(rooms.iter().filter(|r| is_settings_layout(r)).count(), 1);
    }

    #[test]
    fn settings_window_is_omitted_and_user_windows_keep_their_order() {
        let layouts = [
            kasa_pty::PtyLayout::single("%1"),
            kasa_pty::PtyLayout::single(SETTINGS_PANE_ID),
            kasa_pty::PtyLayout::single("%2"),
        ];
        let saved: Vec<_> = layouts.iter().filter(|layout| should_persist_layout(layout)).collect();
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[0].leaves(), vec!["%1"]);
        assert_eq!(saved[1].leaves(), vec!["%2"]);
    }

    #[test]
    fn close_remaps_only_rooms_after_the_internal_room() {
        assert_eq!(crate::internal_room::remap_after_removal(0, 1), Some(0));
        assert_eq!(crate::internal_room::remap_after_removal(1, 1), None);
        assert_eq!(crate::internal_room::remap_after_removal(2, 1), Some(1));
    }

    #[test]
    fn scene_keeps_return_pane_and_deep_link_category() {
        let mut scene = SettingsScene::default();
        scene.enter(Some(SettingsCat::Appearance), Some("%7".into()));
        assert_eq!(scene.snapshot().category, SettingsCat::Appearance);
        assert_eq!(scene.return_pane(), Some("%7"));

        // 설정 방에서 카테고리만 바꿀 때 marker를 돌아갈 pane로 덮지 않는다.
        scene.enter(Some(SettingsCat::Claude), Some(SETTINGS_PANE_ID.into()));
        assert_eq!(scene.snapshot().category, SettingsCat::Claude);
        assert_eq!(scene.return_pane(), Some("%7"));
        scene.leave();
        assert_eq!(scene.return_pane(), None);
    }

    #[test]
    fn settings_leaf_is_never_a_user_operation_anchor() {
        for mutation in SettingsMutation::ALL {
            assert!(!pane_operation_allowed(SETTINGS_PANE_ID, mutation));
            assert!(pane_operation_allowed("%0", mutation));
        }
        assert_eq!(crate::internal_room::InternalRoomKind::Settings.label(), "설정");
    }

    #[test]
    fn settings_marker_check_is_lock_free_and_exact() {
        assert!(is_settings_pane(SETTINGS_PANE_ID));
        assert!(!is_settings_pane("%0"));
        assert!(!is_settings_pane("kasaterm-settings"));
    }

    #[test]
    fn gear_returns_without_deleting_the_singleton_room() {
        assert_eq!(settings_toggle(true, None), SettingsToggle::ReturnToUser);
        assert_eq!(settings_toggle(false, None), SettingsToggle::OpenOrFocus);
        assert_eq!(
            settings_toggle(true, Some(SettingsCat::Claude)),
            SettingsToggle::OpenOrFocus
        );
    }

    #[test]
    fn every_direct_pane_creator_passes_the_typed_settings_gate_first() {
        fn between<'a>(src: &'a str, start: &str, end: &str) -> &'a str {
            src.split_once(start)
                .unwrap_or_else(|| panic!("missing function start: {start}"))
                .1
                .split_once(end)
                .unwrap_or_else(|| panic!("missing function end: {end}"))
                .0
        }
        fn before(body: &str, gate: &str, mutation: &str) {
            let gate_at = body
                .find(gate)
                .unwrap_or_else(|| panic!("missing settings gate: {gate}"));
            let mutation_at = body
                .find(mutation)
                .unwrap_or_else(|| panic!("missing mutation: {mutation}"));
            assert!(
                gate_at < mutation_at,
                "settings gate must run before {mutation}"
            );
        }

        let session = concat!(include_str!("session/remote_rooms.rs"), include_str!("session/file_tree.rs"));
        before(
            between(session, "pub(crate) fn spawn_remote_pane", "pub(crate) fn mirror_remote_pane"),
            "SettingsMutation::RemotePane",
            "remote::connect(",
        );
        before(
            between(session, "pub(crate) fn mirror_remote_pane", "pub(crate) fn reveal_pane_tab"),
            "SettingsMutation::RemoteMirror",
            "remote::open_view(",
        );
        before(
            between(session, "pub(crate) fn open_file(", "pub(crate) fn open_markdown_window"),
            "SettingsMutation::FilePreview",
            "panes.insert(new_id.clone(), ps)",
        );

        let webpane = include_str!("webpane.rs");
        before(
            between(webpane, "pub(crate) fn open_web_pane", "pub(crate) fn sync_web_hosts"),
            "SettingsMutation::WebPane",
            "spawn_web_host",
        );
    }

    #[test]
    fn scene_paint_contract_clamps_scroll_and_uses_topmost_hit() {
        use crate::native_settings::{Hit, HitCursor, Target};

        let mut scene = SettingsScene::default();
        scene.finish_onboarding();
        scene.set_category(SettingsCat::Appearance);
        let bottom = Hit {
            target: Target::Category(SettingsCat::General),
            rect: (0.0, 0.0, 20.0, 20.0),
            layout_rect: (0.0, 0.0, 20.0, 20.0),
            cursor: HitCursor::Pointer,
        };
        let top = Hit {
            target: Target::Category(SettingsCat::Claude),
            rect: (5.0, 5.0, 10.0, 10.0),
            layout_rect: (5.0, 5.0, 10.0, 10.0),
            cursor: HitCursor::Pointer,
        };
        scene.finish_paint(
            vec![bottom, top],
            0.0,
            300.0,
            100.0,
            Some((4.0, 5.0, 2.0, 12.0)),
            vec![crate::native_settings::MultilineLayout {
                field: SettingsInput::FeedbackBody,
                rect: (10.0, 20.0, 200.0, 100.0),
                rows: vec![crate::native_settings::VisualRow {
                    start: 0,
                    len: 1,
                    caret_xs: vec![0.0, 12.0],
                }],
                first_line: 0,
                visible_lines: 4,
            }],
            true,
        );
        assert_eq!(scene.category(), SettingsCat::Appearance);
        assert_eq!(scene.caret_rect(), Some((4.0, 5.0, 2.0, 12.0)));
        assert!(scene.motion_preview_visible());
        assert!(scene.multiline_layout(SettingsInput::FeedbackBody).is_some());
        assert!(matches!(
            scene.hit_at(8.0, 8.0).map(|hit| &hit.target),
            Some(Target::Category(SettingsCat::Claude))
        ));
        assert!(scene.scroll_by(500.0));
        assert_eq!(scene.scroll(), 200.0);
        assert!(scene.hit_at(8.0, 8.0).is_none());
        assert!(scene.caret_rect().is_none());
        assert!(!scene.first_run());

        scene.arm_field_backup(crate::native_settings::FieldBackup {
            field: SettingsInput::Shell,
            value: "/bin/zsh".to_string(),
            caret: 9,
        });
        assert!(scene.field_backup_matches(SettingsInput::Shell));
        scene.mark_field_dirty();
        let (backup, dirty) = scene.take_field_backup();
        assert!(dirty);
        assert_eq!(backup.map(|value| value.value), Some("/bin/zsh".to_string()));
    }

    fn keyboard_test_hit(target: crate::native_settings::Target, x: f32) -> crate::native_settings::Hit {
        let rect = (x, 10.0, 26.0, 26.0);
        crate::native_settings::Hit { target, rect, layout_rect: rect, cursor: crate::native_settings::HitCursor::Pointer }
    }

    fn keyboard_test_paint(scene: &mut SettingsScene, hits: Vec<crate::native_settings::Hit>) {
        scene.finish_paint(hits, 0.0, 500.0, 100.0, None, Vec::new(), false);
    }

    #[test]
    fn appearance_links_open_sections_in_one_page() {
        let mut scene = SettingsScene::default();
        for section in SettingsCat::APPEARANCE_SECTIONS {
            scene.set_category(section);
            assert_eq!(scene.category(), SettingsCat::Appearance);
            assert_eq!(scene.appearance_jump, Some(section));
        }
        scene.set_category(SettingsCat::Appearance);
        assert_eq!(scene.appearance_jump, None);
        assert_eq!(scene.scroll(), 0.0);
    }

    #[test]
    fn keyboard_focus_cycles_forward_backward_and_rejects_stale_categories() {
        use crate::native_settings::Target;
        let mut scene = SettingsScene::default();
        scene.set_category(SettingsCat::Claude);
        let first = Target::Setting(SettingsAction::ToggleCharacterAppearance);
        let second = Target::Setting(SettingsAction::ToggleClaudePersona);
        keyboard_test_paint(&mut scene, vec![keyboard_test_hit(first.clone(), 0.0), keyboard_test_hit(second.clone(), 40.0)]);
        assert_eq!(scene.advance_keyboard_focus(false).unwrap().target, first);
        assert_eq!(scene.advance_keyboard_focus(false).unwrap().target, second);
        assert_eq!(scene.advance_keyboard_focus(true).unwrap().target, first);
        assert_eq!(scene.advance_keyboard_focus(true).unwrap().target, second);
        scene.set_category(SettingsCat::Appearance);
        assert!(scene.keyboard_hit().is_none());
        assert!(scene.advance_keyboard_focus(false).is_none());
    }

    #[test]
    fn keyboard_focus_updates_toggle_and_stepper_values_without_changing_controls() {
        use crate::native_settings::Target;
        let mut scene = SettingsScene::default();
        let before = Target::Setting(SettingsAction::AgentStatuslineCustom(true));
        keyboard_test_paint(&mut scene, vec![keyboard_test_hit(before, 0.0)]);
        scene.advance_keyboard_focus(false);
        let after = Target::Setting(SettingsAction::AgentStatuslineCustom(false));
        keyboard_test_paint(&mut scene, vec![keyboard_test_hit(after.clone(), 0.0)]);
        assert_eq!(scene.keyboard_hit().unwrap().target, after);
        keyboard_test_paint(&mut scene, vec![
            keyboard_test_hit(Target::Setting(SettingsAction::StatusBarH(28)), 0.0),
            keyboard_test_hit(Target::Setting(SettingsAction::StatusBarH(32)), 50.0),
        ]);
        scene.advance_keyboard_focus(true);
        keyboard_test_paint(&mut scene, vec![
            keyboard_test_hit(Target::Setting(SettingsAction::StatusBarH(30)), 0.0),
            keyboard_test_hit(Target::Setting(SettingsAction::StatusBarH(34)), 50.0),
        ]);
        assert_eq!(scene.keyboard_hit().unwrap().target, Target::Setting(SettingsAction::StatusBarH(34)));
        keyboard_test_paint(&mut scene, vec![]);
        assert!(scene.keyboard_hit().is_none());
    }

    #[test]
    fn keyboard_scroll_and_dropdown_changes_invalidate_unpainted_targets() {
        use crate::native_settings::{DropdownId, Target};
        let mut scene = SettingsScene::default();
        keyboard_test_paint(&mut scene, vec![keyboard_test_hit(Target::Close, 0.0)]);
        scene.advance_keyboard_focus(false);
        assert!(scene.scroll_page(true));
        assert!(scene.keyboard_hit().is_none());
        keyboard_test_paint(&mut scene, vec![keyboard_test_hit(Target::Close, 0.0)]);
        scene.advance_keyboard_focus(false);
        scene.toggle_dropdown(DropdownId::UiFont);
        assert!(scene.keyboard_hit().is_none());
        scene.close_dropdown();
        assert!(scene.keyboard_hit().is_none());
    }

    #[test]
    fn activation_keys_remain_latched_across_focus_changes_until_key_up() {
        use winit::keyboard::NamedKey;
        let mut scene = SettingsScene::default();
        scene.arm_activation_key(NamedKey::Enter);
        scene.arm_activation_key(NamedKey::Space);
        scene.arm_activation_key(NamedKey::Escape);
        scene.set_category(SettingsCat::Appearance);
        scene.prepare_field_focus(SettingsInput::Shell);
        assert!(scene.consume_activation_key(NamedKey::Enter, true, true));
        assert!(scene.consume_activation_key(NamedKey::Space, true, true));
        assert!(scene.consume_activation_key(NamedKey::Enter, false, false));
        assert!(!scene.consume_activation_key(NamedKey::Enter, true, true));
        assert!(scene.consume_activation_key(NamedKey::Space, true, true));
        assert!(scene.consume_activation_key(NamedKey::Space, false, false));
        assert!(scene.consume_activation_key(NamedKey::Escape, true, true));
        assert!(scene.consume_activation_key(NamedKey::Escape, false, false));
        assert!(!scene.consume_activation_key(NamedKey::Escape, true, true));
        scene.arm_activation_key(NamedKey::Enter);
        assert!(!scene.consume_activation_key(NamedKey::Enter, true, false));
        assert!(!scene.consume_activation_key(NamedKey::Enter, true, true));
    }

    #[test]
    fn persisted_internal_marker_is_ignored_without_rejecting_old_user_leaves() {
        let internal = serde_json::json!({ "leaf": { "internal": "settings" } });
        let old_user = serde_json::json!({ "leaf": { "cwd": "/repo", "was_claude": false } });
        assert!(is_saved_settings_window(&internal));
        assert!(!is_saved_settings_window(&old_user));
    }
}
