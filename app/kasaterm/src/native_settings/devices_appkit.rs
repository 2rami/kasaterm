use super::*;
use crate::macos_ui::settings::{Art, Button, Card, Control, Group, Page, Row, RowArt};
use crate::render::pane_identity::DeviceNameRow;
use super::appkit_rows::stepper;
use devices::{display_address, matches_name, Editor};

/// 「연결 기기」의 AppKit 폼 — wgpu 쪽(`devices::paint`)과 같은 기기 줄·편집·설치·폰·디스크 묶음이다.
/// 「기기 추가」와 연결 편집은 「다른 기기」 묶음 끝과 그 바로 아래에 둔다 — 누른 자리 곁에서 편집이 열린다.
pub(super) fn appkit_page(s: &Snapshot) -> Page {
    let mut groups = vec![this_device(s), other_devices(s)];
    if let Some(editor) = s.machine_edit.as_ref().filter(|editor| !editor.deleting) {
        groups.push(editor_group(editor));
    }
    groups.push(install());
    groups.push(super::appearance_appkit::device_icons(s));
    if s.device_icons.len() > 1 { groups.push(super::appearance_appkit::device_looks(s)); }
    groups.push(disk_guard(s));
    Page { note: None, groups }
}

fn this_device(s: &Snapshot) -> Group {
    let row = match s.device_names.iter().find(|row| row.local) {
        Some(local) => device_row(s, Some(local), None),
        None => Row::new(crate::info::cached_local_machine_name().unwrap_or("이 기기"), "지금 설정하고 있는 기기", None)
            .icon(icon_art("settings-devices")),
    };
    Group::new(Some("이 기기"))
        .row(row)
        .info("기기 이름은 같은 KASA 계정의 PC·폰에 함께 보여요. 연결 주소는 그대로예요.")
}

fn other_devices(s: &Snapshot) -> Group {
    let mut group = Group::new(Some("다른 기기"));
    for (index, machine) in s.machines.iter().enumerate() {
        let name = s.device_names.iter().find(|row| matches_name(row, machine));
        if name.is_some_and(|row| row.local) {
            continue;
        }
        group.push(device_row(s, name, Some((index, machine))));
    }
    for name in s.device_names.iter().filter(|row| !row.local) {
        if !s.machines.iter().any(|machine| matches_name(name, machine)) {
            group.push(device_row(s, Some(name), None));
        }
    }
    let empty = group.rows.is_empty();
    group.push(Row::new("", "", Some(Control::Buttons(vec![Button::new("컴퓨터 추가", SettingsAction::AddMachine)]))));
    if empty {
        group = group.footer("다른 기기에서 같은 KASA 계정으로 로그인하면 여기에 보여요.");
    }
    group
}

fn install() -> Group {
    use phone_setup::{Press, Step, COMPUTER, COMPUTER_BUTTON, PHONE, PHONE_BUTTON, TITLE};
    Group::new(Some(TITLE)).row(Row::new("", "", Some(Control::Cards(vec![
        Card {
            symbols: &["ipad.and.iphone"],
            title: PHONE.into(),
            button: Button::new(PHONE_BUTTON, SettingsAction::PhoneSetup(Press::Show(Step::Install))),
        },
        Card {
            symbols: &["macbook", "pc"],
            title: COMPUTER.into(),
            button: Button::new(COMPUTER_BUTTON, SettingsAction::OpenInstallSite),
        },
    ]))))
}

/// 기기 한 줄 — 아이콘, 이름, 상태·주소 설명, 오른쪽 그림 단추. 이름을 고치는 중이면 그 자리가 글 칸이 된다.
fn device_row(s: &Snapshot, name: Option<&DeviceNameRow>, machine: Option<(usize, &MachineRow)>) -> Row {
    let label = name
        .map(|row| row.label.as_str())
        .or_else(|| machine.map(|(_, row)| row.label.as_str()))
        .unwrap_or("");
    let shown = name
        .and_then(|row| row.name.as_deref())
        .filter(|name| !name.is_empty())
        .unwrap_or(if label.is_empty() { "이름 없는 연결" } else { label });
    let art = icon_art(&crate::device_icons::icon(label));
    if let Some((_, value)) = s.device_name_edit.as_ref().filter(|(id, _)| name.is_some_and(|row| row.id == *id)) {
        return Row::new(shown, "Enter 완료 · 비우면 원래 이름 사용", Some(Control::Field {
            field: SettingsInput::DeviceName,
            value: value.clone(),
            placeholder: field_placeholder(SettingsInput::DeviceName).into(),
        }))
        .icon(art);
    }

    let status = if name.is_some_and(|row| row.local) {
        "사용 중 · 이 기기"
    } else {
        machine.map(|(_, row)| row.status.as_str()).unwrap_or("연결 상태 확인 필요")
    };
    let mut hint = crate::native_strings::text(status).into_owned();
    if let Some((_, machine)) = machine {
        hint.push('\n');
        hint.push_str(&display_address(&machine.ssh));
        if !machine.key.is_empty() {
            hint.push_str(&format!(" · {} {}", crate::native_strings::text("키"), machine.key));
        }
    }

    let mut buttons = Vec::new();
    if let Some((_, machine)) = machine.filter(|(_, row)| row.online && !row.build_match && !row.guest && !row.sync_target.is_empty()) {
        buttons.push(Button::new(
            "이 빌드 보내기",
            SettingsAction::SyncMachine(machine.label.clone(), machine.sync_target.clone()),
        ));
    }
    if let Some(row) = name {
        buttons.push(Button::new("기기 이름 바꾸기", SettingsAction::FocusDeviceName(row.id.clone())).symbol("pencil"));
    }
    if let Some((index, _)) = machine.filter(|(_, row)| !row.guest) {
        buttons.push(Button::new("연결 정보 수정", SettingsAction::FocusMachineField(index, true)).symbol("slider.horizontal.3"));
        buttons.push(Button::new("기기 연결 제거", SettingsAction::RemoveMachine(index)).symbol("trash").destructive());
    }
    Row::new(shown, hint, (!buttons.is_empty()).then_some(Control::Buttons(buttons))).icon(art)
}

fn editor_group(editor: &Editor) -> Group {
    let title = if editor.original.is_some() {
        "연결 정보 수정"
    } else {
        "새 기기 연결"
    };
    let mut group = Group::new(Some(title));
    for (label, value, field) in [
        ("연결 이름", &editor.label, SettingsInput::MachineLabel),
        ("연결 주소", &editor.address, SettingsInput::MachineAddress),
    ] {
        group.push(Row::new(label, "", Some(Control::Field {
            field,
            value: value.clone(),
            placeholder: field_placeholder(field).into(),
        })));
    }
    group.push(Row::new("", "", Some(Control::Buttons(vec![
        Button::new("취소", SettingsAction::CancelMachine),
        Button::new("저장", SettingsAction::SaveMachine).primary(),
    ]))));
    match editor.error.as_deref() {
        Some(error) => group.footer_error(error),
        None => group.info("연결 주소에는 SSH 별칭이나 주소를 적어요. 저장하기 전에는 연결 목록이 바뀌지 않아요."),
    }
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

fn icon_art(key: &str) -> RowArt {
    RowArt::new(Art { key: key.to_owned(), image: icon_image }, 20.0).template()
}

fn icon_image(key: &str) -> Option<objc2::rc::Retained<objc2_app_kit::NSImage>> {
    use objc2::AnyThread;
    let svg = gpu::GpuRenderer::icon_svg(key)?;
    objc2_app_kit::NSImage::initWithData(objc2_app_kit::NSImage::alloc(), &objc2_foundation::NSData::with_bytes(svg.as_bytes()))
}
