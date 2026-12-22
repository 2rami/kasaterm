//! State shared by the settings painter and the first-run panel.

use super::*;

pub(crate) struct SettingsScene {
    category: SettingsCat,
    pub(crate) appearance_jump: Option<SettingsCat>,
    pub(crate) appearance_shell: crate::native_settings::appearance_shell::PreviewShell,
    pub(crate) weather_phase: crate::weather::indicator::Phase,
    cache: crate::native_settings::SettingsCache,
    scroll: f32,
    scroll_max: f32,
    navigation_scroll: f32,
    pub(crate) query: String,
    /// 다음에 누른 키를 받을 동작(「단축키」, wgpu 화면만).
    pub(crate) recording_shortcut: Option<&'static str>,
    hits: Vec<crate::native_settings::Hit>,
    keyboard_focus: Option<crate::native_settings::Target>,
    keyboard_anchor: Option<crate::native_settings::Rect>,
    pending_field_focus: Option<SettingsInput>,
    activation_keys: std::collections::HashSet<winit::keyboard::NamedKey>,
    view_height: f32,
    caret_rect: Option<crate::native_settings::Rect>,
    first_run: bool,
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
            cache: crate::native_settings::SettingsCache::default(),
            scroll: 0.0,
            scroll_max: 0.0,
            navigation_scroll: 0.0,
            recording_shortcut: None,
            query: String::new(),
            hits: Vec::new(),
            keyboard_focus: None,
            keyboard_anchor: None,
            pending_field_focus: None,
            activation_keys: std::collections::HashSet::new(),
            view_height: 0.0,
            caret_rect: None,
            first_run: false,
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
    pub(crate) fn open_category(&mut self, category: SettingsCat) {
        self.query.clear();
        self.set_category(category);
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
        self.invalidate_hits();
        self.close_dropdown();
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

#[derive(Default)]
pub(crate) struct OnboardingPanel {
    scene: SettingsScene,
    input: Option<SettingsInput>,
    caret: usize,
}

impl App {
    pub(crate) fn onboarding_modal(&self) -> bool {
        self.onboarding_panel.is_some() || self.settings_scene.first_run()
    }

    pub(crate) fn with_onboarding_panel<T>(&mut self, action: impl FnOnce(&mut Self) -> T) -> Option<T> {
        let mut panel = self.onboarding_panel.take()?;
        std::mem::swap(&mut self.settings_scene, &mut panel.scene);
        std::mem::swap(&mut self.settings_input, &mut panel.input);
        std::mem::swap(&mut self.settings_caret, &mut panel.caret);
        let result = action(self);
        std::mem::swap(&mut self.settings_caret, &mut panel.caret);
        std::mem::swap(&mut self.settings_input, &mut panel.input);
        std::mem::swap(&mut self.settings_scene, &mut panel.scene);
        if panel.scene.first_run() {
            self.onboarding_panel = Some(panel);
        } else {
            self.reflow_for_onboarding_panel();
        }
        Some(result)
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
        Some((w - panel_w, crate::title_h(), panel_w, (h - crate::title_h() - self.status_h()).max(1.0)))
    }

    /// 패널이 키를 받는가 — 패널의 입력칸·선택 상자를 쓰는 동안만. 그 밖의 키는 실제 칸으로 간다.
    pub(crate) fn onboarding_takes_keys(&self) -> bool {
        self.onboarding_panel.as_ref().is_some_and(|panel| panel.input.is_some() || panel.scene.dropdown().is_some())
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

    pub(crate) fn settings_scene_live(&self) -> bool {
        self.settings_window.is_some() || self.settings_scene.first_run()
    }

    pub(crate) fn open_onboarding_modal(&mut self) -> bool {
        if !crate::onboarding::launch_pending() || self.windows.is_empty() {
            return false;
        }
        let mut panel = OnboardingPanel::default();
        panel.scene.first_run = true;
        self.onboarding_panel = Some(panel);
        self.with_onboarding_panel(|app| {
            app.settings_scene.refresh_cache();
            app.begin_native_onboarding();
        });
        self.reflow_for_onboarding_panel();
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
        scene.open_category(SettingsCat::Appearance);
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
        keyboard_test_paint(&mut scene, vec![keyboard_test_hit(Target::ClearSearch, 0.0)]);
        scene.advance_keyboard_focus(false);
        assert!(scene.scroll_page(true));
        assert!(scene.keyboard_hit().is_none());
        keyboard_test_paint(&mut scene, vec![keyboard_test_hit(Target::ClearSearch, 0.0)]);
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
}
