use super::*;
use crate::macos_ui::settings::{Art, Button, Choice, Control, Group, Page, Row, RowArt};
use crate::render::pane_identity::DeviceNameRow;
use super::appkit_rows::stepper;
use devices::{display_address, matches_name, Editor};

/// 「연결 기기」의 AppKit 폼 — wgpu 쪽(`devices::paint`)과 같은 기기 줄·편집·폰·덮개·디스크·브라우저 묶음이다.
/// 「기기 추가」와 연결 편집은 「다른 기기」 묶음 끝과 그 바로 아래에 둔다 — 누른 자리 곁에서 편집이 열린다.
pub(super) fn appkit_page(s: &Snapshot) -> Page {
    let mut groups = vec![this_device(s), other_devices(s)];
    if let Some(editor) = s.machine_edit.as_ref().filter(|editor| !editor.deleting) {
        groups.push(editor_group(editor));
    }
    if let Some(phone) = s.phone_add.as_ref() {
        groups.push(phone_group(phone));
    }
    groups.push(super::device_account::op::appkit_phones(s));
    groups.extend(lid_away(s));
    groups.push(disk_guard(s));
    groups.push(browser(s));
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
        .footer("기기 이름은 같은 KASA 계정의 PC·폰에 함께 보여요. 연결 주소는 그대로예요.")
}

fn other_devices(s: &Snapshot) -> Group {
    let mut group = Group::new(Some("다른 기기"));
    for (index, machine) in s.machines.iter().enumerate() {
        let name = s.device_names.iter().find(|row| matches_name(row, machine));
        if name.is_some_and(|row| row.local) {
            continue;
        }
        group.push(match devices::removing(s, index) {
            Some(editor) => removal_row(editor),
            None => device_row(s, name, Some((index, machine))),
        });
    }
    for name in s.device_names.iter().filter(|row| !row.local) {
        if !s.machines.iter().any(|machine| matches_name(name, machine)) {
            group.push(device_row(s, Some(name), None));
        }
    }
    let empty = group.rows.is_empty();
    group.push(Row::new("", "", Some(Control::Buttons(vec![
        Button::new("컴퓨터 추가", SettingsAction::AddMachine),
        Button::new("폰 추가", SettingsAction::AddPhone(s.phone_add.is_none())),
    ]))));
    if empty {
        group = group.footer(lines(&[
            "연결된 다른 기기가 없어요. 다른 기기의 앱에서 같은 KASA 계정으로 로그인해 주세요.",
            "직접 연결하려면 「컴퓨터 추가」에서 SSH 별칭이나 주소를 등록하세요. 폰은 「폰 추가」의 QR로 붙여요.",
        ]));
    }
    group
}

/// 「폰 추가」 — 컴퓨터의 「새 기기 연결」처럼 누른 묶음 바로 아래 펼친다. 폰 앱은 주소를 손으로 받지 않아
/// SSH 칸 대신 바깥 연결 스위치와 QR 이 그 자리다(하단바 모바일 판을 걷으며 옮겼다).
fn phone_group(phone: &devices::PhoneAdd) -> Group {
    let mut group = Group::new(Some("새 폰 연결")).row(Row::new(
        "바깥 연결",
        phone.status,
        Some(Control::Switch { on: phone.on, toggle: SettingsAction::PhoneTunnel(!phone.on) }),
    ));
    let mut buttons = vec![Button::new("닫기", SettingsAction::AddPhone(false))];
    if let Some(link) = phone.link.as_ref() {
        let key = format!("{link}\n{:?}", theme::accent());
        group.push(Row::new("", "", Some(Control::Picture { art: Art { key, image: qr_image }, height: QR_SIDE })));
        buttons.push(Button::new("링크 복사", SettingsAction::CopyPhoneLink).primary());
    }
    group.push(Row::new("", "", Some(Control::Buttons(buttons))));
    group.footer(phone.note())
}

const QR_SIDE: f64 = 176.0;

/// 열쇠 첫 줄이 주소, 둘째 줄은 강조색 — 색이 바뀌면 열쇠가 달라 다시 굽는다.
fn qr_image(key: &str) -> Option<objc2::rc::Retained<objc2_app_kit::NSImage>> {
    let address = key.split('\n').next()?;
    let px = (QR_SIDE * 2.0) as u32;
    let rgba = crate::statusbar::mobile_qr_rgba(address, px)?;
    super::appkit_art::rgba_image(&rgba, px, px)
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
        buttons.push(Button::new("기기 연결 제거", SettingsAction::RemoveMachine(index)).symbol("trash"));
    }
    Row::new(shown, hint, (!buttons.is_empty()).then_some(Control::Buttons(buttons))).icon(art)
}

/// 제거 확인 — 누른 그 줄이 확인으로 바뀐다. 목록 아래에 묶음으로 띄우던 때는 누른 자리와 떨어져 무엇을 지우는지 이어지지 않았다.
fn removal_row(editor: &Editor) -> Row {
    let row = Row::new(devices::removal_title(editor), editor.error.as_deref().unwrap_or(devices::REMOVAL_NOTE), Some(Control::Buttons(vec![
        Button::new("취소", SettingsAction::CancelMachine),
        Button::new("연결 제거", SettingsAction::SaveMachine).destructive(),
    ])))
    .icon(icon_art(&crate::device_icons::icon(&editor.label)));
    if editor.error.is_some() { row.warn() } else { row }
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
        None => group.footer("저장하기 전에는 연결 목록이 바뀌지 않아요. Tab으로 다음 입력칸으로 가요."),
    }
}

fn lid_away(s: &Snapshot) -> [Group; 2] {
    let lid = &s.lid_away;
    let on = lid.on;
    let mut away = Group::new(Some("덮어도 마저 하기")).row(Row::new("덮었을 때", "", Some(Control::Popup(vec![
        Choice::new("바로 잠자기", !on, SettingsAction::LidAway(false)),
        Choice::new("마저 하고 잠자기", on, SettingsAction::LidAway(true)),
    ]))));
    if on {
        away.push(stepper("덮인 뒤 최대", lid.minutes, crate::lid_away::MINUTE_CHOICES, |m| format!("{m}분"), SettingsAction::LidAwayMinutes));
    }
    let away = away.footer(crate::lid_away::note(on, lid.ready, &lid.status));

    let mut networks = vec![Choice::new("등록 안 함", lid.hotspot_ssid.is_empty(), SettingsAction::LidHotspotSelect(String::new()))];
    for ssid in &lid.hotspot.networks {
        networks.push(Choice::new(ssid.as_str(), *ssid == lid.hotspot_ssid, SettingsAction::LidHotspotSelect(ssid.clone())));
    }
    if !lid.hotspot_ssid.is_empty() && !lid.hotspot.networks.contains(&lid.hotspot_ssid) {
        networks.push(Choice::new(lid.hotspot_ssid.as_str(), true, SettingsAction::LidHotspotSelect(lid.hotspot_ssid.clone())));
    }
    let mut buttons = vec![Button::new("목록 새로고침", SettingsAction::LidHotspotRefresh)];
    if !lid.hotspot_ssid.is_empty() && !lid.hotspot.busy {
        buttons.push(Button::new("지금 연결 확인", SettingsAction::LidHotspotTest));
    }
    let note = if lid.hotspot.status.is_empty() {
        "먼저 macOS Wi-Fi 메뉴에서 폰에 한 번 연결한 뒤 등록해 주세요. iPhone 자동 활성화는 macOS의 「핫스팟 자동 연결」을 따라요. 연결에 실패해도 잠드는 시간은 늦어지지 않아요"
    } else {
        lid.hotspot.status.as_str()
    };
    let hotspot = Group::new(None)
        .row(Row::new(
            "덮으면 폰 핫스팟 연결",
            "「마저 하고 잠자기」가 켜져 있고 작업 중이면 등록한 핫스팟에 연결해요",
            Some(Control::Switch { on: lid.hotspot_on, toggle: SettingsAction::LidHotspot(!lid.hotspot_on) }),
        ))
        .row(Row::new("등록 핫스팟", "", Some(Control::Popup(networks))))
        .row(Row::new("", "", Some(Control::Buttons(buttons))))
        .footer(note);
    [away, hotspot]
}

fn disk_guard(s: &Snapshot) -> Group {
    use kasa_socket::disk_guard::{CAP_CHOICES_GIB, WARN_CHOICES_GIB};
    let disk = &s.disk;
    let mut group = Group::new(Some("디스크 지키기"))
        .row(stepper("남은 공간 경고", disk.warn_gib, WARN_CHOICES_GIB, |gb| format!("{gb}GB"), SettingsAction::DiskWarnGib))
        .row(Row::new(
            "빌드 산출물 자동 정리",
            "cargo target·flutter build·Xcode DerivedData 중 30분 넘게 안 쓰고 아무도 열지 않은 것만 지워요",
            Some(Control::Switch { on: disk.auto_prune, toggle: SettingsAction::DiskAutoPrune(!disk.auto_prune) }),
        ));
    if disk.auto_prune {
        group.push(stepper("빌드 산출물 상한", disk.cap_gib, CAP_CHOICES_GIB, |gb| format!("{gb}GB"), SettingsAction::DiskBuildCapGib));
    }
    group.footer(disk.note.as_str())
}

/// wgpu 는 「브라우저 기기」 접힘 안에 두지만, 시스템 설정 폼에는 접힘이 없어 묶음 하나로 늘 보인다.
fn browser(s: &Snapshot) -> Group {
    let mut choices = vec![Choice::new("이 기기", s.chrome_machine.is_empty(), SettingsAction::ChromeMachine(String::new()))];
    for label in s.chrome_candidates.iter() {
        choices.push(Choice::new(
            crate::render::pane_identity::device_name(label),
            s.chrome_machine == *label,
            SettingsAction::ChromeMachine(label.clone()),
        ));
    }
    let opens = if s.chrome_machine.is_empty() {
        "캐릭터가 보여 주려고 연 페이지를 이 기기의 브라우저로 열어요."
    } else {
        "캐릭터가 보여 주려고 연 페이지를 고른 기기의 브라우저로 열어요. 연결되지 않으면 못 열었다고 알려 줘요."
    };
    Group::new(Some("캐릭터가 보여 주는 페이지"))
        .row(Row::new("열 기기", "", Some(Control::Popup(choices))))
        .footer(lines(&[opens, "비밀번호·패스키, 북마크·탭 동기화, 팝업 허용, 업데이트는 카사브라우저 설정에서 바꿔요."]))
}

/// 여러 문단을 한 설명 글로 — 문단마다 따로 옮겨야 번역표에 걸린다.
fn lines(paragraphs: &[&str]) -> String {
    paragraphs.iter().map(|line| crate::native_strings::text(line)).collect::<Vec<_>>().join("\n")
}

fn icon_art(key: &str) -> RowArt {
    RowArt::new(Art { key: key.to_owned(), image: icon_image }, 20.0).template()
}

fn icon_image(key: &str) -> Option<objc2::rc::Retained<objc2_app_kit::NSImage>> {
    use objc2::AnyThread;
    let svg = gpu::GpuRenderer::icon_svg(key)?;
    objc2_app_kit::NSImage::initWithData(objc2_app_kit::NSImage::alloc(), &objc2_foundation::NSData::with_bytes(svg.as_bytes()))
}
