use super::*;
use crate::macos_ui::settings::{Button, Card, Choice, Control, Group, Page, Row, RowArt};
use super::appkit_rows::stepper;
use devices::{Device, Editor};

/// 「연결 기기」의 AppKit 폼 — wgpu 쪽(`devices::paint`)과 같은 기기 목록·추가·디스크 묶음이다.
/// 기기 하나의 이름·색·아이콘·연결은 그 줄의 「편집」 아래에만 있다. 종류별 묶음으로 나누면 같은 기기가 묶음마다 되풀이된다.
pub(super) fn appkit_page(s: &Snapshot) -> Page {
    let mut groups = vec![device_list(s), add()];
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

fn device_list(s: &Snapshot) -> Group {
    let mut group = Group::new(Some("내 기기"));
    let devices = devices::list(s);
    let several = devices.len() > 1;
    for device in devices {
        let open = s.device_open.as_deref() == Some(device.key.as_str());
        group.push(
            Row::new(device.shown, crate::native_strings::text(device.status()), Some(Control::Buttons(vec![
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

/// 「편집」을 누른 기기의 줄 바로 아래.
fn detail(group: &mut Group, s: &Snapshot, device: &Device, several: bool) {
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
    let mut picks = vec![Control::Swatches(swatches)];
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

fn add() -> Group {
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
