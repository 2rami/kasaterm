//! 「연결 기기 → 다른 기기에 설치」 — 폰은 QR 두 장을 차례로(앱 받기 → 이 기기에 연결), 컴퓨터는 설치 페이지를 연다.
//! 맥은 칸 둘(`Control::Cards`)과 설정 창에 붙는 시트(`macos_ui::popover_sheet`)로, 다른 곳은 묶음 안에 펼쳐 그린다.

use super::*;

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Step {
    Install,
    Connect,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(crate) enum Press {
    Show(Step),
    Copy,
    /// 바깥 연결을 켠다 — 꺼져 있으면 폰이 이 기기에 닿지 못한다.
    Open,
    Close,
}

#[derive(Clone, Debug, PartialEq)]
pub(crate) struct View {
    pub step: Step,
    /// QR 이 여는 주소. 아직 모르면 None.
    pub link: Option<String>,
    /// 바깥 연결이 꺼져 있다.
    pub closed: bool,
}

pub(crate) const TITLE: &str = "기기 추가";

/// 기기를 더하는 길 하나.
pub(crate) struct Way {
    #[cfg(target_os = "macos")]
    pub symbols: &'static [&'static str],
    #[cfg_attr(target_os = "macos", allow(dead_code))]
    pub icons: &'static [&'static str],
    pub title: &'static str,
    pub note: &'static str,
    pub button: &'static str,
    /// 걸음 아래 나란히 설 때의 단추 이름 — 제목이 없어 무엇을 여는지까지 말한다.
    pub short: &'static str,
    pub action: SettingsAction,
}

/// 폰은 로그인이면 끝나지만, 컴퓨터끼리는 계정만으로 이어지지 않아 주소를 한 번 적어야 한다(docs/kasanet.md 「배우기」).
pub(crate) fn ways() -> [Way; 3] {
    [
        Way {
            #[cfg(target_os = "macos")]
            symbols: &["ipad.and.iphone"],
            icons: &["smartphone"],
            title: "iPhone·iPad",
            note: "설치하고 로그인하면 끝",
            button: "QR 보기…",
            short: "폰은 QR로…",
            action: SettingsAction::PhoneSetup(Press::Show(Step::Install)),
        },
        Way {
            #[cfg(target_os = "macos")]
            symbols: &["macbook", "pc"],
            icons: &["laptop", "monitor"],
            title: "Mac·Windows",
            note: "설치한 뒤 주소로 연결",
            button: "설치 페이지 열기",
            short: "설치 페이지 열기",
            action: SettingsAction::OpenInstallSite,
        },
        Way {
            #[cfg(target_os = "macos")]
            symbols: &["network"],
            icons: &["server"],
            title: "주소로 연결",
            note: "SSH로 닿는 컴퓨터",
            button: "주소 적기…",
            short: "주소로 연결…",
            action: SettingsAction::AddMachine,
        },
    ]
}

/// 로그인으로 더하는 세 걸음 — (아이콘, 할 일, 설명). 로그인하지 않았거나 관문이 옛 버전이면 없다.
pub(crate) fn steps(roster: &kasa_device::roster::State) -> Option<[(&'static str, &'static str, &'static str); 3]> {
    (roster.phase == kasa_device::roster::Phase::Member).then(|| [
        ("download", "새 기기에 카사텀을 깔아요", "폰, 태블릿, 컴퓨터 모두 같아요"),
        ("settings-account", "같은 계정으로 로그인해요", "주소나 열쇠를 적을 일이 없어요"),
        ("check", "여기서 허락을 눌러요", if roster.required { "누르기 전에는 못 들어와요" } else { "컴퓨터만 물어봐요. 폰은 바로 들어와요" }),
    ])
}

impl View {
    pub(crate) fn title(&self) -> &'static str {
        match self.step {
            Step::Install => "iPhone·iPad에 카사텀 설치",
            Step::Connect => "이 기기에 연결",
        }
    }

    pub(crate) fn note(&self) -> &'static str {
        match self.step {
            Step::Install => "폰 카메라로 QR을 찍으면 설치 화면이 열려요.",
            Step::Connect => "앱에서 같은 KASA 계정으로 로그인하면 이 기기가 보여요. 로그인 없이 붙이려면 이 QR을 찍어요.",
        }
    }

    /// QR 자리에 대신 설 글.
    pub(crate) fn waiting(&self) -> &'static str {
        match self.step {
            Step::Install => "설치 주소를 가져오는 중이에요…",
            Step::Connect if self.closed => "바깥 연결이 꺼져 있어 폰이 이 기기에 닿지 못해요.",
            Step::Connect => "접속 주소를 준비하는 중이에요…",
        }
    }

    /// 왼쪽부터 선 단추 — 마지막이 다음으로 가는 주 단추다.
    pub(crate) fn buttons(&self) -> Vec<(&'static str, Press)> {
        let (back, next) = match self.step {
            Step::Install => (("취소", Press::Close), ("계속", Press::Show(Step::Connect))),
            Step::Connect => (("이전", Press::Show(Step::Install)), ("완료", Press::Close)),
        };
        let mut buttons = vec![back];
        if self.link.is_some() {
            buttons.push(("링크 복사", Press::Copy));
        } else if self.closed {
            buttons.push(("바깥 연결 켜기", Press::Open));
        }
        buttons.push(next);
        buttons
    }
}

impl App {
    pub(crate) fn phone_setup_view(&self) -> Option<View> {
        let step = self.phone_setup?;
        Some(match step {
            Step::Install => View { step, link: self.phone_install.clone(), closed: false },
            Step::Connect => {
                let tunnel = crate::statusbar::tunnel_state(&self.statusbar);
                let link = tunnel.ready.then_some(tunnel.host).flatten().map(|host| crate::statusbar::tunnel_url(&host, "/app"));
                View { step, link, closed: self.statusbar.tunnel_on == Some(false) }
            }
        })
    }

    pub(crate) fn phone_setup_press(&mut self, press: Press) {
        match press {
            Press::Show(Step::Install) => {
                self.phone_setup = Some(Step::Install);
                self.phone_install = None;
                let proxy = self.proxy.clone();
                std::thread::spawn(move || {
                    let _ = proxy.send_event(UserEvent::PhoneInstall(kasa_device::phone_app::install_url_blocking()));
                });
            }
            Press::Show(Step::Connect) => {
                self.phone_setup = Some(Step::Connect);
                // 5초마다 보는 바깥 연결 상태를 기다리지 않고 지금 다시 묻는다.
                self.statusbar.tunnel_checked = None;
            }
            Press::Copy => {
                if let Some(link) = self.phone_setup_view().and_then(|view| view.link) {
                    self.copy_to_clipboard(link, "링크 복사됨");
                }
            }
            Press::Open => self.set_tunnel(true),
            Press::Close => self.phone_setup = None,
        }
        self.chrome_dirty = true;
        self.settings_request_redraw();
    }
}

const CARD_H: f32 = 134.0;

/// 세 칸이 나란히 서고, 폰 쪽을 누르면 같은 묶음 아래에 지금 걸음이 펼쳐진다.
pub(super) fn paint(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    section_title(g, x, *y, TITLE, "");
    *y += 54.0;
    if let Some(steps) = steps(&s.roster) {
        for (icon, title, note) in steps {
            g.queue_icon(icon, x, *y + (ROW_H - 16.0) / 2.0, 16.0, theme::text_dim());
            flat_row(g, x + 28.0, *y, w - 28.0, title, note, w - 28.0);
            *y += ROW_H;
        }
        let mut left = x;
        for Way { short, action, .. } in ways() {
            let width = crate::native_controls::button_width(g, &crate::native_strings::text(short), CTL_H, false);
            button(g, s, hits, (left, *y + 8.0, width, CTL_H), short, Target::Setting(action), false);
            left += width + 8.0;
        }
        *y += CTL_H + 16.0;
    } else {
        paint_ways(g, s, hits, x, y, w);
    }
    paint_step(g, s, hits, x, y, w);
}

fn paint_ways(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    let ways = ways();
    let cell = w / ways.len() as f32;
    for (index, Way { icons, title, note, button: label, action, .. }) in ways.into_iter().enumerate() {
        let left = x + cell * index as f32;
        let middle = left + cell / 2.0;
        let row = icons.len() as f32 * 22.0 + (icons.len() - 1) as f32 * 12.0;
        for (at, icon) in icons.iter().enumerate() {
            g.queue_icon(icon, middle - row / 2.0 + at as f32 * 34.0, *y + 10.0, 22.0, theme::text_dim());
        }
        centered(g, middle, *y + 44.0, title, 12.5, theme::text(), true);
        let note = fit(g, &crate::native_strings::text(note), cell - 12.0, 11.0, false);
        centered(g, middle, *y + 62.0, &note, 11.0, theme::text_dim(), false);
        let width = crate::native_controls::button_width(g, &crate::native_strings::text(label), CTL_H, false);
        button(g, s, hits, (middle - width / 2.0, *y + 88.0, width, CTL_H), label, Target::Setting(action), false);
        if index > 0 {
            g.rect(left, *y + 10.0, 1.0, CARD_H - 26.0, theme::border());
        }
    }
    super::card_row((x, *y, w, CARD_H));
    *y += CARD_H;
}

fn paint_step(g: &mut gpu::GpuRenderer, s: &Snapshot, hits: &mut Vec<Hit>, x: f32, y: &mut f32, w: f32) {
    let Some(view) = s.phone_setup.as_ref() else { return };
    const QR: f32 = 168.0;
    let middle = x + w / 2.0;
    centered(g, middle, *y + 6.0, view.title(), 13.0, theme::text(), true);
    *y += 30.0;
    for line in wrap_words(g, view.note(), w - 40.0, 11.0) {
        centered(g, middle, *y, &line, 11.0, theme::text_dim(), false);
        *y += 17.0;
    }
    *y += 10.0;
    match view.link.as_deref() {
        Some(link) => {
            crate::statusbar::paint_mobile_qr(g, link, (middle - QR / 2.0, *y, QR, QR));
            *y += QR + 14.0;
        }
        None => {
            centered(g, middle, *y + 8.0, view.waiting(), 11.0, theme::text_dim(), false);
            *y += 40.0;
        }
    }
    let buttons = view.buttons();
    let last = buttons.len() - 1;
    let items: Vec<_> = buttons.into_iter().enumerate()
        .map(|(at, (label, press))| (label, Target::Setting(SettingsAction::PhoneSetup(press)), at == last))
        .collect();
    let width = items.iter().map(|(label, _, primary)| crate::native_controls::button_width(g, &crate::native_strings::text(label), CTL_H, *primary)).sum::<f32>()
        + 8.0 * last as f32;
    *y += button_row(g, s, hits, (middle - width / 2.0, *y, width + 1.0, CTL_H), &items, crate::native_layout::Align::Start) + 12.0;
}

fn centered(g: &mut gpu::GpuRenderer, middle: f32, y: f32, value: &str, size: f32, color: [u8; 4], bold: bool) {
    let shown = crate::native_strings::text(value);
    let width = g.measure_chrome_text(&shown, size, bold);
    draw_text(g, middle - width / 2.0, y, value, size, color, bold);
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_last_button_leads_on_and_copy_needs_an_address() {
        let labels = |view: &View| view.buttons().into_iter().map(|(label, _)| label).collect::<Vec<_>>();
        let mut view = View { step: Step::Install, link: None, closed: false };
        assert_eq!(labels(&view), ["취소", "계속"]);
        view.link = Some("https://gate.test/".into());
        assert_eq!(labels(&view), ["취소", "링크 복사", "계속"]);
        assert_eq!(view.buttons().last().unwrap().1, Press::Show(Step::Connect));
        view.step = Step::Connect;
        assert_eq!(labels(&view), ["이전", "링크 복사", "완료"]);
        assert_eq!(labels(&View { step: Step::Connect, link: None, closed: true }), ["이전", "바깥 연결 켜기", "완료"]);
    }
}
