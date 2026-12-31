use super::*;
use crate::macos_ui::settings::{Button, Card, Choice, Control, Group, Page, Ramp, Row, RowArt};
use super::appkit_rows::stepper;
use devices::{Device, Editor};

/// 「연결 기기」의 AppKit 폼 — wgpu 쪽(`devices::paint`)과 같은 기기 목록·추가·디스크 묶음이다.
/// 기기 하나의 이름·색·아이콘·연결은 그 줄의 「편집」 아래에만 있다. 종류별 묶음으로 나누면 같은 기기가 묶음마다 되풀이된다.
pub(super) fn appkit_page(s: &Snapshot) -> Page {
    let mut groups = Vec::new();
    if let Some((note, asked)) = crate::join::waiting(&s.roster) {
        groups.push(Group::new(Some("허락을 기다려요")).row(Row::new(note, asked, None).icon(plate("lock"))));
    }
    let asking = devices::asking(s);
    if !asking.is_empty() {
        let mut group = Group::new(Some("새 기기"));
        for (title, detail, name, buttons) in asking {
            let look = crate::device_icons::look(name);
            let last = buttons.len() - 1;
            let buttons = buttons.into_iter().enumerate()
                .map(|(at, (label, action))| if at == last { Button::new(label, action).primary() } else { Button::new(label, action) }).collect();
            group.push(Row::new(title, detail, Some(Control::Buttons(buttons)))
                .icon(RowArt::new(device_art::art(device_art::Kind::Plate, &look.icon, look.tint), f64::from(device_art::PLATE))));
        }
        if devices::may_be_home(s) {
            group.push(Row::new(devices::JOIN_HOME, "", Some(Control::Switch { on: s.join_home, toggle: SettingsAction::Home(crate::home_base::Press::WithJoin) })).inset());
        }
        groups.push(group);
    }
    groups.extend(home(s));
    groups.extend([device_list(s), tint(s), add(s)]);
    if let Some(editor) = s.machine_edit.as_ref().filter(|editor| editor.original.is_none() && !editor.deleting) {
        let mut group = Group::new(Some("주소로 연결"));
        editor_rows(&mut group, editor, false, false);
        groups.push(match editor.error.as_deref() {
            Some(error) => group.footer_error(error),
            None => group.footer(devices::ADDRESS_NOTE),
        });
    }
    groups.push(disk_guard(s));
    Page { note: None, groups }
}

/// 본진 한 줄. 고르는 판은 설정 창에 붙는 시트다(`macos_ui::popover_sheet`).
fn home(s: &Snapshot) -> Option<Group> {
    let (name, note, button, bad, label) = crate::home_base::row(&s.roster)?;
    let icon = match label {
        Some(label) => {
            let look = crate::device_icons::look(&label);
            RowArt::new(device_art::art(device_art::Kind::Plate, &look.icon, look.tint), f64::from(device_art::PLATE))
        }
        None => plate("server"),
    };
    let row = Row::new(name, note, Some(Control::Buttons(vec![Button::new(button, SettingsAction::Home(crate::home_base::Press::Open))]))).icon(icon);
    Some(Group::new(Some(crate::home_base::TITLE)).row(if bad { row.warn() } else { row }))
}

fn device_list(s: &Snapshot) -> Group {
    let mut group = Group::new(Some("내 기기"));
    let devices = devices::list(s);
    let several = devices.len() > 1;
    for device in devices {
        let open = s.device_open.as_deref() == Some(device.key.as_str());
        group.push(
            Row::new(device.shown, crate::native_strings::text(&device.status()), Some(Control::Buttons(vec![
                Button::new(if open { "완료" } else { "편집" }, SettingsAction::OpenDevice(device.key.clone())),
            ])))
            .icon(RowArt::new(device_art::art(device_art::Kind::Plate, &device.look.icon, device.look.tint), f64::from(device_art::PLATE))),
        );
        if open {
            detail(&mut group, s, &device, several);
        }
    }
    group
}

/// 보는 기기의 색을 앱에 입히는 정도. 예시는 색을 고른 기기들로 — 눈금을 움직이면 함께 바뀐다.
fn tint(s: &Snapshot) -> Group {
    use crate::{device_tint::{DeviceTint, Reach}, pane_options::Change};
    let tint = s.pane_options.device_tint;
    let change = SettingsAction::PaneOption;
    let mut group = Group::new(Some("기기 색 입히기")).row(Row::new("입힐 곳", "", Some(Control::Segmented(
        Reach::CHOICES.map(|(reach, _, label)| Choice::new(label, reach == tint.reach, change(Change::TintReach(reach)))).to_vec(),
    ))).info("보는 기기의 색으로 앱이 물들어요. 기기가 하나뿐이면 물들이지 않아요"));
    for (label, setting, value) in devices::tint_levels(tint) {
        let ramp = match setting {
            RangeSetting::TintDepth => Ramp(|value| RangeSetting::TintDepth.action(value)),
            RangeSetting::TintPane => Ramp(|value| RangeSetting::TintPane.action(value)),
            _ => Ramp(|value| RangeSetting::TintLight.action(value)),
        };
        group.push(super::window_panes_appkit::slider(label, setting, value, ramp));
    }
    if tint != DeviceTint::default() {
        group.push(Row::new("", "", Some(Control::Buttons(vec![Button::new("기본값으로", change(Change::TintReset))]))));
    }
    group
}

/// 「편집」을 누른 기기의 줄 바로 아래.
fn detail(group: &mut Group, s: &Snapshot, device: &Device, several: bool) {
    if device.only_member() {
        cut(group, s, device);
        return;
    }
    group.push(Row::new("", "", Some(Control::Picture {
        art: device_art::art(device_art::Kind::Sample, &device.look.icon, device.look.tint),
        height: f64::from(device_art::SAMPLE.1),
    })).inset());
    if let Some(name) = device.name {
        let value = s.device_name_edit.as_ref().filter(|(id, _)| *id == name.id).map_or(device.shown, |(_, value)| value.as_str());
        group.push(Row::new("이름", "", Some(Control::Field {
            field: SettingsInput::DeviceName,
            value: value.to_owned(),
            placeholder: device.label.to_owned(),
        })).inset());
    }
    let swatches = device.colors().into_iter()
        .map(|(label, rgb, on, action)| (Choice::new(label, on, action), rgb))
        .collect();
    let [r, g, b, _] = device.look.tint;
    let mut picks = vec![Control::Swatches(swatches), Control::ColorField { rgb: [r, g, b], field: SettingsInput::DeviceHex }];
    if device.look.painted {
        picks.push(Control::Buttons(vec![Button::new("자동", SettingsAction::DeviceColor(device.label.to_owned(), None))]));
    }
    group.push(Row::new("색", "", Some(Control::Inline(picks))).inset());

    let glyphs = device.icons().into_iter()
        .map(|(icon, label, on, action)| (Choice::new(label, on, action), super::appearance_appkit::device_icon(&icon)))
        .collect();
    let mut more = vec![Button::new("SVG 가져오기…", SettingsAction::ImportDeviceIcon(device.label.to_owned()))];
    if device.look.choice != "auto" {
        more.push(Button::new("자동으로 되돌리기", SettingsAction::DeviceIcon(device.label.to_owned(), "auto".into())));
    }
    group.push(Row::new("아이콘", "", Some(Control::Inline(vec![
        Control::Glyphs(glyphs),
        Control::Menu { title: "더 보기".into(), items: more },
    ]))).inset());

    if several && devices::falling(s) {
        let choices = super::device_weathers(s, device).into_iter().map(|(label, on, action)| Choice::new(label, on, action)).collect();
        group.push(Row::new("일할 때 날씨", "", Some(Control::Popup(choices))).inset());
    }
    runs(group, s, device);
    cut(group, s, device);
    let Some((index, machine)) = device.machine.filter(|(_, row)| !row.guest) else { return };
    match s.machine_edit.as_ref().filter(|editor| !editor.deleting && editor.original.as_ref().is_some_and(|(at, _)| *at == index)) {
        Some(editor) => {
            editor_rows(group, editor, device.name.is_some(), true);
            if let Some(error) = editor.error.as_deref() {
                group.push(Row::new("", error, None).warn().inset());
            }
        }
        None => {
            let mut buttons = Vec::new();
            if device.outdated() {
                buttons.push(Button::new("이 빌드 보내기", SettingsAction::SyncMachine(machine.label.clone(), machine.sync_target.clone())));
            }
            buttons.push(Button::new("주소 바꾸기", SettingsAction::FocusMachineField(index, true)));
            buttons.push(Button::new("기기 연결 제거", SettingsAction::RemoveMachine(index)).symbol("trash").destructive());
            group.push(Row::new("주소", device.address(), Some(Control::Buttons(buttons))).inset());
        }
    }
}

/// 이 기기에 다른 기기가 돌린 명령 — 칸 없이 도는 일이라 여기가 사람이 보는 유일한 자리다.
fn runs(group: &mut Group, s: &Snapshot, device: &Device) {
    let Some(runs) = shell_runs::of(device.label) else { return };
    let more = (runs.len() > 1).then(|| Control::Buttons(vec![Button::new(shell_runs::button(s.shell_runs_open), SettingsAction::ShowShellRuns)]));
    group.push(Row::new(shell_runs::TITLE, if s.shell_runs_open { String::new() } else { shell_runs::latest(&runs) }, more).inset());
    for run in runs.iter().filter(|_| s.shell_runs_open) {
        let row = Row::new(run.line.as_str(), run.about.as_str(), None).inset();
        group.push(if run.failed { row.warn() } else { row });
    }
}

fn editor_rows(group: &mut Group, editor: &Editor, named: bool, inset: bool) {
    let mut push = |row: Row| group.push(if inset { row.inset() } else { row });
    for (label, value, field) in devices::editor_fields(editor, named) {
        push(Row::new(label, "", Some(Control::Field {
            field,
            value: value.clone(),
            placeholder: field_placeholder(field).into(),
        })));
    }
    push(Row::new("", "", Some(Control::Buttons(vec![
        Button::new("취소", SettingsAction::CancelMachine),
        Button::new("저장", SettingsAction::SaveMachine).primary(),
    ]))));
}

/// 이름 앞의 옅은 그림판 — 기기 줄의 색 판과 같은 크기다.
fn plate(icon: &str) -> RowArt {
    RowArt::new(device_art::art(device_art::Kind::Plate, icon, theme::text_dim()), f64::from(device_art::PLATE))
}

fn cut(group: &mut Group, s: &Snapshot, device: &Device) {
    let Some(member) = device.member else { return };
    let (label, note, buttons) = devices::cut_row(s, member);
    let last = buttons.len() - 1;
    let buttons = buttons.into_iter().enumerate()
        .map(|(at, (label, action))| if at == last { Button::new(label, action).destructive() } else { Button::new(label, action) }).collect();
    group.push(Row::new(label, note, Some(Control::Buttons(buttons))).inset());
}

fn add(s: &Snapshot) -> Group {
    if let Some(steps) = phone_setup::steps(&s.roster) {
        let mut group = Group::new(Some(phone_setup::TITLE));
        for (icon, title, note) in steps {
            group.push(Row::new(title, note, None).icon(plate(icon)));
        }
        let buttons = phone_setup::ways().map(|way| Button::new(way.short, way.action));
        group.push(Row::new("", "", Some(Control::Buttons(buttons.into()))));
        return group;
    }
    let cards = phone_setup::ways().map(|way| Card {
        symbols: way.symbols,
        title: way.title.into(),
        note: way.note.into(),
        button: Button::new(way.button, way.action),
    });
    Group::new(Some(phone_setup::TITLE)).row(Row::new("", "", Some(Control::Cards(cards.into()))))
}

fn disk_guard(s: &Snapshot) -> Group {
    use kasa_socket::disk_guard::{CAP_CHOICES_GIB, WARN_CHOICES_GIB};
    let disk = &s.disk;
    let mut group = Group::new(Some("디스크 지키기"))
        .row(stepper("남은 공간 경고", disk.warn_gib, WARN_CHOICES_GIB, |gb| format!("{gb}GB"), SettingsAction::DiskWarnGib))
        .row(Row::new(
            "빌드 산출물 자동 정리",
            "",
            Some(Control::Switch { on: disk.auto_prune, toggle: SettingsAction::DiskAutoPrune(!disk.auto_prune) }),
        ).info("cargo target·flutter build·Xcode DerivedData 중 30분 넘게 안 쓰고 아무도 열지 않은 것만 지워요"));
    if disk.auto_prune {
        group.push(stepper("빌드 산출물 상한", disk.cap_gib, CAP_CHOICES_GIB, |gb| format!("{gb}GB"), SettingsAction::DiskBuildCapGib));
    }
    group.footer(disk.note.as_str())
}
