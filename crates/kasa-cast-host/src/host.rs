//! 보내는 쪽 — SCK 로 뜬 장을 VT 로 압축해 `kasa_cast` 의 흐름에 넘긴다.

use std::sync::atomic::{AtomicBool, AtomicU32, AtomicU64, Ordering};
use std::sync::{Arc, Mutex};
use std::thread::JoinHandle;
use std::time::{Duration, Instant};

use kasa_cast::mirror::Denied;
use kasa_cast::{Capture, Config, Frame, Session};
use objc2_core_foundation::CFRetained;
use objc2_core_video::{kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange, CVPixelBuffer};
use serde_json::{json, Value};

use super::capture;
use super::codec::{Codec, Encoder, EncoderConfig, FrameMeta};
use super::scroll_probe::Scroller;

pub(crate) struct Host;

struct Pixels(CFRetained<CVPixelBuffer>);
// SCK·VT 버퍼는 IOSurface 라 스레드를 건너도 된다 — 쓰는 쪽은 이 모듈뿐이고 읽기만 한다.
unsafe impl Send for Pixels {}
unsafe impl Sync for Pixels {}

struct Shared {
    encoder: Mutex<Option<Encoder>>,
    force_key: AtomicBool,
    seq: AtomicU32,
    cap_id: AtomicU64,
    /// 마지막으로 그려진 장 — 멈춘 뒤 다듬기와 키프레임 청에 다시 보낸다.
    last: Mutex<Option<(Pixels, u64, f64)>>,
    refine: u32,
    refine_left: AtomicU32,
    last_encode: Mutex<Instant>,
    /// 보내는 길이 비었나(`Session::set_gate`) — 닫힌 동안 뜬 장은 `last` 로만 쥐고 `held` 를 세운다.
    open: AtomicBool,
    held: AtomicBool,
    stop: AtomicBool,
    /// 검증 리그의 움직이는 화면 — 켜져 있으면 SCK 장은 밑그림으로만 쓴다.
    scroll_mode: bool,
    scroll: Mutex<Option<Scroller>>,
    base: Mutex<Option<Pixels>>,
}

impl Shared {
    fn submit(&self, px: &CVPixelBuffer, cap_id: u64, t_cap: f64) {
        let guard = self.encoder.lock().unwrap_or_else(|e| e.into_inner());
        let Some(enc) = guard.as_ref() else { return };
        let seq = self.seq.fetch_add(1, Ordering::Relaxed) + 1;
        let force = self.force_key.swap(false, Ordering::Relaxed);
        enc.encode(px, FrameMeta { seq, cap_id, t_cap }, force, crate::host_now());
        *self.last_encode.lock().unwrap_or_else(|e| e.into_inner()) = Instant::now();
    }

    fn resubmit_last(&self) {
        let last = self.last.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|(px, id, t)| (Pixels(px.0.clone()), *id, *t));
        if let Some((px, cap_id, t_cap)) = last {
            self.submit(&px.0, cap_id, t_cap);
        }
    }

    /// 막 뜬 마지막 장 — 문이 열려 있으면 압축하고, 닫혀 있으면 열릴 때 압축하게 쥔다.
    fn offer_last(&self) {
        if !self.open.load(Ordering::Acquire) {
            self.held.store(true, Ordering::Release);
            // 그 사이 열렸으면 연 쪽은 이 장을 못 봤다 — 여기서 보낸다.
            if !self.open.load(Ordering::Acquire) || !self.held.swap(false, Ordering::AcqRel) {
                return;
            }
        }
        self.resubmit_last();
    }

    fn set_gate(&self, open: bool) {
        self.open.store(open, Ordering::Release);
        if open && self.held.swap(false, Ordering::AcqRel) {
            self.resubmit_last();
        }
    }
}

struct HostSession {
    shared: Arc<Shared>,
    capture: Option<capture::Capture>,
    ticker: Option<JoinHandle<()>>,
    info: Value,
    display: u32,
}

impl Session for HostSession {
    fn keyframe(&self) {
        self.shared.force_key.store(true, Ordering::Relaxed);
        // 멈춘 화면이면 SCK 가 새 장을 안 줘 키프레임이 안 나간다 — 마지막 장을 한 번 더 보낸다.
        self.shared.refine_left.fetch_max(1, Ordering::Relaxed);
    }

    fn info(&self) -> Value {
        self.info.clone()
    }

    fn display(&self) -> u32 {
        self.display
    }

    fn set_cursor_hidden(&self, hidden: bool) {
        if let Some(c) = &self.capture {
            c.show_cursor(!hidden);
        }
    }

    fn set_bitrate(&self, bps: u32) {
        if let Some(e) = self.shared.encoder.lock().unwrap_or_else(|e| e.into_inner()).as_ref() {
            e.set_bitrate(i64::from(bps));
        }
    }

    fn set_gate(&self, open: bool) {
        self.shared.set_gate(open);
    }
}

impl Drop for HostSession {
    fn drop(&mut self) {
        self.shared.stop.store(true, Ordering::Relaxed);
        if let Some(t) = self.ticker.take() {
            let _ = t.join();
        }
        drop(self.capture.take());
        *self.shared.encoder.lock().unwrap_or_else(|e| e.into_inner()) = None;
    }
}

fn keep_awake() {
    crate::jpeg::keep_awake();
}

fn permitted() -> bool {
    extern "C" {
        fn CGPreflightScreenCaptureAccess() -> bool;
    }
    unsafe { CGPreflightScreenCaptureAccess() }
}

impl Capture for Host {
    fn start(&self, config: &Config, out: Box<dyn Fn(Frame) + Send + Sync>) -> Result<Box<dyn Session>, Denied> {
        // 권한 없이도 SCK 는 배경화면뿐인 거짓 화면을 줄 수 있다 — 먼저 가른다.
        if !permitted() {
            return Err(Denied::Permission);
        }
        keep_awake();
        let shared = Arc::new(Shared {
            encoder: Mutex::new(None),
            force_key: AtomicBool::new(true),
            seq: AtomicU32::new(0),
            cap_id: AtomicU64::new(0),
            last: Mutex::new(None),
            refine: config.refine,
            // 첫 장은 화면이 멈춰 있어도 한 번은 보낸다.
            refine_left: AtomicU32::new(config.refine.max(1)),
            last_encode: Mutex::new(Instant::now()),
            open: AtomicBool::new(true),
            held: AtomicBool::new(false),
            stop: AtomicBool::new(false),
            scroll_mode: Scroller::wanted(),
            scroll: Mutex::new(None),
            base: Mutex::new(None),
        });
        let sink = shared.clone();
        let cap = capture::Capture::start(
            config.fps,
            kCVPixelFormatType_420YpCbCr8BiPlanarVideoRange,
            f64::from(config.scale),
            (config.max_w, config.max_h),
            config.display,
            move |f| {
                if sink.scroll_mode {
                    *sink.base.lock().unwrap_or_else(|e| e.into_inner()) = Some(Pixels(f.pixels));
                    return;
                }
                let cap_id = sink.cap_id.fetch_add(1, Ordering::Relaxed) + 1;
                *sink.last.lock().unwrap_or_else(|e| e.into_inner()) = Some((Pixels(f.pixels), cap_id, f.t_cap));
                sink.refine_left.store(sink.refine, Ordering::Relaxed);
                sink.offer_last();
            },
        )
        .map_err(|e| {
            eprintln!("[screen-stream] 화면 뜨기를 못 열었다: {e:#}");
            Denied::Unavailable
        })?;
        let (width, height) = (cap.width as u32, cap.height as u32);
        if shared.scroll_mode {
            *shared.scroll.lock().unwrap_or_else(|e| e.into_inner()) = Scroller::from_env(cap.width, cap.height);
        }
        let enc_cfg = EncoderConfig { codec: Codec::named(&config.codec), width: cap.width, height: cap.height, bitrate: i64::from(config.bitrate), fps: config.fps };
        let encoder = Encoder::new(&enc_cfg, move |e| {
            out(Frame {
                seq: e.seq,
                cap_id: e.cap_id,
                key: e.key,
                t_cap: e.t_cap,
                t_enc: e.t_enc,
                width,
                height,
                param_sets: e.param_sets,
                data: e.data,
            })
        })
        .map_err(|e| {
            eprintln!("[screen-stream] 압축기를 못 열었다: {e:#}");
            Denied::Unavailable
        })?;
        // 검증 리그는 Windows 인 척할 수 있다 — 맥에서 Windows 를 조작할 때의 키 보내기를 맥 둘로 잰다.
        let os = crate::verification_run().then(|| std::env::var("KASATERM_TEST_SCREEN_OS").ok()).flatten();
        let info = json!({
            "os": os.as_deref().unwrap_or("macos"), "display": cap.display, "displays": crate::displays_json(),
            "width": width, "height": height, "codec": config.codec, "fps": config.fps,
            "bitrate": config.bitrate, "refine": config.refine, "rejected": encoder.rejected,
        });
        *shared.encoder.lock().unwrap_or_else(|e| e.into_inner()) = Some(encoder);
        let ticker = std::thread::Builder::new()
            .name("screen-stream-refine".into())
            .spawn({
                let shared = shared.clone();
                let fps = config.fps.max(1);
                move || refine_loop(&shared, fps)
            })
            .ok();
        let display = cap.display;
        Ok(Box::new(HostSession { shared, capture: Some(cap), ticker, info, display }))
    }

    fn request_permission(&self) {
        crate::jpeg::request_permission();
    }

    fn input(&self, display: u32, input: &kasa_cast::mirror::Input) -> Result<(), Denied> {
        // 검증 리그는 사람 화면에 누름·키를 넣지 않고 받은 조작만 적는다 — 넣는 길은 화면 거울의 `screen_input` 그대로다.
        if let Some(path) = crate::verification_run().then(|| std::env::var_os("KASATERM_TEST_SCREEN_INPUT_LOG")).flatten() {
            use std::io::Write as _;
            let mut f = std::fs::OpenOptions::new().create(true).append(true).open(path).map_err(|_| Denied::Unavailable)?;
            let _ = writeln!(f, "{display} {input:?}");
            return Ok(());
        }
        crate::input::put(display, input)
    }

    fn request_input_permission(&self) {
        crate::input::request_permission();
    }

    fn now(&self) -> f64 {
        crate::host_now()
    }
}

/// 화면이 멈춰 SCK 가 장을 안 줄 때 마지막 장을 `refine` 번 더 압축한다. 율 제어가 남는 비트로 품질을 올려 움직일 때
/// 무른 장이 0.5초 안에 멈춘 화면 기준선(PSNR 52dB)까지 돌아온다(S0). 계속 보내면 새 장이 앞 장 압축을 기다려
/// 지연이 늘어 거기서 멈춘다. 보는 사람이 있는 동안 화면이 잠들지 않게도 한다.
fn refine_loop(shared: &Shared, fps: u32) {
    let period = Duration::from_secs_f64(1.0 / f64::from(fps));
    let mut awake_at = Instant::now();
    let mut due = Instant::now();
    while !shared.stop.load(Ordering::Relaxed) {
        if shared.scroll_mode {
            due += period;
            match due.checked_duration_since(Instant::now()) {
                Some(wait) => std::thread::sleep(wait),
                None => due = Instant::now(),
            }
            let base = shared.base.lock().unwrap_or_else(|e| e.into_inner()).as_ref().map(|b| Pixels(b.0.clone()));
            let next = base.and_then(|b| shared.scroll.lock().unwrap_or_else(|e| e.into_inner()).as_mut()?.next(&b.0));
            if let Some(px) = next.filter(|_| shared.open.load(Ordering::Acquire)) {
                let cap_id = shared.cap_id.fetch_add(1, Ordering::Relaxed) + 1;
                shared.submit(&px, cap_id, crate::host_now());
            }
            continue;
        }
        std::thread::sleep(period / 2);
        if awake_at.elapsed() >= Duration::from_secs(20) {
            keep_awake();
            awake_at = Instant::now();
        }
        let idle = shared.last_encode.lock().unwrap_or_else(|e| e.into_inner()).elapsed() >= period;
        if idle && shared.open.load(Ordering::Acquire) && shared.refine_left.load(Ordering::Relaxed) > 0 {
            shared.refine_left.fetch_sub(1, Ordering::Relaxed);
            shared.resubmit_last();
        }
    }
}
