use super::*;
use serde_json::{json, Value};

pub(super) fn matches_name(row: &crate::render::pane_identity::DeviceNameRow, machine: &MachineRow) -> bool {
    if let Some(id) = machine.machine_id.as_deref() {
        id.trim_start_matches('~') == row.id.trim_start_matches('~')
    } else {
        let normalized = |s: &str| {
            s.split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        normalized(&row.label) == normalized(&machine.label)
    }
}

pub(super) fn fixture(s: &mut Snapshot) {
    use crate::render::pane_identity::DeviceNameRow;
    s.device_names = Arc::new(vec![
        DeviceNameRow {
            id: "fixture-local".into(),
            // 색·아이콘 줄은 진짜 명부에서 오므로 같은 이름이어야 이 기기로 묶인다. 화면에는 아래 이름만 보인다.
            label: crate::info::local_machine_name().into(),
            name: Some("현재 기기".into()),
            local: true,
        },
        DeviceNameRow {
            id: "fixture-mini".into(),
            label: "작업용 미니".into(),
            name: Some("작업 서버".into()),
            local: false,
        },
        DeviceNameRow {
            id: "fixture-windows".into(),
            label: "Windows PC".into(),
            name: None,
            local: false,
        },
    ]);
    shell_runs::fixture("작업용 미니");
    for row in Arc::make_mut(&mut s.machines) {
        if row.machine_id.as_deref() == Some("fixture-mini") {
            row.online = true;
            row.build_match = true;
            row.status = "연결됨".into();
        }
    }
}

pub(super) const ADDRESS_NOTE: &str = "SSH 별칭이나 사용자@주소를 적어요. 카사텀이 없는 Mac·Linux는 ssh://사용자@주소로 적으면 접속하는 칸이 열려요.";

/// 목록 한 줄. 이름은 계정 설정, 연결은 명부, 색과 아이콘은 이 기기 설정에 따로 있어 한 기기로 묶는다.
pub(super) struct Device<'a> {
    /// 펼친 줄을 가리키는 열쇠 — 기기 id, 모르면 연결 이름.
    pub(super) key: String,
    pub(super) label: &'a str,
    pub(super) shown: &'a str,
    pub(super) name: Option<&'a crate::render::pane_identity::DeviceNameRow>,
    pub(super) machine: Option<(usize, &'a MachineRow)>,
    /// 계정 명단의 그 기기 — 끊을 때 쓴다.
    pub(super) member: Option<&'a kasa_device::roster::Device>,
    /// 이 기기가 본진이다.
    pub(super) home: bool,
    pub(super) look: crate::device_icons::Look,
}

/// 주소 폼의 칸. 이미 이름이 있는 기기는 주소만 고친다 — 명령에서 쓰는 이름까지 한 자리에 두니 이름 칸이 둘로 보였다.
pub(super) fn editor_fields(editor: &Editor, named: bool) -> Vec<(&'static str, &String, SettingsInput)> {
    let address = ("주소", &editor.address, SettingsInput::MachineAddress);
    if named { vec![address] } else { vec![("이름", &editor.label, SettingsInput::MachineLabel), address] }
}

impl Device<'_> {
    /// 계정에만 있고 이 기기가 화면을 열 수 없는 것(폰) — 고칠 이름·색이 없다.
    pub(super) fn only_member(&self) -> bool {
        self.name.is_none() && self.machine.is_none() && self.member.is_some()
    }

    pub(super) fn status(&self) -> String {
        if let Some(member) = self.member.filter(|_| self.only_member()) {
            return crate::join::seen(member);
        }
        let status = if self.name.is_none_or(|row| row.local) && self.machine.is_none() {
            "사용 중 · 이 기기"
        } else {
            self.machine.map_or("연결 상태 확인 필요", |(_, row)| row.status.as_str())
        };
        if self.home { format!("{} · {}", crate::native_strings::text(status), crate::native_strings::text(crate::home_base::TITLE)) } else { status.to_owned() }
    }

    pub(super) fn address(&self) -> String {
        let Some((_, machine)) = self.machine else { return String::new() };
        let address = display_address(&machine.ssh);
        if machine.key.is_empty() { address } else { format!("{address} · {} {}", crate::native_strings::text("키"), machine.key) }
    }

    /// 붙어 있지만 이 기기와 다른 빌드다.
    pub(super) fn outdated(&self) -> bool {
        self.machine.is_some_and(|(_, row)| row.online && !row.build_match && !row.guest && !row.sync_target.is_empty())
    }
}

/// 폰은 로그인할 때마다 새 줄로 남는다. 이보다 오래 안 온 것은 목록에 세우지 않는다.
const PHONE_SHOWN_SECS: u64 = 30 * 24 * 3600;

/// 화면을 열 기기 줄에 안 묶이는 명단의 폰 — 같은 폰이면 마지막 로그인만.
fn phones<'a>(roster: &'a kasa_device::roster::State, now: u64) -> Vec<&'a kasa_device::roster::Device> {
    let mut phones: Vec<_> = roster.devices.iter()
        .filter(|d| !d.current && d.waiting.is_none() && d.kind == "phone" && now.saturating_sub(d.last_seen) < PHONE_SHOWN_SECS)
        .collect();
    phones.sort_by_key(|d| std::cmp::Reverse(d.last_seen));
    let mut seen = std::collections::HashSet::new();
    phones.retain(|d| seen.insert(d.machine_id.as_deref().unwrap_or(&d.device_id)));
    phones
}

/// 이 기기가 맨 앞, 그다음 명부의 차례, 끝에 이름만 아는 기기와 폰.
pub(super) fn list(s: &Snapshot) -> Vec<Device<'_>> {
    let mut rows = vec![(s.device_names.iter().find(|row| row.local), None)];
    for (index, machine) in s.machines.iter().enumerate() {
        let name = s.device_names.iter().find(|row| matches_name(row, machine));
        if !name.is_some_and(|row| row.local) {
            rows.push((name, Some((index, machine))));
        }
    }
    for name in s.device_names.iter().filter(|row| !row.local) {
        if !s.machines.iter().any(|machine| matches_name(name, machine)) {
            rows.push((Some(name), None));
        }
    }
    let bare = |id: &str| id.trim_start_matches('~').to_owned();
    let mut devices: Vec<Device<'_>> = rows.into_iter().map(|(name, machine)| {
        let id = name.map(|row| bare(&row.id)).or_else(|| machine.and_then(|(_, row)| row.machine_id.as_deref().map(bare)));
        let label = name.map(|row| row.label.as_str())
            .or_else(|| machine.map(|(_, row)| row.label.as_str()))
            .or_else(|| crate::info::cached_local_machine_name())
            .unwrap_or("이 기기");
        let shown = name.and_then(|row| row.name.as_deref()).filter(|name| !name.is_empty())
            .unwrap_or(if label.is_empty() { "이름 없는 연결" } else { label });
        let member = s.roster.devices.iter().find(|d| !d.current && d.waiting.is_none() && d.kind == "desktop" && d.machine_id.is_some() && d.machine_id == id);
        let own = s.roster.devices.iter().find(|d| d.current).filter(|_| machine.is_none() && name.is_none_or(|row| row.local));
        Device {
            key: name.map_or_else(|| label.to_owned(), |row| row.id.clone()),
            label,
            shown,
            name,
            machine,
            member,
            home: member.or(own).is_some_and(|d| s.roster.is_home(d)),
            look: crate::device_icons::look(label),
        }
    }).collect();
    let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH).map_or(0, |d| d.as_secs());
    devices.extend(phones(&s.roster, now).into_iter().map(|phone| Device {
        key: phone.device_id.clone(),
        label: phone.name(),
        shown: phone.name(),
        name: None,
        machine: None,
        member: Some(phone),
        home: false,
        look: crate::device_icons::look(phone.name()),
    }));
    devices
}

/// 끊기 줄 — 누르면 한 번 묻는다. (이름, 설명, 단추들). 마지막 단추가 끊는 것이다.
pub(super) fn cut_row(s: &Snapshot, member: &kasa_device::roster::Device) -> (&'static str, &'static str, Vec<(&'static str, SettingsAction)>) {
    use crate::join::Press;
    let id = member.device_id.clone();
    if s.join_cut.as_ref() == Some(&id) {
        ("이 기기를 끊을까요?", if s.roster.is_home(member) { "이 기기는 못 들어오고 본진도 없어져요" } else { "이 기기만 못 들어와요. 다른 기기는 그대로예요" },
            vec![("취소", SettingsAction::Join(Press::AskCut(id.clone()))), ("끊기", SettingsAction::Join(Press::Cut(id)))])
    } else {
        ("계정 연결", "같은 계정으로 이어졌어요", vec![("이 기기 끊기", SettingsAction::Join(Press::AskCut(id)))])
    }
}

/// 허락하면서 본진으로도 삼을지 물을 수 있나 — 문 앞에 컴퓨터 한 대가 섰을 때만. 여럿이면 어느 것인지 헷갈린다.
pub(super) fn may_be_home(s: &Snapshot) -> bool {
    let asking = s.roster.asking();
    s.roster.homes && asking.len() == 1 && asking[0].waiting.is_some() && asking[0].home_id().is_some()
}

/// 문 앞에 선 기기와 아직 안 이어진 컴퓨터 한 줄 — (제목, 설명, 이름, 단추들). 마지막이 주 단추다.
pub(super) fn asking(s: &Snapshot) -> Vec<(String, String, &str, Vec<(&'static str, SettingsAction)>)> {
    use crate::join::Press;
    s.roster.asking().into_iter().map(|device| {
        let id = device.device_id.clone();
        let mut buttons = Vec::new();
        if device.waiting.is_some() { buttons.push(("거절", SettingsAction::Join(Press::Refuse(id.clone())))); }
        buttons.push(("허락", SettingsAction::Join(Press::Allow(id))));
        (crate::join::title(device), crate::join::detail(device), device.name(), buttons)
    }).collect()
}

impl Device<'_> {
    /// 고를 수 있는 색과 지금 보이는 색 — 자동으로 배정된 색도 고른 것으로 보인다.
    pub(super) fn colors(&self) -> Vec<(&'static str, [u8; 3], bool, SettingsAction)> {
        crate::render::pane_identity::DEVICE_COLOR_CHOICES.iter().filter_map(|(label, hex)| {
            let rgb = theme::parse_hex(hex)?;
            Some((*label, rgb, rgb[..] == self.look.tint[..3], SettingsAction::DeviceColor(self.label.to_owned(), Some((*hex).to_owned()))))
        }).collect()
    }

    /// 고를 수 있는 아이콘과 지금 보이는 것. 가져온 SVG 는 쓰는 동안만 끝에 선다.
    pub(super) fn icons(&self) -> Vec<(String, &'static str, bool, SettingsAction)> {
        let mut icons: Vec<_> = crate::device_icons::PRESETS.iter().filter(|(key, _)| *key != "auto")
            .map(|(key, label)| (key.to_string(), *label, self.look.icon == *key, SettingsAction::DeviceIcon(self.label.to_owned(), key.to_string())))
            .collect();
        if self.look.choice == "custom" {
            icons.push((self.look.icon.clone(), "가져온 그림", true, SettingsAction::ImportDeviceIcon(self.label.to_owned())));
        }
        icons
    }
}

/// 색과 날씨는 기기가 둘 이상일 때만 화면에 나온다. 기기마다 다른 날씨는 「작업 표시」에서 날씨를 골라 둔 때만 내린다.
pub(super) fn falling(s: &Snapshot) -> bool {
    use crate::weather::{indicator::Phase, model::RainStyle};
    s.weather.enabled && s.weather.style == RainStyle::Showers && s.weather.indicator(Phase::Working).weather.is_some()
}

pub(super) fn paint(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
) {
    if let Some((note, asked)) = crate::join::waiting(&s.roster) {
        section_title(g, x, *y, "허락을 기다려요", "");
        *y += 54.0;
        flat_row(g, x, *y, w, note, &asked, w);
        *y += ROW_H + 12.0;
    }
    let asking = asking(s);
    if !asking.is_empty() {
        section_title(g, x, *y, "새 기기", "");
        *y += 54.0;
        for (title, detail, _, buttons) in asking {
            let last = buttons.len() - 1;
            let mut right = x + w;
            for (at, (label, action)) in buttons.into_iter().enumerate().rev() {
                right = trailing_as(g, s, hits, right, *y, label, action, at == last);
            }
            flat_row(g, x, *y, w, &title, &detail, right - x);
            *y += ROW_H;
        }
        if may_be_home(s) {
            toggle_row(g, s, hits, x, y, w, JOIN_HOME, s.join_home, SettingsAction::Home(crate::home_base::Press::WithJoin));
        }
        *y += 12.0;
    }
    paint_home(g, s, hits, x, y, w);
    section_title(g, x, *y, "내 기기", "");
    *y += 54.0;
    let devices = list(s);
    let several = devices.len() > 1;
    for device in devices {
        paint_device(g, s, hits, caret, x, y, w, &device, several);
    }
    paint_tint(g, s, hits, x, y, w);
    *y += 12.0;
    super::phone_setup::paint(g, s, hits, x, y, w);
    if let Some(editor) = s.machine_edit.as_ref().filter(|editor| editor.original.is_none() && !editor.deleting) {
        paint_editor(g, s, hits, caret, x, y, w, editor, false);
    }
    *y += 12.0;
    paint_disk_guard(g, s, hits, x, y, w);
}

const DEVICE_H: f32 = 52.0;
pub(super) const JOIN_HOME: &str = "이 기기를 본진으로";

/// 본진 한 줄. 고르는 판은 맥에서 시트로 뜨고 여기서는 줄 아래에 펼쳐진다.
fn paint_home(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    use crate::home_base::{self, Press};
    let Some((name, note, label, bad, _)) = home_base::row(&s.roster) else { return };
    section_title(g, x, *y, home_base::TITLE, "");
    *y += 54.0;
    let right = if s.home.is_none() { trailing(g, s, hits, x + w, *y, label, SettingsAction::Home(Press::Open)) } else { x + w };
    flat_row(g, x, *y, w, &name, &note, right - x);
    if bad { g.queue_icon("triangle-alert", right - 22.0, *y + (ROW_H - 14.0) / 2.0, 14.0, theme::danger()); }
    *y += ROW_H;
    if let Some(view) = &s.home {
        for choice in &view.choices {
            let mut right = x + w;
            if choice.picked {
                g.queue_icon("check", right - 18.0, *y + (ROW_H - 16.0) / 2.0, 16.0, theme::accent());
                right -= 26.0;
            } else if choice.usable {
                right = trailing(g, s, hits, right, *y, "고르기", SettingsAction::Home(Press::Pick(choice.id)));
            }
            let name = if choice.best { format!("{} · {}", crate::native_strings::text(&choice.name), crate::native_strings::text("추천")) } else { choice.name.clone() };
            flat_row(g, x + 16.0, *y, w - 16.0, &name, &choice.note, right - x - 16.0);
            *y += ROW_H;
        }
        plain_hint(g, x + 16.0, y, w - 16.0, home_base::PRIVACY);
        let buttons = view.buttons();
        let last = buttons.len() - 1;
        let mut right = x + w;
        for (at, (label, press, enabled)) in buttons.into_iter().enumerate().rev() {
            if enabled { right = trailing_as(g, s, hits, right, *y, label, SettingsAction::Home(press), at == last); }
        }
        *y += ROW_H;
    }
    *y += 12.0;
}

/// 기기 색을 입히는 정도. 눈금은 이름·지금 값·끄는 동작이 한 벌이라 맥 폼과 여기가 같은 목록을 쓴다.
pub(super) fn tint_levels(tint: crate::device_tint::DeviceTint) -> Vec<(&'static str, RangeSetting, u8)> {
    use crate::device_tint::Reach;
    let mut levels = Vec::new();
    if tint.reach == Reach::Off { return levels; }
    levels.push(("진하기", RangeSetting::TintDepth, tint.depth));
    if tint.reach == Reach::Window { levels.push(("창 진하기", RangeSetting::TintPane, tint.pane)); }
    levels.push(("밝기", RangeSetting::TintLight, tint.light));
    levels
}

fn paint_tint(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    use crate::{device_tint::{DeviceTint, Reach}, pane_options::Change};
    let tint = s.pane_options.device_tint;
    *y += 12.0;
    section_title(g, x, *y, "기기 색 입히기", "");
    *y += 54.0;
    choice_row(g, s, hits, x, y, w, "입힐 곳",
        &Reach::CHOICES.map(|(reach, _, label)| (label, reach == tint.reach, SettingsAction::PaneOption(Change::TintReach(reach)))));
    for (label, setting, value) in tint_levels(tint) {
        range_row(g, s, hits, x, y, w, label, setting, u32::from(value));
    }
    if tint != DeviceTint::default() {
        flat_row(g, x, *y, w, "", "", w * 0.3);
        trailing(g, s, hits, x + w, *y, "기본값으로", SettingsAction::PaneOption(Change::TintReset));
        *y += ROW_H;
    }
}

#[allow(clippy::too_many_arguments)]
fn paint_device(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
    device: &Device,
    several: bool,
) {
    use super::device_art::{paint as art, Kind, PLATE};
    let open = s.device_open.as_deref() == Some(device.key.as_str());
    art(g, Kind::Plate, &device.look.icon, device.look.tint, x, *y + (DEVICE_H - PLATE) / 2.0, PLATE, PLATE);
    let label = if open { "완료" } else { "편집" };
    let button_w = crate::native_controls::button_width(g, &crate::native_strings::text(label), CTL_H, false);
    let right = x + w - button_w;
    button(g, s, hits, (right, *y + (DEVICE_H - CTL_H) / 2.0, button_w, CTL_H), label, Target::Setting(SettingsAction::OpenDevice(device.key.clone())), false);
    let tx = x + PLATE + 12.0;
    let room = (right - tx - 8.0).max(0.0);
    let shown = fit(g, device.shown, room, 13.0, false);
    draw_text(g, tx, *y + 9.0, &shown, 13.0, theme::text(), false);
    let status = fit(g, &crate::native_strings::text(&device.status()), room, 11.0, false);
    draw_text(g, tx, *y + 28.0, &status, 11.0, theme::text_dim(), false);
    card_row((x, *y, w, DEVICE_H));
    *y += DEVICE_H;
    if open {
        paint_detail(g, s, hits, caret, tx, y, x + w - tx, device, several);
    }
}

/// 「편집」을 누른 기기의 줄 바로 아래 — 예시, 이름, 색, 아이콘, 날씨, 연결 주소.
#[allow(clippy::too_many_arguments)]
fn paint_detail(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
    device: &Device,
    several: bool,
) {
    use super::device_art::{paint as art, Kind, SAMPLE};
    if device.only_member() {
        paint_cut(g, s, hits, x, y, w, device);
        return;
    }
    let share = (w / SAMPLE.0).min(1.0);
    art(g, Kind::Sample, &device.look.icon, device.look.tint, x, *y + 2.0, SAMPLE.0 * share, SAMPLE.1 * share);
    *y += SAMPLE.1 * share + 10.0;
    if let Some(name) = device.name {
        let value = s.device_name_edit.as_ref().filter(|(id, _)| *id == name.id).map_or(device.shown, |(_, value)| value.as_str());
        text_field(g, s, hits, caret, x, *y, w, "이름", value, SettingsInput::DeviceName, s.settings_caret, false);
        *y += ROW_H;
    }
    flat_row(g, x, *y, w, "색", "", w * 0.3);
    let mut right = x + w;
    if device.look.painted {
        right = trailing(g, s, hits, right, *y, "자동", SettingsAction::DeviceColor(device.label.to_owned(), None));
    }
    right = trailing(g, s, hits, right, *y, "직접 고르기", SettingsAction::FocusColor(SettingsInput::DeviceHex));
    for (label, [r, gr, b], on, action) in device.colors().into_iter().rev() {
        const DOT: f32 = 18.0;
        right -= DOT;
        let (cx, cy) = (right, *y + (ROW_H - DOT) / 2.0);
        round_rect(g, cx, cy, DOT, DOT, DOT / 2.0, [r, gr, b, 255]);
        if on {
            g.round_rect_stroke(cx - 3.0, cy - 3.0, DOT + 6.0, DOT + 6.0, DOT / 2.0 + 3.0, 1.5, theme::text());
        }
        let hit = (cx - 3.0, cy - 3.0, DOT + 6.0, DOT + 6.0);
        g.icon_tip(hit, crate::icon_tooltip::Tip::name(label));
        register_clipped(g, hits, Target::Setting(action), hit, HitCursor::Pointer);
        right -= 8.0;
    }
    *y += ROW_H;
    if s.input == Some(SettingsInput::DeviceHex) {
        *y += paint_color_picker(g, s, hits, caret, x, *y, w, SettingsInput::DeviceHex, "기기 색", &s.palette_edit,
            s.eyedropper.then_some(SettingsAction::ColorEyedropper(SettingsInput::DeviceHex)));
    }

    flat_row(g, x, *y, w, "아이콘", "", w * 0.3);
    let mut right = x + w;
    if device.look.choice != "auto" {
        right = trailing(g, s, hits, right, *y, "자동", SettingsAction::DeviceIcon(device.label.to_owned(), "auto".into()));
    }
    right = trailing(g, s, hits, right, *y, "SVG 가져오기…", SettingsAction::ImportDeviceIcon(device.label.to_owned()));
    for (icon, label, on, action) in device.icons().into_iter().rev() {
        const CHIP: (f32, f32) = (34.0, 28.0);
        right -= CHIP.0;
        let rect = (right, *y + (ROW_H - CHIP.1) / 2.0, CHIP.0, CHIP.1);
        choice_card(g, s, hits, rect, on, Target::Setting(action));
        g.queue_icon(&icon, rect.0 + (CHIP.0 - 16.0) / 2.0, rect.1 + (CHIP.1 - 16.0) / 2.0, 16.0, theme::text());
        g.icon_tip(rect, crate::icon_tooltip::Tip::name(label));
        right -= 4.0;
    }
    *y += ROW_H;

    if several && falling(s) {
        choice_row_with_id(g, s, hits, x, y, w, "일할 때 날씨", DropdownId::DeviceWeather(device.label.to_owned()), "다른 날씨", &super::device_weathers(s, device));
    }
    if let Some(runs) = shell_runs::of(device.label) {
        let right = if runs.len() > 1 { trailing(g, s, hits, x + w, *y, shell_runs::button(s.shell_runs_open), SettingsAction::ShowShellRuns) } else { x + w };
        flat_row(g, x, *y, w, shell_runs::TITLE, &if s.shell_runs_open { String::new() } else { shell_runs::latest(&runs) }, right - x);
        *y += ROW_H;
        for run in runs.iter().filter(|_| s.shell_runs_open) {
            let line = fit(g, &run.line, w, 13.0, false);
            draw_text(g, x, *y + 5.0, &line, 13.0, theme::text(), false);
            let about = fit(g, &run.about, w, 11.0, false);
            draw_text(g, x, *y + 23.0, &about, 11.0, if run.failed { theme::danger() } else { theme::text_dim() }, false);
            *y += ROW_H;
        }
    }
    paint_cut(g, s, hits, x, y, w, device);
    let Some((index, machine)) = device.machine.filter(|(_, row)| !row.guest) else { return };
    if let Some(editor) = s.machine_edit.as_ref()
        .filter(|editor| !editor.deleting && editor.original.as_ref().is_some_and(|(at, _)| *at == index))
    {
        paint_editor(g, s, hits, caret, x, y, w, editor, device.name.is_some());
        return;
    }
    let mut right = x + w - CTL_H;
    mini_icon_button(g, s, hits, (right, *y + (ROW_H - CTL_H) / 2.0, CTL_H, CTL_H), "trash-2", "기기 연결 제거",
        Target::Setting(SettingsAction::RemoveMachine(index)));
    right = trailing(g, s, hits, right - 8.0, *y, "주소 바꾸기", SettingsAction::FocusMachineField(index, true));
    if device.outdated() {
        right = trailing(g, s, hits, right, *y, "이 빌드 보내기", SettingsAction::SyncMachine(machine.label.clone(), machine.sync_target.clone()));
    }
    flat_row(g, x, *y, w, "주소", &device.address(), right - x);
    *y += ROW_H;
}

fn paint_cut(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32, device: &Device) {
    let Some(member) = device.member else { return };
    let (label, note, buttons) = cut_row(s, member);
    let mut right = x + w;
    for (label, action) in buttons.into_iter().rev() {
        right = trailing(g, s, hits, right, *y, label, action);
    }
    flat_row(g, x, *y, w, label, note, right - x);
    *y += ROW_H;
}

/// 행 오른쪽에 붙는 단추 하나. 다음 부품이 설 오른쪽 끝을 돌려준다.
fn trailing(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, right: f32, y: f32, label: &str, action: SettingsAction) -> f32 {
    trailing_as(g, s, hits, right, y, label, action, false)
}

#[allow(clippy::too_many_arguments)]
fn trailing_as(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, right: f32, y: f32, label: &str, action: SettingsAction, primary: bool) -> f32 {
    let width = crate::native_controls::button_width(g, &crate::native_strings::text(label), CTL_H, false);
    button(g, s, hits, (right - width, y + (ROW_H - CTL_H) / 2.0, width, CTL_H), label, Target::Setting(action), primary);
    right - width - 8.0
}

pub(super) fn display_address(value: &str) -> String {
    if let Some(word) = value.split_whitespace().next() {
        if let Ok(mut url) = url::Url::parse(word) {
            if matches!(url.scheme(), "http" | "https") {
                let _ = url.set_username("");
                let _ = url.set_password(None);
                url.set_query(None);
                url.set_fragment(None);
                return url.to_string();
            }
        }
    }
    value.to_string()
}

fn paint_editor(
    g: &mut gpu::GpuRenderer,
    s: &Snapshot,
    hits: &mut Vec<Hit>,
    caret: &mut Option<Rect>,
    x: f32,
    y: &mut f32,
    w: f32,
    editor: &Editor,
    named: bool,
) {
    let title = if editor.original.is_some() { "주소 바꾸기" } else { "주소로 연결" };
    let error_ink = theme::enforce_contrast_at(theme::danger(), theme::bg(), 4.5);
    draw_text(
        g,
        x,
        *y,
        title,
        12.0,
        theme::text(),
        true,
    );
    *y += 24.0;
    {
        for (label, value, field) in editor_fields(editor, named) {
            if w < 420.0 {
                draw_text(g, x, *y, label, 12.0, theme::text_dim(), false);
                *y += 20.0;
                text_field(
                    g,
                    s,
                    hits,
                    caret,
                    x,
                    *y,
                    w,
                    "",
                    value,
                    field,
                    s.settings_caret,
                    false,
                );
                *y += CTL_H + 8.0;
            } else {
                text_field(
                    g,
                    s,
                    hits,
                    caret,
                    x,
                    *y,
                    w,
                    label,
                    value,
                    field,
                    s.settings_caret,
                    false,
                );
                *y += ROW_H;
            }
        }
        plain_hint(
            g,
            x,
            y,
            w,
            if named { "" } else { ADDRESS_NOTE },
        );
    }
    if let Some(error) = editor.error.as_deref() {
        for line in wrap_words(g, error, w, 10.5) {
            draw_text(g, x, *y, &line, 10.5, error_ink, false);
            *y += 18.0;
        }
    }
    *y += 8.0;
    button(
        g,
        s,
        hits,
        (x + w - 164.0, *y, 64.0, CTL_H),
        "취소",
        Target::Setting(SettingsAction::CancelMachine),
        false,
    );
    let action_label = crate::native_strings::text("저장");
    let rect = crate::native_controls::content_button(g, (x + w - 92.0, *y, 92.0, CTL_H), s.cursor, &action_label,
        crate::native_controls::Style { primary: true, ..Default::default() });
    register_clipped(
        g,
        hits,
        Target::Setting(SettingsAction::SaveMachine),
        rect,
        HitCursor::Pointer,
    );
    *y += ROW_H + 12.0;
}

#[derive(Clone, Default)]
pub(crate) struct Editor {
    pub(crate) original: Option<(usize, Value)>,
    pub(crate) label: String,
    pub(crate) address: String,
    pub(crate) deleting: bool,
    pub(crate) error: Option<String>,
    /// 제거 확인 카드의 단추 자리 — 설정 창의 render 가 매 프레임 채운다(맥은 시트라 비어 있다).
    pub(crate) rects: Vec<(RemoveBtn, Rect)>,
}

#[derive(Clone, Copy, PartialEq, Eq, Debug)]
pub(crate) enum RemoveBtn {
    Cancel,
    Remove,
}

impl RemoveBtn {
    pub(crate) const fn face(self) -> crate::confirm_card::Face {
        match self {
            Self::Cancel => crate::confirm_card::Face::CANCEL,
            Self::Remove => crate::confirm_card::Face::DISCARD,
        }
    }
}

impl Editor {
    /// 제거 확인의 제목과 설명. 못 지웠으면 설명 자리에 까닭이 선다.
    pub(crate) fn removal_text(&self) -> (String, String) {
        let name = crate::render::pane_identity::device_name(&self.label);
        let title = crate::native_strings::text("「{}」 연결을 제거할까요?").replace("{}", &name);
        let note = self.error.as_deref().unwrap_or("목록에서 연결만 지워요. 그 기기의 앱과 세션은 그대로예요");
        (title, crate::native_strings::text(note).into_owned())
    }

    pub(crate) fn existing(index: usize, entry: &Value) -> Self {
        let text = |key| entry.get(key).and_then(Value::as_str).unwrap_or_default();
        let address = ["base", "ssh", "host"]
            .into_iter()
            .map(text)
            .find(|s| !s.is_empty())
            .unwrap_or_default();
        Self {
            original: Some((index, entry.clone())),
            label: text("label").into(),
            address: address.into(),
            ..Default::default()
        }
    }

    pub(crate) fn value(&self, address: bool) -> &str {
        if address {
            &self.address
        } else {
            &self.label
        }
    }

    pub(crate) fn value_mut(&mut self, address: bool) -> &mut String {
        self.error = None;
        if address {
            &mut self.address
        } else {
            &mut self.label
        }
    }

    /// `ssh://` 주소를 새로 넣었으면 저장 대신 그 기기에 서버를 놓는 접속 칸에 칠 한 줄을 준다 — 비밀번호·호스트 확인을
    /// 사람이 그 칸에서 치게 하려고(앱은 비밀번호를 받지 않는다). 이미 붙인 기기의 이름만 고칠 때는 None(그냥 저장).
    pub(crate) fn connect_command(&self, entries: &[Value]) -> Result<Option<String>, String> {
        let address = self.address.trim();
        if self.deleting || !address.to_ascii_lowercase().starts_with("ssh://") {
            return Ok(None);
        }
        let uri = kasa_socket::ssh_host::SshAddress::parse(address)?.uri();
        if self.original.as_ref().is_some_and(|(_, v)| v["ssh"].as_str() == Some(uri.as_str())) {
            return Ok(None);
        }
        self.updated(entries)?;
        let quote = kasa_socket::ssh_host::quote;
        Ok(Some(format!("kasaterm-cli machines connect {} --name {} --here", quote(&uri), quote(self.label.trim()))))
    }

    pub(crate) fn updated(&self, entries: &[Value]) -> Result<Vec<Value>, String> {
        if let Some((index, original)) = &self.original {
            if entries.get(*index) != Some(original) {
                return Err(
                    "기기 목록이 바뀌었어요. 취소한 뒤 그 기기를 다시 골라 주세요".into(),
                );
            }
        }
        let mut result = entries.to_vec();
        if self.deleting {
            let (index, _) = self.original.as_ref().ok_or("지울 기기가 없어요")?;
            result.remove(*index);
            return Ok(result);
        }
        let label = self.label.trim();
        if label.is_empty() {
            return Err("이름을 입력해 주세요".into());
        }
        if label.chars().count() > 64 || label.chars().any(char::is_control) {
            return Err("이름은 줄바꿈 없이 64자까지 입력해 주세요".into());
        }
        use unicode_normalization::UnicodeNormalization;
        let normalized = |s: &str| {
            s.nfc()
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" ")
                .to_lowercase()
        };
        if entries.iter().enumerate().any(|(index, entry)| {
            self.original.as_ref().is_none_or(|(old, _)| index != *old)
                && entry["label"]
                    .as_str()
                    .is_some_and(|s| normalized(s) == normalized(label))
        }) {
            return Err("같은 이름이 있어요. 다른 이름을 입력해 주세요".into());
        }

        let address = self.address.trim();
        if address.is_empty() {
            return Err("주소를 입력해 주세요".into());
        }
        if address.starts_with('-') || address.chars().any(|c| c.is_control() || c.is_whitespace())
        {
            return Err("주소에는 공백·줄바꿈·명령 옵션을 넣을 수 없어요".into());
        }
        let http = address.to_ascii_lowercase().starts_with("http://")
            || address.to_ascii_lowercase().starts_with("https://");
        let target = if http {
            let parsed =
                url::Url::parse(address).map_err(|_| "올바른 http(s) 주소를 입력해 주세요")?;
            if parsed.host_str().is_none()
                || !parsed.username().is_empty()
                || parsed.password().is_some()
                || parsed.query().is_some()
                || parsed.fragment().is_some()
            {
                return Err(
                    "주소에는 호스트·포트·경로만 넣어 주세요. 로그인 정보는 빼 주세요"
                        .into(),
                );
            }
            parsed.to_string()
        } else if address.to_ascii_lowercase().starts_with("ssh://") {
            kasa_socket::ssh_host::SshAddress::parse(address)?.uri()
        } else if address.contains("://")
            || address.contains([';', '|', '&', '$', '`', '\'', '"', '<', '>'])
        {
            return Err("SSH 별칭·user@host·ssh:// 주소 또는 http(s) 주소를 입력해 주세요".into());
        } else {
            address.to_string()
        };
        let mut entry = self
            .original
            .as_ref()
            .map(|(_, value)| value.clone())
            .unwrap_or_else(|| json!({}));
        let object = entry.as_object_mut().ok_or("기기 항목을 읽지 못했어요")?;
        object.insert("label".into(), json!(label));
        object.insert(if http { "base" } else { "ssh" }.into(), json!(target));
        // An explicit HTTP route can retain SSH metadata for browser forwarding.
        let was_http = self
            .original
            .as_ref()
            .and_then(|(_, value)| value["base"].as_str())
            .is_some_and(|s| !s.is_empty());
        if !http {
            object.remove("base");
        } else if !was_http {
            object.remove("ssh");
        }
        object.remove("account_sync_unresolved");
        if let Some((index, _)) = &self.original {
            result[*index] = entry;
        } else {
            result.push(entry);
        }
        Ok(result)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_new_device_is_only_a_draft_until_both_fields_are_valid() {
        let entries = vec![json!({"label":"작업 서버", "ssh":"old"})];
        let mut editor = Editor::default();
        assert!(editor.updated(&entries).is_err());
        let mut korean = editor.clone();
        korean.label = "서버".into();
        korean.address = "server".into();
        assert!(korean
            .updated(&[json!({"label":"서버", "ssh":"other"})])
            .is_err());
        editor.label = "새 기기".into();
        assert!(editor.updated(&entries).is_err());
        editor.address = "user@mini.local".into();
        let saved = editor.updated(&entries).unwrap();
        assert_eq!(entries.len(), 1);
        assert_eq!(saved.len(), 2);
        assert_eq!(saved[1]["ssh"], "user@mini.local");
    }

    #[test]
    fn an_ssh_address_opens_a_connect_pane_instead_of_saving() {
        let entries = vec![json!({"label":"미니", "ssh":"mini"})];
        let mut editor = Editor { label: "빌드 서버".into(), address: "ssh://kasa@10.0.0.5:2222".into(), ..Default::default() };
        assert_eq!(
            editor.connect_command(&entries).unwrap().as_deref(),
            Some("kasaterm-cli machines connect 'ssh://kasa@10.0.0.5:2222' --name '빌드 서버' --here")
        );
        editor.label = "미니".into();
        assert!(editor.connect_command(&entries).is_err(), "duplicate name must be refused before connecting");
        editor.address = "ssh://kasa@host;reboot".into();
        assert!(editor.connect_command(&entries).is_err());

        let joined = json!({"label":"빌드", "ssh":"ssh://kasa@10.0.0.5:2222", "serve_socket":"/home/kasa/.local/state/kasaterm/serve.sock"});
        let mut rename = Editor::existing(0, &joined);
        rename.label = "빌드 2".into();
        assert_eq!(rename.connect_command(&[joined.clone()]).unwrap(), None, "renaming a joined device just saves");
        let saved = rename.updated(&[joined.clone()]).unwrap();
        assert_eq!(saved[0]["serve_socket"], joined["serve_socket"]);
        assert_eq!(saved[0]["label"], "빌드 2");
    }

    #[test]
    fn edits_preserve_unknown_metadata_and_reject_changed_rows() {
        let original = json!({"label":"미니", "ssh":"old", "machine_id":"stable", "home":true,
            "key":"fixture-key", "custom":{"keep":true}});
        let mut editor = Editor::existing(0, &original);
        editor.address = "http://127.0.0.1:8765/device".into();
        let saved = editor.updated(&[original.clone()]).unwrap();
        assert!(saved[0].get("ssh").is_none());
        assert_eq!(saved[0]["machine_id"], "stable");
        assert_eq!(saved[0]["custom"], original["custom"]);
        assert_eq!(saved[0]["key"], "fixture-key");
        assert!(editor.updated(&[]).is_err());
        assert!(editor
            .updated(&[json!({"label":"다른 기기", "ssh":"other"})])
            .is_err());
        let both = json!({"label":"두 연결", "base":"http://localhost:8765", "ssh":"mini"});
        let mut rename = Editor::existing(0, &both);
        rename.label = "새 이름".into();
        assert_eq!(rename.updated(&[both]).unwrap()[0]["ssh"], "mini");
    }

    #[test]
    fn ambiguous_names_and_unsafe_addresses_are_not_saved() {
        let entries = vec![json!({"label":"My Mini", "ssh":"mini"})];
        let mut editor = Editor {
            label: " my  mini ".into(),
            address: "server".into(),
            ..Default::default()
        };
        assert!(editor.updated(&entries).is_err());
        editor.label = "새 기기".into();
        for bad in [
            "",
            "-oProxyCommand=x",
            "user@host\nnext",
            "a b",
            "x;reboot",
            "ssh://-oProxyCommand=x",
            "ssh://u:pw@host",
            "http://user:secret@host",
            "https://host/?token=secret",
            "http://host/#fragment",
            "http://[broken",
        ] {
            editor.address = bad.into();
            assert!(editor.updated(&entries).is_err(), "accepted unsafe address");
        }
    }

    #[test]
    fn deletion_is_bound_to_the_original_entry_not_just_its_index() {
        let first = json!({"label":"첫 기기", "ssh":"first"});
        let second = json!({"label":"다른 기기", "ssh":"second"});
        let mut editor = Editor::existing(0, &first);
        editor.deleting = true;
        assert_eq!(
            editor.updated(&[first.clone(), second.clone()]).unwrap(),
            vec![second.clone()]
        );
        assert!(editor.updated(&[second, first]).is_err());
    }

    #[test]
    fn a_device_identity_wins_over_a_similar_display_name() {
        let name = crate::render::pane_identity::DeviceNameRow {
            id: "local-id".into(),
            label: "My Mac".into(),
            name: None,
            local: true,
        };
        let mut machine = MachineRow {
            machine_id: Some("other-id".into()),
            label: "My Mac".into(),
            ssh: String::new(),
            status: String::new(),
            online: false,
            build_match: true,
            sync_target: String::new(),
            key: String::new(),
            guest: false,
        };
        assert!(!matches_name(&name, &machine));
        machine.machine_id = Some("~local-id".into());
        assert!(matches_name(&name, &machine));
        machine.machine_id = None;
        machine.label = " my\u{a0}mac ".into();
        assert!(matches_name(&name, &machine));
    }

    #[test]
    fn connection_summaries_do_not_reveal_url_credentials() {
        assert_eq!(
            display_address("https://name:secret@host:9000/path?token=secret#code"),
            "https://host:9000/path"
        );
        assert_eq!(display_address("user@host"), "user@host");
    }
}
