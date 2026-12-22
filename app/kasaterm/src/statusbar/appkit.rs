//! 맥 하단바 칸 판 — 그리는 판(`paint_*`)과 같은 모델을 NSPopover 내용(`macos_ui::popover`)으로 옮긴다.
//! 누름은 `Act::Status(hit)` 로 돌아와 그리는 판과 같은 `statusbar_popover_act` 를 탄다.

use super::*;
use crate::macos_ui::popover::{Button, Content, Item, Line, Mark, Picture, Role, Row, Tone};
use crate::macos_ui::popovers::{Act, Tagger};
use state::{StatusbarHit as Hit, StatusbarPopover as Kind};

/// 판을 놓을 자리(pt) — 창 폭·높이와 칩 위아래 중 넓은 쪽의 높이.
pub(crate) struct Room {
    pub(crate) window: (f64, f64),
    pub(crate) fit: f64,
}

struct Acts<'a>(&'a mut Tagger);

impl Acts<'_> {
    fn tag(&mut self, hit: Hit) -> u64 {
        self.0.tag(Act::Status(hit))
    }

    fn button(&mut self, label: &str, hit: Hit) -> Button {
        Button::new(label, self.tag(hit))
    }
}

pub(crate) fn content(sb: &state::StatusbarState, view: &crate::info::InfoSnap, tags: &mut Tagger, room: Room) -> Option<Content> {
    let (kind, _) = sb.popover?;
    let t = &mut Acts(tags);
    // 폭은 그리는 판과 같은 값, 높이 상한도 같은 규칙(포트·예약·사용량은 창 절반, 쪽지·클립은 2/3).
    let half = (room.window.1 * 0.5).max(200.0);
    let most = room.window.1 * 0.65;
    let (items, width, cap): (Vec<Item>, f64, f64) = match kind {
        Kind::Ports => (ports(sb, view, t), 364.0, half),
        Kind::Schedules => (schedules(view, t), 364.0, half),
        Kind::Tunnel => (tunnel(sb, t), 344.0, f64::MAX),
        Kind::Chrome => (chrome(sb, t), 292.0, f64::MAX),
        Kind::Usage => match sb.usage_inspected.as_ref() {
            Some(identity) => (inspected(sb, identity, t), 420.0, f64::MAX),
            None => (usage(sb, view, t), 420.0, half),
        },
        Kind::Clipboard => (clipboard(sb, t), 400.0, most),
        Kind::Notes => (notes_list(t), 380.0, most),
        Kind::Link | Kind::Build => (devices_list(sb, t), 420.0, f64::MAX),
        Kind::Sleep => (sleep(t), 300.0, f64::MAX),
        Kind::Alerts => (alerts(sb, t), 340.0, f64::MAX),
    };
    let width = width.min(room.window.0 - 16.0).max(200.0) as u32;
    Some(Content { items, min_w: width, max_w: width, max_h: room.fit.min(cap).max(120.0) as u32, transient: true })
}

fn icon(name: &'static str) -> Mark {
    Mark::Icon { name, tint: None }
}

/// 캐릭터 이름에 얼굴이 있으면 그 얼굴.
fn face(name: &str) -> Option<Mark> {
    crate::sprites::has_student_face(name)
        .then(|| crate::theme::character_slug_any(name))
        .flatten()
        .map(|slug| Mark::Face(slug.to_string()))
}

/// 판 머리 — 굵은 이름과 오른쪽 요약. 다음 항목을 구분선으로 두어 목록과 함께 굴러가지 않게 한다.
fn head(mark: Option<Mark>, title: &str, trailing: Option<String>) -> Item {
    Item::Row(Row {
        mark,
        name: title.to_string(),
        current: true,
        trailing: trailing.filter(|t| !t.is_empty()).map(|t| (t, Tone::Secondary)),
        ..Row::default()
    })
}

fn text(text: impl Into<String>, tone: Tone) -> Item {
    Item::Text { text: text.into(), tone, small: true }
}

fn ports(sb: &state::StatusbarState, view: &crate::info::InfoSnap, t: &mut Acts) -> Vec<Item> {
    let mut items = vec![head(Some(icon("plug")), "포트", Some(ports_summary(view))), Item::Separator];
    // 웹터미널은 목록이 아니라 이 앱 자신이라 묶음 밖 맨 위 — 폰에서 붙을 주소를 여기서 본다.
    if let Some(port) = &sb.port {
        items.push(Item::Row(Row {
            mark: Some(icon("globe")),
            name: format!("{port}  웹터미널"),
            detail: "이 kasaterm".into(),
            below: true,
            tag: Some(t.tag(Hit::OpenWebTerm)),
            go: true,
            ..Row::default()
        }));
    }
    if view.ports.is_empty() {
        items.push(text(PORTS_EMPTY, Tone::Secondary));
    }
    for (repo, list) in port_groups(view) {
        if !repo.is_empty() {
            items.push(Item::Row(Row {
                mark: Some(icon("folder")),
                name: repo,
                current: true,
                trailing: Some((list.len().to_string(), Tone::Secondary)),
                ..Row::default()
            }));
        }
        for p in list {
            let site = if p.site.is_empty() { p.name.as_str() } else { p.site.as_str() };
            let owner = if p.label.is_empty() { p.pane.clone().unwrap_or_default() } else { p.label.clone() };
            let detail = [format!("127.0.0.1:{}", p.port), owner, p.name.clone()]
                .into_iter().filter(|s| !s.is_empty()).collect::<Vec<_>>().join(" · ");
            // 그리는 판의 점 색 — 띄운 칸이 없으면 꺼도 되고, 셸 밖으로 떨어졌으면 칸을 닫아도 안 죽는다.
            let state = if p.owner_dead {
                Some(("띄운 칸 없음".to_string(), Tone::Danger))
            } else if p.orphan {
                Some(("셸 밖".to_string(), Tone::Secondary))
            } else {
                None
            };
            items.push(Item::Row(Row {
                mark: (!p.kind.is_empty()).then(|| icon(p.kind)),
                name: format!("{}  {site}", p.port),
                detail,
                below: true,
                trailing: state,
                tag: Some(t.tag(Hit::OpenPort(p.port))),
                buttons: vec![t.button("종료", Hit::KillPort(p.pid))],
                ..Row::default()
            }));
        }
    }
    items
}

fn schedules(view: &crate::info::InfoSnap, t: &mut Acts) -> Vec<Item> {
    let list = &view.schedules;
    let mut items = vec![head(Some(icon("rotate-cw")), "예약", Some(schedules_summary(list))), Item::Separator];
    if list.is_empty() {
        items.push(text(SCHEDULES_EMPTY, Tone::Secondary));
    }
    let now = now_epoch();
    for it in list {
        let delete = Button { role: Role::Destructive, ..t.button("삭제", Hit::ScheduleDelete(it.id.clone())) };
        items.push(Item::Row(Row {
            name: schedule_head(it).to_string(),
            detail: schedule_meta(it, now),
            below: true,
            detail_tone: if it.enabled { Tone::Secondary } else { Tone::Warning },
            buttons: vec![t.button(if it.enabled { "멈춤" } else { "켜기" }, Hit::ScheduleToggle(it.id.clone())), delete],
            ..Row::default()
        }));
    }
    items
}

fn tunnel(sb: &state::StatusbarState, t: &mut Acts) -> Vec<Item> {
    let TunnelState { on, host, ready, status } = tunnel_state(sb);
    let device = crate::render::pane_identity::local_device_name().unwrap_or_else(|| "이 기기".to_string());
    let mut items = vec![
        Item::Switch { label: "모바일에서 이어보기".into(), on, tag: t.tag(Hit::ToggleTunnel) },
        text(status, if ready { Tone::Success } else { Tone::Secondary }),
        Item::Separator,
        Item::Row(Row { mark: Some(icon("monitor-smartphone")), name: device, detail: "현재 기기".into(), below: true, ..Row::default() }),
    ];
    let Some(host) = host else {
        items.push(text(tunnel_waiting(on), Tone::Secondary));
        return items;
    };
    if let Some(picture) = qr_picture(&tunnel_url(&host, "/app")) {
        items.push(Item::Image { picture, side: QR_SIDE, tag: Some(t.tag(Hit::OpenAppUrl)) });
    }
    items.push(text("카메라로 스캔해 앱으로 열거나 웹에서 이어보기. 처음이면 앱 설치도 여기서 할 수 있어.", Tone::Secondary));
    items.push(Item::Buttons(vec![t.button("링크 복사", Hit::CopyAppUrl)]));
    items.push(Item::Separator);
    for (label, path, open, copy) in TUNNEL_ROWS {
        items.push(Item::Row(Row {
            name: label.to_string(),
            detail: format!("{host}{path}"),
            below: true,
            tag: Some(t.tag(open)),
            buttons: vec![t.button("복사", copy)],
            ..Row::default()
        }));
    }
    if let Some((label, reachable)) = tunnel_browser(sb) {
        items.push(Item::Separator);
        items.push(text(label, if reachable { Tone::Secondary } else { Tone::Warning }));
    }
    items
}

fn chrome(sb: &state::StatusbarState, t: &mut Acts) -> Vec<Item> {
    let mut items = vec![
        head(Some(icon("globe")), "브라우저 기기", None),
        text("캐릭터가 보여 줄 페이지를 열 기기를 골라줘.", Tone::Secondary),
    ];
    for label in chrome_rows(&sb.chrome_candidates) {
        items.push(Item::Row(Row {
            mark: Some(icon(if label == PHONE_ROW { "smartphone" } else { "monitor-smartphone" })),
            name: chrome_display(label),
            current: chrome_selected(sb, label),
            tag: Some(t.tag(Hit::ChooseChrome(label.to_string()))),
            ..Row::default()
        }));
    }
    items.push(Item::Separator);
    items.push(text(chrome_note(sb), Tone::Secondary));
    items
}

fn usage(sb: &state::StatusbarState, view: &crate::info::InfoSnap, t: &mut Acts) -> Vec<Item> {
    let UsageModel { list, rest, outside, cpu_tab } = usage_model(sb);
    let mut items = vec![Item::Title("사용량".into())];
    // 두 합계가 곧 탭이다 — 고르지 않은 잣대의 값도 늘 보인다.
    if let Some((mem, cpu)) = usage_totals(sb) {
        items.push(Item::Segments {
            labels: vec![format!("메모리 {mem}"), format!("CPU {cpu}")],
            tags: vec![t.tag(Hit::UsageTab(state::UsageTab::Mem)), t.tag(Hit::UsageTab(state::UsageTab::Cpu))],
            selected: usize::from(cpu_tab),
        });
    }
    if let Some(m) = sb.mem.filter(|_| !cpu_tab) {
        let gb = |b: u64| b as f32 / (1024.0 * 1024.0 * 1024.0);
        let advice = m.advice();
        let tone = if advice.is_danger() { Tone::Danger } else if advice == crate::sysmem::Advice::Watch { Tone::Warning } else { Tone::Secondary };
        let why = m.extra_reason().unwrap_or_else(|| m.detail());
        items.push(Item::Row(Row {
            name: advice.headline().to_string(),
            detail: format!("{why} · {:.1}G / {:.0}G", gb(m.wired), gb(m.total)),
            below: true,
            trailing: Some((format!("{} {:.0}%", crate::sysmem::WIRED_LABEL, m.wired_pct()), tone)),
            ..Row::default()
        }));
        items.push(Item::Separator);
    }
    let inspect = |pid: u32| sb.usage_processes.iter().find(|row| row.id.pid == pid).map(|row| Hit::InspectProcess(row.id.clone()));
    if !outside.is_empty() {
        items.push(text(usage_outside_head(cpu_tab, &outside), Tone::Secondary));
        for a in &outside {
            let hit = inspect(a.pid);
            items.push(Item::Row(Row {
                name: format!("{} · 실행 {}개", a.name, a.procs),
                trailing: Some((usage_outside_value(cpu_tab, a), if cpu_tab && a.is_hog() { Tone::Danger } else { Tone::Primary })),
                go: hit.is_some(),
                tag: hit.map(|hit| t.tag(hit)),
                ..Row::default()
            }));
        }
        items.push(Item::Separator);
    }
    if list.is_empty() {
        items.push(text("아직 재는 중…", Tone::Secondary));
    }
    for (pid, cpu, rss_kb, comm) in &list {
        let (name, owner) = usage_owner(view, *pid, comm);
        let hit = inspect(*pid);
        items.push(Item::Row(Row {
            mark: face(&owner),
            name,
            below: !owner.is_empty(),
            detail: owner,
            trailing: Some((usage_value(cpu_tab, *cpu, *rss_kb), Tone::Primary)),
            go: hit.is_some(),
            tag: hit.map(|hit| t.tag(hit)),
            ..Row::default()
        }));
    }
    // 「그 외」는 굴리지 않아도 보이게 목록 밖에 둔다 — 합계와 목록이 안 맞는다는 오해를 막는 줄이다.
    if let Some((n, cpu, rss)) = rest {
        items.push(Item::Separator);
        items.push(Item::Row(Row {
            name: format!("그 외 {n}개"),
            trailing: Some((usage_rest_value(cpu_tab, cpu, rss), Tone::Secondary)),
            ..Row::default()
        }));
    }
    items
}

fn inspected(sb: &state::StatusbarState, identity: &crate::process_usage::Identity, t: &mut Acts) -> Vec<Item> {
    let rows = crate::process_usage::descendants(&sb.usage_processes, identity);
    let mut items = vec![
        Item::Row(Row {
            mark: Some(Mark::Symbol("chevron.left")),
            name: usage::inspected_title(&rows),
            current: true,
            tag: Some(t.tag(Hit::UsageBack)),
            ..Row::default()
        }),
        Item::Separator,
    ];
    if rows.is_empty() {
        items.push(text(usage::INSPECTED_GONE, Tone::Secondary));
    }
    for row in &rows {
        let line = usage::proc_line(sb, row);
        items.push(Item::Row(Row {
            name: line.name,
            detail: line.detail,
            below: true,
            trailing: Some((line.value, Tone::Primary)),
            buttons: line.button.into_iter().map(|(label, hit, armed)| Button {
                role: if armed { Role::Destructive } else { Role::Normal },
                ..t.button(label, hit)
            }).collect(),
            ..Row::default()
        }));
    }
    items
}

fn clipboard(sb: &state::StatusbarState, t: &mut Acts) -> Vec<Item> {
    let history = crate::clipboard::history();
    let mut items = vec![head(None, "최근 복사", Some("눌러서 내용 보기".into())), Item::Separator];
    if history.is_empty() {
        items.push(text("아직 복사한 것이 없다", Tone::Secondary));
    }
    for (i, item) in history.iter().enumerate() {
        let expanded = sb.clip_expanded == Some(item.id);
        let remove = Button { role: Role::Destructive, ..t.button("삭제", Hit::RemoveClip(item.id)) };
        items.push(Item::Row(Row {
            mark: Some(Mark::Symbol(if expanded { "chevron.down" } else { "chevron.right" })),
            name: crate::clipboard::preview_item(item, 120),
            // 지금 것은 굵게 — 목록에서 눈이 먼저 닿아야 하는 줄이다.
            current: i == 0,
            tag: Some(t.tag(Hit::PickClip(item.id))),
            buttons: vec![t.button("복사", Hit::CopyClip(item.id)), remove],
            lines: if expanded { vec![Line { text: clip_detail(item), tone: Tone::Secondary, max_lines: CLIP_LINES }] } else { Vec::new() },
            ..Row::default()
        }));
    }
    items
}

/// 펼친 클립은 이 줄 수에서 접는다 — 큰 덩어리 하나가 판 전체를 먹지 않게. 전체는 복사해서 본다.
const CLIP_LINES: u8 = 24;

fn notes_list(t: &mut Acts) -> Vec<Item> {
    let entries = notes::unread();
    let now = notes::now_secs();
    let read_all = (!entries.is_empty()).then(|| t.button("모두 읽음", Hit::ReadAllNotes));
    let mut items = vec![
        Item::Row(Row { name: notes::NOTES_TITLE.into(), current: true, buttons: read_all.into_iter().collect(), ..Row::default() }),
        Item::Separator,
    ];
    if entries.is_empty() {
        items.push(text(notes::NOTES_EMPTY, Tone::Secondary));
    }
    for entry in entries {
        let note = &entry.note;
        let (word, mood) = notes::kind_word(&note.kind);
        let who = match &entry.machine {
            Some(machine) => format!("{} · {machine}", notes::note_who(note)),
            None => notes::note_who(note).to_string(),
        };
        items.push(Item::Row(Row {
            mark: face(&note.character).or(Some(icon("bell"))),
            name: who,
            detail: word.into(),
            detail_tone: match mood {
                notes::Mood::Attention => Tone::Warning,
                notes::Mood::Done => Tone::Success,
                notes::Mood::Plain => Tone::Secondary,
            },
            trailing: Some((notes::ago(note.when, now), Tone::Secondary)),
            tag: Some(t.tag(Hit::OpenNote(entry.machine.clone(), note.id, note.pane.clone()))),
            buttons: vec![t.button("지우기", Hit::DeleteNote(entry.machine.clone(), note.id))],
            lines: vec![Line { text: note.summary.clone(), tone: Tone::Secondary, max_lines: 2 }],
            ..Row::default()
        }));
    }
    items
}

fn account_lines(account: Option<&crate::device_accounts::DeviceAccount>) -> Vec<Line> {
    let Some(account) = account else { return Vec::new() };
    let mut lines = vec![Line { text: account.line.clone(), tone: Tone::Secondary, max_lines: 1 }];
    if let Some(warning) = &account.warning {
        lines.push(Line { text: warning.clone(), tone: Tone::Danger, max_lines: 2 });
    }
    lines
}

/// 「이 기기」 — 설정 「앱 일반」 맨 위 새 버전 줄과 같은 말(제목·설명)과 주 단추 하나, 그 아래 계정 줄.
fn local_row(sb: &state::StatusbarState, t: &mut Acts) -> Item {
    let content = crate::update_card::settings_content(
        crate::update_card::current().as_ref(), &crate::update_card::Facts::here(),
        crate::update_card::last_checked(), std::time::SystemTime::now(),
    );
    let mut lines: Vec<Line> = content.body.iter().enumerate().map(|(i, text)| Line {
        text: text.clone(),
        tone: if i == 0 && content.warn { Tone::Warning } else { Tone::Secondary },
        max_lines: 2,
    }).collect();
    lines.extend(account_lines(sb.local_account.as_ref()));
    let buttons = content.buttons.last().map(|(label, action)| {
        let mut button = t.button(label, Hit::Update(*action));
        button.enabled = !content.disabled;
        button
    });
    Item::Row(Row {
        name: "이 기기".into(),
        current: true,
        detail: content.title,
        below: true,
        buttons: buttons.into_iter().collect(),
        lines,
        ..Row::default()
    })
}

fn devices_list(sb: &state::StatusbarState, t: &mut Acts) -> Vec<Item> {
    let summary = crate::machinescol::status_links_summary(&crate::machinescol::status_links());
    let mut items = vec![
        head(None, "기기 · 업데이트", Some(summary)),
        Item::Separator,
        local_row(sb, t),
    ];
    for row in devices::machine_rows() {
        let install = row.install.map(|target| t.button("업데이트", Hit::BuildSend(row.label.clone(), target)));
        items.push(Item::Row(Row {
            name: crate::render::pane_identity::device_name(&row.label),
            current: true,
            detail: row.state,
            below: true,
            buttons: install.into_iter().collect(),
            lines: account_lines(row.account.as_ref()),
            ..Row::default()
        }));
    }
    items.push(Item::Separator);
    items.push(Item::Buttons(vec![t.button("기기 설정", Hit::OpenMachines)]));
    items
}

/// 사이드바 아래 줄의 경고 묶음 — 걸린 것마다 한 줄, 누르면 그 일을 다루는 판이나 자리로 간다.
fn alerts(sb: &state::StatusbarState, t: &mut Acts) -> Vec<Item> {
    use crate::statusbar::AlertKind;
    let mut items = vec![Item::Title("주의".into())];
    let Some(summary) = crate::statusbar::alert_summary(sb, sb.disk.as_ref()) else {
        items.push(text("지금은 걸린 것이 없어요.", Tone::Secondary));
        return items;
    };
    for line in summary.lines {
        let (mark, hit) = match line.kind {
            AlertKind::Memory => ("triangle-alert", Hit::OpenUsage),
            AlertKind::Disk => ("database", Hit::OpenDiskBiggest),
            AlertKind::Sleep => ("moon", Hit::OpenMachines),
        };
        let tint = if line.danger { crate::theme::danger() } else { crate::theme::attention() };
        items.push(Item::Row(Row {
            mark: Some(Mark::Icon { name: mark, tint: Some(tint) }),
            name: line.title,
            detail: line.detail,
            below: true,
            go: true,
            tag: Some(t.tag(hit)),
            ..Row::default()
        }));
    }
    items
}

fn sleep(t: &mut Acts) -> Vec<Item> {
    use crate::lid_away::Glance;
    let glance = crate::lid_away::glance();
    let on = !matches!(glance, Glance::Off);
    let tone = match glance {
        Glance::On | Glance::Awake => Tone::Success,
        Glance::NeedsSetup => Tone::Warning,
        Glance::Off | Glance::Checking => Tone::Secondary,
    };
    let status = crate::lid_away::status_line().unwrap_or_default();
    vec![
        Item::Switch { label: "덮어도 마저 하기".into(), on, tag: t.tag(Hit::ToggleLidAway) },
        text(glance.label(), tone),
        Item::Separator,
        text(crate::lid_away::note(on, crate::lid_away::sudo_ready(), status), Tone::Secondary),
        Item::Separator,
        Item::Row(Row { mark: Some(icon("settings-2")), name: "기기 설정 열기".into(), tag: Some(t.tag(Hit::OpenMachines)), ..Row::default() }),
    ]
}

/// QR 한 변(pt). 그리는 판과 같은 크기 — 폰 카메라가 창 너머로도 잡는 크기다.
const QR_SIDE: u32 = 152;

/// 웹 설치 페이지와 같은 모양의 QR 을 두 배로 구워 둔다. 주소·강조색이 같으면 다시 굽지 않는다.
fn qr_picture(address: &str) -> Option<Picture> {
    thread_local! {
        static LAST: std::cell::RefCell<Option<Picture>> = const { std::cell::RefCell::new(None) };
    }
    let px = QR_SIDE * 2;
    let key = format!("qr:{address}:{:?}", theme::accent());
    if let Some(found) = LAST.with(|last| last.borrow().as_ref().filter(|p| p.key == key).cloned()) {
        return Some(found);
    }
    let rgba = mobile_qr_rgba(address, px)?;
    let picture = Picture { key, rgba: rgba.into(), w: px, h: px };
    LAST.with(|last| *last.borrow_mut() = Some(picture.clone()));
    Some(picture)
}
