//! 세션의 탄생과 죽음 — 로컬 셸 띄우기(`start`)·원격 PTY 의 로컬 파서(`start_external`)·
//! 산 채로 넘겨받기(`adopt`)·명시적 닫기·Drop 의 자식 거두기.

use super::*;
use super::inline::INLINE_IMAGE_SLOTS;
#[cfg(unix)]
use super::process::process_table_raw;
use super::reader::spawn_reader_thread;
use super::viewport::pty_size;
use super::vt::make_term;
#[cfg(test)]
use super::test_support::{ext_session, test_posix_shell, wait_text};

/// 외부 소스(WebSocket 클라이언트 등)가 `start_external` 세션에 밀어 넣는 이벤트.
///
/// 순서가 곧 정합성이다 — SetSize 를 별도 경로로 보내면 「옛 바이트를 새 크기로
/// 파싱」하는 찢어진 프레임이 생긴다. 한 채널에 순서대로 실으면 reader 루프의
/// 기존 「read 직후 크기 재확인」이 그대로 순서를 보장한다.
pub enum ExtEvent {
    /// New connection epoch, applied only after a whole following Bytes frame.
    Generation(u64),
    /// 원격 PTY 가 뱉은 raw 바이트. 파서로 직행한다.
    Bytes(Vec<u8>),
    /// 원격 격자 크기 변경 — 다음 Bytes 를 파싱하기 전에 적용된다.
    SetSize(u16, u16),
    /// 원격 세션이 정말로 끝났다(연결 유실이 아니라). reader 가 eof 센티널을
    /// 발행해 GUI 가 pane 을 걷는다.
    Eof,
}

/// `start_external` 에 넘기는 전송 계층 — 만드는 쪽(WS 클라이언트)이 이 셋을 쥔다.
pub struct ExternalIo {
    /// 수신 이벤트 스트림. Sender 쪽이 다 사라지면 Eof 와 같다.
    pub events: Receiver<ExtEvent>,
    /// 키 입력(send_bytes)·paste 가 나가는 길.
    pub writer: Box<dyn Write + Send>,
    /// GUI 쪽 resize 요청을 원격에 알리는 콜백(제어 메시지 전송).
    pub on_resize: Arc<dyn Fn(u16, u16) + Send + Sync>,
}

/// `start_held` 에 넘기는 셸의 정체 — PTY 는 같은 기계의 다른 프로세스가 쥐고 있다.
pub struct HeldProcess {
    pub shell_pid: Option<u32>,
    /// 셸의 tty 짧은 이름(`ttys004`). 칸 tty 로 프로세스를 가르는 판정이 쓴다.
    pub tty: Option<String>,
    /// 사람이 칸을 닫을 때(`terminate_local`) 쥐는 프로세스에 셸을 끝내 달라고 하는 길.
    pub on_close: Arc<dyn Fn() + Send + Sync>,
    /// 셸 환경의 OSC 7577 토큰. 같은 바이트를 보는 앱 쪽 사본도 보고를 검증해, 쥐는 프로세스가 죽어도
    /// 앱이 다시 켤 명령을 안다.
    pub resume_token: Option<String>,
}

/// `adopt_live` 에 넘기는 넘겨준 쪽의 상태.
#[cfg(unix)]
#[derive(Default)]
pub struct Adoption {
    pub child_pid: Option<u32>,
    /// 셸의 tty 짧은 이름. 에이전트 감지·OSC 7577 주인 검사가 쓴다.
    pub tty: Option<String>,
    /// 넘겨준 쪽 화면을 다시 세우는 VT 바이트(`sized_snapshot_bytes`). 프롬프트 표식(OSC 133 B)도 함께 온다.
    pub screen: Vec<u8>,
    /// 칸 셸이 환경에 쥔 OSC 7577 토큰. 같은 토큰이어야 셸 안 프로그램의 보고를 계속 받는다.
    pub resume_token: Option<String>,
}

/// ExtEvent 채널을 `Read` 로 감싼다 — `spawn_reader_thread` 의 입력이
/// `Box<dyn Read + Send>` 라서, 이 어댑터 하나로 파서·tap·스냅샷 배관 전부를
/// 로컬 PTY 와 공유한다.
struct ExtReader {
    generation: u64,
    parsed_generation: Arc<std::sync::atomic::AtomicU64>,
    events: Receiver<ExtEvent>,
    /// 세션의 공유 크기 — SetSize 이벤트를 여기 반영하면 reader 루프의
    /// 「read 직후 크기 재확인」이 다음 파싱 전에 Term 을 맞춘다.
    size: Arc<Mutex<(u16, u16)>>,
    /// 64KB read 버퍼보다 큰 프레임의 남은 조각.
    pending: Vec<u8>,
    /// 바이트를 이어 붙이다 만난 다른 이벤트 — 붙인 바이트를 다 파싱한 뒤 다음 read 가 처리한다.
    deferred: Option<ExtEvent>,
}

/// 셸 설정을 실행 파일과 옵션으로 가른다. 빈칸이 든 경로(`C:\Program Files\…`)가 실제로 있으면 통째로 경로다. 따옴표로
/// 묶을 수 있고, 역슬래시는 Windows 경로라 풀지 않는다.
pub fn split_shell(shell: &str) -> (String, Vec<String>) {
    let shell = shell.trim();
    if !shell.contains(char::is_whitespace) || std::path::Path::new(shell).is_file() {
        return (shell.to_string(), Vec::new());
    }
    let (mut words, mut word, mut quote, mut open) = (Vec::new(), String::new(), None, false);
    for c in shell.chars() {
        match quote {
            Some(q) if c == q => quote = None,
            Some(_) => word.push(c),
            None if c == '"' || c == '\'' => (quote, open) = (Some(c), true),
            None if c.is_whitespace() => {
                if open || !word.is_empty() {
                    words.push(std::mem::take(&mut word));
                }
                open = false;
            }
            None => word.push(c),
        }
    }
    if open || !word.is_empty() {
        words.push(word);
    }
    if words.is_empty() { (shell.to_string(), Vec::new()) } else { (words.remove(0), words) }
}

impl Read for ExtReader {
    fn read(&mut self, buf: &mut [u8]) -> std::io::Result<usize> {
        loop {
            if !self.pending.is_empty() {
                let n = self.pending.len().min(buf.len());
                buf[..n].copy_from_slice(&self.pending[..n]);
                self.pending.drain(..n);
                if self.pending.is_empty() {
                    self.parsed_generation.store(self.generation, std::sync::atomic::Ordering::Release);
                }
                return Ok(n);
            }
            let event = match self.deferred.take() {
                Some(event) => Ok(event),
                None => self.events.recv(),
            };
            match event {
                Ok(ExtEvent::Generation(generation)) => self.generation = generation,
                Ok(ExtEvent::Bytes(b)) => {
                    if b.is_empty() {
                        continue;
                    }
                    self.pending = b;
                    // 밀려 있는 바이트를 PTY read 처럼 한 번에 넘긴다. 보내는 쪽이 잘게 쪼개 보내면 조각마다
                    // 파싱·화면 프레임을 지어, 같은 출력에 직접 쥔 칸보다 몇 배 일했다(출력 28MB 를 5만 번에 나눠 받았다).
                    // 크기·세대 이벤트에서 멈춰야 그 앞 바이트가 옛 크기·옛 세대로 파싱된다.
                    while self.pending.len() < buf.len() {
                        match self.events.try_recv() {
                            Ok(ExtEvent::Bytes(more)) => self.pending.extend_from_slice(&more),
                            Ok(other) => {
                                self.deferred = Some(other);
                                break;
                            }
                            Err(_) => break,
                        }
                    }
                }
                Ok(ExtEvent::SetSize(c, r)) => {
                    // resize() 와 같은 하한 — alacritty MIN_COLUMNS 밑은 밟지 않는다.
                    *self.size.lock().unwrap() = (c.max(2), r.max(1));
                }
                // 채널 단절 = 만든 쪽(WS 클라이언트)이 접었다 — 세션 종료와 같다.
                Ok(ExtEvent::Eof) | Err(_) => return Ok(0),
            }
        }
    }
}

/// 세 생성자(`start`·`start_external`·`adopt`)가 함께 쓰는 배관의 앞 절반 — 쓰기 길·크기·파서.
/// 셸의 첫 출력보다 먼저 파서에 줄을 먹여야(`seed`) 해서, 읽기 스레드를 띄우는 `launch` 와 갈라 둔다.
/// 생성자마다 다른 것은 바이트가 오가는 길(`Launch`)뿐이라, 필드 조립은 `launch` 한 곳에만 있다.
struct Wiring {
    size: Arc<Mutex<(u16, u16)>>,
    writer: Arc<Mutex<Box<dyn Write + Send>>>,
    title_handle: Arc<Mutex<Option<String>>>,
    responder: PtyEventForwarder,
    term: Arc<Mutex<Term<PtyEventForwarder>>>,
    prompt_at: Arc<Mutex<Option<(i64, u16)>>>,
}

/// 생성자마다 다른 것 — 바이트가 오가는 길과 셸의 정체.
struct Launch {
    reader: Box<dyn Read + Send>,
    /// poll 기반 정지에 쓸 master fd(핸드오프). 채널로 읽는 원격 미러는 없다.
    poll_fd: Option<i32>,
    /// 원격 미러만 — 연결 세대가 파싱까지 끝났음을 알린다(`ExtReader`).
    parsed_generation: Option<Arc<std::sync::atomic::AtomicU64>>,
    io: SessionIo,
    shell_pid: Option<u32>,
    tty_short: Option<String>,
    resume: Option<Arc<super::resume::Inbox>>,
}

impl Wiring {
    /// `respond` 는 자동 응답(DSR·OSC 색 질의 등)을 이쪽이 하는가 — 원격 미러는 원격 Term 이 이미 답한다.
    fn new(opts: &PtyOptions, writer: Box<dyn Write + Send>, respond: bool) -> Self {
        Self::with_size(opts, Arc::new(Mutex::new((opts.cols, opts.rows))), writer, respond)
    }

    /// 읽기 쪽이 크기를 먼저 알아야 할 때(`ExtReader` 의 크기 이벤트) 그 크기를 함께 쓴다.
    fn with_size(opts: &PtyOptions, size: Arc<Mutex<(u16, u16)>>, writer: Box<dyn Write + Send>, respond: bool) -> Self {
        let writer: Arc<Mutex<Box<dyn Write + Send>>> = Arc::new(Mutex::new(writer));
        let title_handle = Arc::new(Mutex::new(None));
        let listener = PtyEventForwarder {
            writer: Arc::clone(&writer),
            size: Arc::clone(&size),
            last_title: Arc::clone(&title_handle),
            respond,
            clipboard_read: respond.then(|| Arc::new(crate::host::ClipboardRead::new(opts.pane_id.clone()))),
        };
        let responder = listener.clone();
        let term = Arc::new(Mutex::new(make_term(opts.cols, opts.rows, listener)));
        Self { size, writer, title_handle, responder, term, prompt_at: Arc::default() }
    }

    /// 텍스트 줄을 셸의 첫 출력보다 먼저 파서에 먹인다 — 프로그램 출력처럼(v1: 색·속성 없는 글).
    fn seed(&self, lines: &[String]) {
        if lines.is_empty() {
            return;
        }
        let mut proc: Processor<StdSyncHandler> = Processor::new();
        let mut t = self.term.lock().unwrap();
        for line in lines {
            proc.advance(&mut *t, line.as_bytes());
            proc.advance(&mut *t, b"\r\n");
        }
    }

    /// 넘겨받은 화면(VT 바이트)을 셸의 다음 출력보다 먼저 먹인다. 파서는 OSC 133 을 버리므로 B 표식 자리의
    /// 커서를 따로 남긴다 — 읽기 스레드가 표식을 볼 때와 같은 자리다.
    #[cfg(unix)]
    fn seed_bytes(&self, bytes: &[u8]) {
        let mut proc: Processor<StdSyncHandler> = Processor::new();
        let mut t = self.term.lock().unwrap();
        let mut from = 0;
        for at in super::reader::PromptMark::default().feed(bytes) {
            proc.advance(&mut *t, &bytes[from..at]);
            from = at;
            let point = t.grid().cursor.point;
            *self.prompt_at.lock().unwrap() = Some((t.grid().history_size() as i64 + point.line.0 as i64, point.column.0 as u16));
        }
        proc.advance(&mut *t, &bytes[from..]);
    }

    /// Spin up the VT processor loop. Owns the Term, drains the
    /// reader, and emits a ScreenUpdate after each batch. Bounded
    /// channel + drop-on-full keeps us from buffering frames the
    /// renderer is too slow to consume.
    fn launch(self, opts: &PtyOptions, l: Launch) -> PtySession {
        let (tx, rx) = bounded::<ScreenUpdate>(256);
        let blocks: Arc<Mutex<VecDeque<CommandBlock>>> = Arc::new(Mutex::new(VecDeque::new()));
        let block_rev = Arc::new(std::sync::atomic::AtomicU64::new(0));
        // 세션마다 다른 자리에서 센다 — 같은 칸 번호로 다시 붙은 새 세션이 옛 세션의 번호와 겹쳐 옛 투영을 받지 않게.
        static NEXT_BASE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
        let base = NEXT_BASE.fetch_add(1 << 40, std::sync::atomic::Ordering::Relaxed);
        let content_rev = Arc::new(std::sync::atomic::AtomicU64::new(base));
        static NEXT_INSTANCE: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);
        let instance = NEXT_INSTANCE.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
        let events = crate::events::Source::new(&opts.pane_id, instance);
        let cwd_handle: Arc<Mutex<Option<std::path::PathBuf>>> = Arc::new(Mutex::new(None));
        let byte_taps: ByteTaps = Arc::new(Mutex::new(Vec::new()));
        let screen_taps: Arc<Mutex<Vec<TapSender<ScreenUpdate>>>> = Arc::new(Mutex::new(Vec::new()));
        let inline_imgs: Arc<Mutex<InlineImgs>> = Arc::new(Mutex::new(InlineImgs::default()));
        let scheme_reports = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let program_status = Arc::new(Mutex::new(ProgramStatus::default()));
        let shell_editor = Arc::new(super::shell_editor::ShellEditor::default());
        let reader_stop = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let output_closed = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let output_beats: Arc<Mutex<VecDeque<Instant>>> = Arc::new(Mutex::new(VecDeque::new()));
        let frames = Arc::new(std::sync::atomic::AtomicBool::new(true));
        let clipboard_read = self.responder.clipboard_read.clone();
        let reader_thread = spawn_reader_thread(
            l.reader,
            Arc::clone(&reader_stop),
            Arc::clone(&output_closed),
            l.poll_fd,
            tx.clone(),
            opts.cols,
            opts.rows,
            self.size.clone(),
            opts.pane_id.clone(),
            Arc::clone(&self.title_handle),
            Arc::clone(&self.term),
            Arc::clone(&blocks),
            Arc::clone(&block_rev),
            Arc::clone(&content_rev),
            Arc::clone(&cwd_handle),
            Arc::clone(&byte_taps),
            Arc::clone(&screen_taps),
            Arc::clone(&frames),
            Arc::clone(&inline_imgs),
            self.responder,
            Arc::clone(&scheme_reports),
            Arc::clone(&program_status),
            Arc::clone(&shell_editor),
            Arc::clone(&output_beats),
            l.parsed_generation,
            l.resume.clone(),
            events.clone(),
            Arc::clone(&self.prompt_at),
        );
        #[cfg(windows)]
        if let (SessionIo::Local { .. }, Some(pid)) = (&l.io, l.shell_pid) {
            watch_shell_exit(pid, events, tx.clone(), Arc::clone(&screen_taps), Arc::clone(&byte_taps), Arc::clone(&output_closed));
        }
        let launch_shell = if matches!(&l.io, SessionIo::External { .. }) { None } else { opts.shell.as_deref().map(|shell| split_shell(shell).0) };
        PtySession {
            screens: rx,
            io: l.io,
            writer: self.writer,
            size: self.size,
            viewport_sizes: Mutex::new(ViewportSizes::new(opts.cols, opts.rows)),
            _reader_thread: reader_thread,
            shell_pid: l.shell_pid,
            launch_shell,
            proc_cache: Arc::new(Mutex::new((
                Instant::now() - std::time::Duration::from_secs(1),
                None,
            ))),
            program_seen: Mutex::default(),
            agents_cache: Arc::default(),
            term: self.term,
            screens_tx: tx,
            byte_taps,
            screen_taps,
            frames,
            title_handle: self.title_handle,
            clipboard_read,
            pane_id: opts.pane_id.clone(),
            instance,
            tty_short: l.tty_short,
            blocks,
            block_rev,
            content_rev,
            cwd_handle,
            inline_imgs,
            scheme_reports,
            program_status,
            shell_editor,
            reader_stop,
            output_closed,
            kill_disarmed: std::sync::atomic::AtomicBool::new(false),
            input_closed: std::sync::atomic::AtomicBool::new(false),
            input_revision: std::sync::atomic::AtomicU64::new(0),
            input_draft: std::sync::atomic::AtomicBool::new(true),
            draft_marked_at: Mutex::new(None),
            input_hold: Mutex::new(None),
            last_submit: Mutex::new(None),
            born: Instant::now(),
            output_beats,
            last_input: Mutex::new(None),
            last_key: Mutex::new(None),
            resume: l.resume,
            prompt_at: self.prompt_at,
        }
    }
}

impl PtySession {
    pub fn start(opts: PtyOptions) -> Result<Self> {
        let host = crate::host::host_policy();
        #[cfg(windows)]
        let pty_system: Box<dyn portable_pty::PtySystem + Send> =
            if host.shared_input { Box::new(crate::conpty::SharedConPty) } else { native_pty_system() };
        #[cfg(not(windows))]
        let pty_system = native_pty_system();
        let pair = pty_system
            .openpty(pty_size(opts.cols, opts.rows))
            .context("openpty")?;
        // Default to the user's login shell. CommandBuilder picks up
        // $SHELL fallback on its own when we don't override; pass `-il`
        // when we know we're handing off to zsh / bash so .zshrc /
        // .bashrc gets sourced (matches what tmux-bridge does inside
        // its `new-session -d 'exec $SHELL -il'`).
        // `-il` (login + interactive) is a bash/zsh/sh-ism that sources
        // rc files. PowerShell / cmd / wsl reject unknown flags ("Invalid
        // argument '-il'"), so only hand it to POSIX-style shells, matched
        // by executable stem (drops the `.exe` on Windows).
        let shell = opts.shell.as_deref().map(split_shell);
        let stem = shell
            .as_ref()
            .and_then(|(program, _)| std::path::Path::new(program).file_stem())
            .and_then(|s| s.to_str())
            .unwrap_or("")
            .to_ascii_lowercase();
        let mut cmd = if let Some((program, args)) = &shell {
            let mut c = CommandBuilder::new(program);
            // 사람이 옵션을 적었으면 그대로 띄운다 — 우리 것을 섞으면 `-f` 같은 뜻이 뒤집힌다.
            if !args.is_empty() {
                c.args(args);
            } else if matches!(stem.as_str(), "bash" | "zsh" | "sh" | "dash" | "ksh") {
                c.arg("-il");
            } else if matches!(stem.as_str(), "pwsh" | "powershell") {
                // PowerShell freezes the OS-level process cwd at launch (`cd`
                // only moves its internal $PWD), so the breadcrumb can't read it
                // off the process. Inject a prompt wrapper that emits
                // OSC 9;9;<path> every line; the reader sniffs it (scan_osc_cwd)
                // and the header follows `cd`. -Command runs after the user
                // profile loads, so $function:prompt captures the profile's
                // prompt and we chain it rather than clobber it.
                c.arg("-NoExit");
                c.arg("-Command");
                c.arg(PWSH_CWD_SHIM);
            }
            c
        } else {
            // Use the default shell from $SHELL.
            CommandBuilder::new_default_prog()
        };
        // 없는 폴더를 주면 셸 자체가 안 뜬다 — 다른 기계의 경로를 그대로 들고 온
        // 원격 pane(`mini`), 지워진 폴더의 세션 복원이 그렇다. 홈으로 떨어뜨린다
        // (2026-09-06 「mini 를 치면 경로 없어도 홈으로 이동하게라도」).
        if let Some(cwd) = opts.cwd.as_deref() {
            if std::path::Path::new(cwd).is_dir() {
                cmd.cwd(cwd);
            } else if let Some(home) = home_dir() {
                cmd.cwd(home);
            }
        }
        // Terminal-identity env. portable-pty's CommandBuilder inherits
        // the parent process env, so if we were launched from iTerm /
        // Ghostty / Terminal.app, child TUIs (Claude Code, vim, etc)
        // see `TERM_PROGRAM=iTerm.app` and treat us as that host —
        // sending iTerm-only escapes that our alacritty parser would
        // either ignore or render as garbage. Force a consistent
        // identity and scrub the iTerm-specific leftovers so the
        // detection settles on kasaterm regardless of who launched us.
        // The truecolor decision in claude code's chalk supports-color is
        // gated on `COLORTERM === "truecolor"`. Once we stopped propagating
        // TMUX into the child env (chalk treats it as "wrapped, no
        // passthrough" and falls back to 256), COLORTERM alone is enough
        // to drive truecolor — ghostty masquerade (TERM=xterm-ghostty,
        // TERM_PROGRAM=ghostty, GHOSTTY_BIN_DIR, TERMINFO) is no longer
        // needed for colour matching. Identifying as our real selves
        // keeps the env simple and avoids breaking on ghostty-less
        // machines that don't have the bundle paths above.
        cmd.env("TERM", "xterm-256color");
        match &host.term_program {
            Some((name, version)) => {
                cmd.env("TERM_PROGRAM", name);
                cmd.env("TERM_PROGRAM_VERSION", version);
            }
            None => {
                cmd.env_remove("TERM_PROGRAM");
                cmd.env_remove("TERM_PROGRAM_VERSION");
            }
        }
        cmd.env("COLORTERM", "truecolor");
        // 그림을 장수 단위로 관리하는 TUI(kasaslk)가 이 값을 읽고 그 안에서만
        // 쓴다. 안 주면 옛 한도 16 으로 보고 줄여 그린다.
        cmd.env("KASATERM_INLINE_IMAGE_SLOTS", INLINE_IMAGE_SLOTS.to_string());
        // Claude Code 는 kitty 그림을 XTVERSION 이름이 kitty·ghostty 일 때만 쓴다
        // (2.1.287: 이름 허용 목록 + `a=q` 응답). 이름을 꾸미면 다른 판정까지 남의
        // 터미널 것으로 갈려(예전 ghostty 위장을 걷은 까닭, 위 TERM 주석) 이 값 —
        // Claude Code 가 모르는 터미널을 위해 둔 공식 스위치 — 로 지원을 알린다.
        // kitty 프로토콜을 아는 다른 앱은 `a=q` 질의에 정직하게 답해 알린다.
        // Windows 시스템 ConPTY 는 APC 를 걸러 내 그림이 못 온다 — 앱이 동봉 OpenConsole 을 실었을 때만 켠다.
        // `KASATERM_KITTY_IMAGES` 는 칸 안 imgopen 이 같은 판정을 읽는 값이다. 0 도 늘 적는다 — 안 적으면
        // 동봉 버전 칸에서 띄운 다른 카사텀(리그)의 시스템 ConPTY 칸이 바깥 칸의 1 을 물려받는다.
        let kitty = cfg!(unix) || crate::bundled_conpty_loaded();
        cmd.env("KASATERM_KITTY_IMAGES", if kitty { "1" } else { "0" });
        if kitty {
            cmd.env("CLAUDE_CODE_FORCE_TERMINAL_IMAGES", "1");
        } else {
            cmd.env_remove("CLAUDE_CODE_FORCE_TERMINAL_IMAGES");
        }
        // claude 의 렌더러(classic·fullscreen)는 여기서 정하지 않는다 — 사람이 claude 의
        // `/tui` 로 고른다. 08-30~09-28 사이 이 자리에서 강제를 다섯 번 뒤집었다. 마지막
        // 이유는 classic 이 `/config` 같은 대화창을 닫으며 화면 한 장만 다시 찍어 위 대화가
        // 사라지는 것, 그리고 classic 을 메우려 얹은 보정(입력창 붙잡기·여백 옮기기)이
        // 좌표를 어긋나게 한 것이었다(2026-09-28 「명령어 그런것도 없애고 그냥 켜자」).
        for k in [
            "ITERM_SESSION_ID",
            "ITERM_PROFILE",
            "LC_TERMINAL",
            "LC_TERMINAL_VERSION",
            // WezTerm / Alacritty leave their own crumbs too — strip them
            // so a TUI can't mis-attribute us. GHOSTTY_RESOURCES_DIR is
            // NOT in this list anymore because we want to set it
            // ourselves below; portable-pty's `env_remove` wipes the
            // entry from the same BTreeMap we just inserted into, so
            // including it here would silently undo our `env` call.
            "WEZTERM_PANE",
            "WEZTERM_EXECUTABLE",
            "ALACRITTY_LOG",
            "ALACRITTY_WINDOW_ID",
        ] {
            cmd.env_remove(k);
        }
        // pane shim 인프라. install_pane_shims 가 shim_dir 를 만들어
        // KASATERM_TMUX_SHIM_DIR 로 넘기면 PATH 앞에 붙이고 zsh ZDOTDIR 를 그
        // dir 로 가리킨다 — 자식 셸이 그 안의 kasaterm-cli(협업)·imgopen/mdopen
        // (preview)·OSC133 prompt-mark(입력줄 감지)를 쓰게 한다. (teammate-mode
        // tmux 위장은 제거됨 — pane 생성은 오케스트레이터가 `kasaterm-cli split` 로 한다.)
        if let Ok(shim_dir) = std::env::var("KASATERM_TMUX_SHIM_DIR") {
            let parent_path = std::env::var("PATH").unwrap_or_default();
            // PATH separator is platform-specific: `:` on Unix,
            // `;` on Windows. Using `:` on Windows folds the whole
            // chain into one literal entry and breaks every lookup.
            let sep = if cfg!(windows) { ';' } else { ':' };
            cmd.env("PATH", format!("{shim_dir}{sep}{parent_path}"));
            // Point zsh at the shim dir's rc files. They source the user's
            // real rc first, then re-prepend the shim dir to PATH so our
            // kasaterm-cli wins over brew. zsh-only; other shells ignore
            // ZDOTDIR and use the PATH prepend above.
            cmd.env("ZDOTDIR", &shim_dir);
        }
        // TMUX is intentionally NOT set in the child env: Claude Code / ink /
        // chalk read its presence as "inside tmux" and downgrade truecolor to
        // a 256-palette. COLORTERM=truecolor (set above) is what drives 24-bit
        // color now that we no longer masquerade as a tmux-wrapped shell.
        // Cross-pane RPC: each pane needs to know (a) which surface it
        // is and (b) where to reach the host so a script inside one
        // pane can drive another via kasaterm-cli. CommandBuilder
        // inherits the parent env by default, but make these two
        // explicit so removing the inherit later doesn't silently
        // break the integration.
        cmd.env("KASATERM_PANE_ID", &opts.pane_id);
        if let Ok(sock) = std::env::var("KASATERM_SOCKET_PATH") {
            cmd.env("KASATERM_SOCKET_PATH", sock);
        }
        // Caller-supplied env overrides everything above so tests /
        // callers can still inject a synthetic TERM if they need to.
        for (k, v) in &opts.env {
            cmd.env(k, v);
        }
        // 이사 도착 셸의 준비 판정(`prompt_end`)은 OSC 133 A/B 표식이다 — zsh 는 shim rc, PowerShell 은
        // PWSH_CWD_SHIM 이 심는다. cmd 는 프롬프트 환경변수로, Git bash 는 프롬프트마다 도는 PROMPT_COMMAND
        // 로 PS1 을 한 번 감싼다. 사용자 rc 가 PROMPT_COMMAND 를 덮으면 표식 없이 뜨고, 이사는 「도착 셸이
        // 준비되지 않았어요」로 멈춘다. 셸을 안 고르면 ComSpec(cmd)이 뜬다. 쥐는 프로세스는 shim·사용자 PROMPT 를
        // 자기 환경이 아니라 앱이 넘긴 환경(`opts.env`)으로 받으므로, 그것까지 얹은 뒤에 감싼다.
        #[cfg(windows)]
        if cmd.get_env("KASATERM_TMUX_SHIM_DIR").is_some() {
            match stem.as_str() {
                "cmd" | "" => {
                    let user = cmd
                        .get_env("PROMPT")
                        .and_then(|p| p.to_str())
                        .filter(|p| !p.is_empty())
                        .unwrap_or("$P$G")
                        .to_string();
                    if !user.contains("133;B") {
                        cmd.env("PROMPT", format!("$e]133;A$e\\{user}$e]133;B$e\\"));
                    }
                }
                "bash" => cmd.env("PROMPT_COMMAND", BASH_PROMPT_MARKS),
                _ => {}
            }
        }
        // 칸마다 새 토큰 — 부르는 쪽 env 나 앱이 물려받은 값으로 덮이지 않게 맨 뒤에 둔다.
        let resume_token = super::resume::new_token();
        cmd.env(super::resume::TOKEN_ENV, &resume_token);
        let child = pair
            .slave
            .spawn_command(cmd)
            .context("spawn shell into PTY")?;
        let shell_pid = child.process_id();
        // We drop the slave half — the spawned child holds the only
        // fd we care about. Keeping it open in our process makes
        // close-detection unreliable.
        drop(pair.slave);
        // Master knows the slave's tty path (e.g. /dev/ttys011) — Terminal.app
        // shows this as the trailing "on ttysNNN" of its Last login line and
        // we want to mirror that. Only available on unix; None on Windows.
        #[cfg(unix)]
        let tty_short = pair
            .master
            .tty_name()
            .and_then(|p| p.file_name().map(|s| s.to_string_lossy().into_owned()));
        #[cfg(not(unix))]
        let tty_short: Option<String> = None;

        // poll 기반 정지에 쓸 master fd — Arc 로 싸기 전에 떠 둔다(핸드오프).
        #[cfg(unix)]
        let poll_fd = pair.master.as_raw_fd().map(|f| f as i32);
        #[cfg(not(unix))]
        let poll_fd: Option<i32> = None;
        let reader = pair.master.try_clone_reader().context("clone reader")?;
        let writer = pair
            .master
            .take_writer()
            .context("take writer")?;
        let master = Arc::new(Mutex::new(pair.master));

        let wiring = Wiring::new(&opts, writer, true);
        // Seed restored scrollback into alacritty before the shell's first
        // output, so scroll-up shows the pre-restart screen content.
        wiring.seed(&opts.initial_scrollback);
        // Mimic Terminal.app's "Last login: …" banner. login(1) writes this
        // by reading ~/.lastlogin and updating it after spawn; we keep our
        // own state file (no setuid login wrapper involved) and inject the
        // line straight into the VT grid before the reader thread starts —
        // same pattern as initial_scrollback above. We only show it when a
        // previous timestamp exists, so a brand-new install doesn't get a
        // bare "Last login: on ttysNNN" line.
        if let Some(line) = host
            .last_login_dir
            .as_deref()
            .and_then(|dir| build_last_login_line(dir, tty_short.as_deref()))
        {
            wiring.seed(std::slice::from_ref(&line));
        }
        Ok(wiring.launch(
            &opts,
            Launch {
                reader,
                poll_fd,
                parsed_generation: None,
                io: SessionIo::Local { master, child: Arc::new(Mutex::new(child)) },
                resume: Some(Arc::new(super::resume::Inbox::new(resume_token).bind(shell_pid, tty_short.clone()))),
                shell_pid,
                tty_short,
            },
        ))
    }

    /// 원격 호스트가 소유한 PTY 의 **로컬 파서 세션**을 만든다.
    ///
    /// `start` 와 배관(파서·스냅샷·tap·scrollback)이 같고 다른 것은 전송뿐이다 —
    /// 바이트는 `io.events` 로 들어오고, 입력은 `io.writer` 로 나가며, resize 는
    /// `io.on_resize` 로 원격에 알린다. `opts` 의 shell/env/initial_scrollback 은
    /// 원격 호스트 소관이라 여기선 무시된다. shell_pid 가 None 이라 ps 기반
    /// 판정(active_agent 등)은 우아하게 비활성이다.
    pub fn start_external(opts: PtyOptions, io: ExternalIo) -> Result<Self> {
        let wiring = Wiring::new(&opts, io.writer, false);
        let parsed_generation = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let reader = Box::new(ExtReader {
            generation: 0,
            parsed_generation: parsed_generation.clone(),
            events: io.events,
            size: Arc::clone(&wiring.size),
            pending: Vec::new(),
            deferred: None,
        });
        // ExtReader 는 채널이라 poll 대상이 없다 — 정지는 채널 닫힘이 대신한다.
        Ok(wiring.launch(
            &opts,
            Launch {
                reader,
                poll_fd: None,
                parsed_generation: Some(parsed_generation),
                io: SessionIo::External { on_resize: io.on_resize },
                shell_pid: None,
                tty_short: None,
                resume: None,
            },
        ))
    }

    /// 같은 기계의 쥐는 프로세스가 가진 PTY 에 웹소켓으로 붙는 로컬 파서 세션 — 소켓 스트림을 모르는 옛 쥐는
    /// 프로세스에 붙는 길이다. 전송은 `start_external` 과 같고, 셸 pid·tty 를 알아 프로세스 판정이 로컬 칸처럼
    /// 돈다. 자동 응답은 쥐는 쪽 Term 이 한다.
    pub fn start_held(opts: PtyOptions, io: ExternalIo, held: HeldProcess) -> Result<Self> {
        let parsed_generation = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let size = Arc::new(Mutex::new((opts.cols, opts.rows)));
        let reader = Box::new(ExtReader {
            generation: 0,
            parsed_generation: parsed_generation.clone(),
            events: io.events,
            size: Arc::clone(&size),
            pending: Vec::new(),
            deferred: None,
        });
        Ok(Self::held(opts, size, reader, io.writer, io.on_resize, held, Some(parsed_generation)))
    }

    /// 쥐는 프로세스가 소켓에 그대로 흘리는 PTY 바이트를 읽는 세션. 키는 `writer`(넘겨받은 PTY master)로 바로
    /// 쓰고, 출력은 쥐는 쪽 읽기 스레드가 쓴 것을 이 읽기 스레드가 바로 읽는다 — 직접 쥔 칸보다 건너는 프로세스가
    /// 하나 더 있을 뿐이다. 크기는 이쪽이 먼저 접고 `on_resize` 로 알린다.
    pub fn start_held_stream(
        opts: PtyOptions,
        reader: Box<dyn Read + Send>,
        writer: Box<dyn Write + Send>,
        on_resize: Arc<dyn Fn(u16, u16) + Send + Sync>,
        held: HeldProcess,
    ) -> Result<Self> {
        let size = Arc::new(Mutex::new((opts.cols, opts.rows)));
        Ok(Self::held(opts, size, reader, writer, on_resize, held, None))
    }

    fn held(
        opts: PtyOptions,
        size: Arc<Mutex<(u16, u16)>>,
        reader: Box<dyn Read + Send>,
        writer: Box<dyn Write + Send>,
        on_resize: Arc<dyn Fn(u16, u16) + Send + Sync>,
        held: HeldProcess,
        parsed_generation: Option<Arc<std::sync::atomic::AtomicU64>>,
    ) -> Self {
        let wiring = Wiring::with_size(&opts, size, writer, false);
        wiring.launch(
            &opts,
            Launch {
                reader,
                poll_fd: None,
                parsed_generation,
                io: SessionIo::Held { on_resize, on_close: held.on_close },
                resume: held
                    .resume_token
                    .map(|token| Arc::new(super::resume::Inbox::new(token).bind(held.shell_pid, held.tty.clone()))),
                shell_pid: held.shell_pid,
                tty_short: held.tty,
            },
        )
    }

    /// 다른 프로세스가 띄운 PTY 를 **산 채로** 입양한다 — 무중단 핸드오프의 받는 쪽.
    ///
    /// `fd` 는 SCM_RIGHTS 로 건너온 master. reader/writer 는 dup 로 가르고,
    /// resize 는 TIOCSWINSZ, Drop 은 kill(child_pid). 넘긴 쪽의 화면·스크롤백은
    /// `opts.initial_scrollback` 으로 이어받는다(start 와 같은 텍스트 재생 경로).
    /// **넘기는 쪽이 `stop_reader` 로 자기 reader 를 먼저 세우고** 보내야 출력이
    /// 두 소비자에게 갈라지지 않는다. 정지 순간 escape 시퀀스가 반 토막 나는
    /// 창이 이론상 있지만 TUI 는 계속 다시 그리므로 스스로 아문다.
    #[cfg(unix)]
    pub fn adopt(
        opts: PtyOptions,
        fd: std::os::fd::OwnedFd,
        child_pid: Option<u32>,
    ) -> Result<Self> {
        Self::adopt_live(opts, fd, Adoption { child_pid, ..Default::default() })
    }

    /// `adopt` 에 넘겨준 쪽의 화면(VT 바이트)·tty·OSC 7577 토큰까지 받는다 — 쥐는 프로세스 버전 전환.
    /// 텍스트 스크롤백만 이으면 색·커서·프롬프트 표식이 빠져, 다음 출력까지 칸이 「셸 준비 중」으로 남는다.
    #[cfg(unix)]
    pub fn adopt_live(opts: PtyOptions, fd: std::os::fd::OwnedFd, from: Adoption) -> Result<Self> {
        use std::os::fd::{AsRawFd, FromRawFd};
        let child_pid = from.child_pid;
        let raw = fd.as_raw_fd();
        let rdup = unsafe { libc::dup(raw) };
        anyhow::ensure!(rdup >= 0, "dup(reader) 실패");
        let reader: Box<dyn Read + Send> =
            Box::new(unsafe { std::fs::File::from_raw_fd(rdup) });
        let wdup = unsafe { libc::dup(raw) };
        anyhow::ensure!(wdup >= 0, "dup(writer) 실패");
        let writer: Box<dyn Write + Send> =
            Box::new(unsafe { std::fs::File::from_raw_fd(wdup) });
        // 입양자가 이제 유일한 호스트다 — 자동 응답도 이쪽 몫.
        let wiring = Wiring::new(&opts, writer, true);
        wiring.seed(&opts.initial_scrollback);
        wiring.seed_bytes(&from.screen);
        Ok(wiring.launch(
            &opts,
            Launch {
                reader,
                poll_fd: Some(raw),
                parsed_generation: None,
                io: SessionIo::Adopted { fd, child_pid },
                shell_pid: child_pid,
                resume: from
                    .resume_token
                    .map(|token| Arc::new(super::resume::Inbox::new(token).bind(child_pid, from.tty.clone()))),
                tty_short: from.tty,
            },
        ))
    }

    /// reader 스레드를 세운다(EOF 센티널 없이 조용히 퇴장). 핸드오프 직전 필수 —
    /// 다음 poll 티크(≤250ms) 안에 물러난다. 세운 뒤 400ms 쉬고 스크롤백을 떠야
    /// 마지막 청크까지 로컬 Term 에 담긴 채 넘어간다.
    pub fn stop_reader(&self) {
        self.reader_stop
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// Drop 의 child kill 을 해제한다 — 핸드오프로 소유권이 밖으로 나간 껍데기용.
    pub fn disarm_kill(&self) {
        self.kill_disarmed
            .store(true, std::sync::atomic::Ordering::Relaxed);
    }

    /// master fd(핸드오프 송신용). Local/Adopted 만 Some.
    #[cfg(unix)]
    pub fn master_raw_fd(&self) -> Option<i32> {
        match &self.io {
            SessionIo::Local { master, .. } => {
                master.lock().unwrap().as_raw_fd().map(|f| f as i32)
            }
            SessionIo::External { .. } | SessionIo::Held { .. } => None,
            SessionIo::Adopted { fd, .. } => {
                use std::os::fd::AsRawFd;
                Some(fd.as_raw_fd())
            }
        }
    }

    /// 쥐는 프로세스가 붙은 앱에 넘길 ConPTY 입력 파이프(이 프로세스 안의 핸들 값). `HostPolicy::shared_input` 으로
    /// 띄운 칸만 Some.
    #[cfg(windows)]
    pub fn input_handle(&self) -> Option<std::os::windows::io::RawHandle> {
        let SessionIo::Local { master, .. } = &self.io else { return None };
        let master = master.lock().unwrap();
        let master: &dyn MasterPty = &**master;
        master.downcast_ref::<crate::conpty::SharedMaster>().map(|m| m.input_handle())
    }

    /// Explicit close cannot rely on the last Arc disappearing: HTTP viewers
    /// and pending writes may still hold it. Only terminate our local child tree.
    pub fn terminate_local(&self) {
        if self.kill_disarmed.load(std::sync::atomic::Ordering::Acquire) { return; }
        if let SessionIo::Held { on_close, .. } = &self.io {
            on_close();
            return;
        }
        // 넘겨받은 셸은 이 프로세스의 자식이 아니라 핸들이 없다 — pid 가 아직 그 셸인지는 출력 길이 열려 있는지로 본다.
        #[cfg(unix)]
        if let SessionIo::Adopted { child_pid: Some(root), .. } = &self.io {
            if *root > 1 && !self.output_closed() {
                kill_process_tree(*root);
            }
            return;
        }
        let SessionIo::Local { child, .. } = &self.io else { return };
        let Ok(mut child) = child.lock() else { return };
        if !matches!(child.try_wait(), Ok(None)) { return; }
        if let Some(root) = child.process_id().filter(|pid| *pid > 1) {
            #[cfg(unix)]
            kill_process_tree(root);
            #[cfg(windows)]
            {
                use std::os::windows::process::CommandExt;
                let _ = std::process::Command::new("taskkill").args(["/PID", &root.to_string(), "/T", "/F"])
                    .creation_flags(0x08000000).output();
            }
        }
        let _ = child.kill();
    }
}

/// Fresh parent links, rooted in a pid this session owns. Never select processes by an executable name or shared tty.
#[cfg(unix)]
fn kill_process_tree(root: u32) {
    let table = process_table_raw();
    let mut owned = vec![root];
    let mut i = 0;
    while i < owned.len() {
        let parent = owned[i];
        for (pid, ppid, _) in &table {
            if *ppid == parent && *pid > 1 && !owned.contains(pid) { owned.push(*pid); }
        }
        i += 1;
    }
    for pid in owned.into_iter().rev() { unsafe { libc::kill(pid as i32, libc::SIGKILL); } }
}

impl Drop for PtySession {
    /// A pane close drops its `Arc<PtySession>`; the final drop must guarantee
    /// the shell actually dies. Closing the PTY master *should* SIGHUP the
    /// child, but the master is `Arc`-shared (the reader thread holds a clone)
    /// and can outlive this drop, so the hangup may never land — leaving a
    /// zombie shell. Kill the child explicitly so a closed pane is always
    /// fully reaped.
    fn drop(&mut self) {
        // 핸드오프로 소유권이 나갔다 — 이 껍데기가 죽어도 셸은 남의 것이다.
        if self.kill_disarmed.load(std::sync::atomic::Ordering::Relaxed) {
            // ⚠️ portable-pty 의 UnixMasterWriter 는 Drop 에서 `\n`+EOF(ctrl-D) 를
            // pty 에 밀어 넣는다 — 산 채로 넘긴 셸이 그걸 받으면 프롬프트에서 그대로
            // 종료된다(실측: 핸드오프 직후 EIO 로 확정). Arc 클론 하나를 영원히
            // 잊어 그 Drop 이 영영 안 돌게 한다. 비용은 핸드오프당 fd 하나 누수.
            std::mem::forget(Arc::clone(&self.writer));
            return;
        }
        match &self.io {
            SessionIo::Local { child, .. } => {
                // 죽이고 거두는 일은 뒤 스레드에서 한다. 칸 출력을 아무도 안 빼면(읽기 스레드가
                // 죽은 칸) 끝나는 셸이 tty 를 닫으며 남은 출력이 빠지기를 커널에서 기다리는데,
                // 그 기다림은 master 가 닫혀야 풀리고 master 는 이 drop 이 끝난 뒤에야 닫힌다.
                // 여기서 wait 하면 영영 안 돌아와 메인 스레드가 묶였다(2026-10-07 「응답 없음」
                // 두 번: close_pane → Drop → wait4). 안 거두면 좀비가 남으므로(2026-09-22)
                // 거두기는 그대로 한다.
                let child = Arc::clone(child);
                let _ = std::thread::Builder::new().name("pty-reap".into()).spawn(move || {
                    if let Ok(mut child) = child.lock() {
                        let _ = child.kill();
                        let _ = child.wait();
                    }
                });
            }
            // External: 원격 세션은 detach 로 살아남는 것이 목적이다 — 정말 죽일
            // 때는 호출자가 제어 메시지(kill)를 원격에 보낸다. 전송 스레드는
            // writer/이벤트 채널이 닫히면 스스로 끝난다.
            SessionIo::External { .. } | SessionIo::Held { .. } => {}
            #[cfg(unix)]
            SessionIo::Adopted { child_pid, .. } => {
                if let Some(pid) = child_pid {
                    unsafe {
                        let _ = libc::kill(*pid as i32, libc::SIGHUP);
                    }
                }
            }
        }
    }
}

/// Injected into PowerShell (`pwsh` / `powershell`) via `-Command` so it reports
/// its cwd over OSC 9;9 on every prompt, wrapping any profile-defined prompt.
/// Single-quoted throughout (no `"`) so Windows argv quoting stays trivial; the
/// `\` inside `'\'` is the literal ST terminator byte that closes the OSC.
/// 두 번째 줄이 `claude` 를 shim 으로 되돌린다. PowerShell 은 **함수가 PATH 조회를
/// 이겨서**, 사용자 프로필에 `function claude { & claude.exe ... }` 가 있으면 PATH 맨
/// 앞의 shim(`claude.cmd`)이 통째로 우회된다. 그 래퍼가 붙이던 `--session-id` 와
/// `--settings` 가 함께 사라지고, 그러면 세션 id 를 채우는 두 경로(argv 스캔·
/// bind-transcript 훅)가 같이 죽어 `session.json` 의 `session_id` 가 영영 null 이 된다
/// — 재시작은 「claude 였다」는 것만 알고 어느 대화인지 몰라 빈 셸을 띄운다
/// (2026-09-01 Windows 실측: 저장본 5벌 전부 sid 0개).
///
/// `-Command` 는 프로필 로드 **뒤**에 돌아서 여기서 다시 정의하면 프로필을 이긴다.
/// 프로필이 붙이던 플래그(`--dangerously-skip-permissions` 등)는 정의 문자열에서 뽑아
/// 승계한다 — 값을 받는 플래그(`--model opus`)는 값까지 옮기지 못하는 한계가 있다.
/// `__ktcs` 마커로 재진입을 막아 두 번 돌아도 승계한 플래그를 잃지 않는다.
/// 앱 밖(shim 디렉터리 없음)에서는 아무것도 하지 않는다.
///
/// 돌려주는 프롬프트 글을 OSC 133 A/B 로 감싼다 — 이사 도착 셸의 준비 판정(입력줄 시작 `B`)이 이것을
/// 본다. `B` 는 프롬프트 글 **뒤**여야 해서 `[Console]::Write` 가 아니라 돌려주는 글에 싣는다.
const PWSH_CWD_SHIM: &str = concat!(
    "$__ktp=$function:prompt; function global:prompt { $l=$ExecutionContext.SessionState.Path.CurrentLocation; if($l -and $l.Provider.Name -eq 'FileSystem'){[Console]::Write([char]27+']9;9;'+$l.ProviderPath+[char]27+'\\')}; $p=if($__ktp){(& $__ktp) -join ''}else{'PS '+$PWD.Path+'> '}; [char]27+']133;A'+[char]7+$p+[char]27+']133;B'+[char]7 }",
    "; if($env:KASATERM_TMUX_SHIM_DIR){$__kts=Join-Path $env:KASATERM_TMUX_SHIM_DIR 'claude.cmd'; $__ktq=(Test-Path function:claude) -and (\"$function:claude\" -match '__ktcs'); if((Test-Path $__kts) -and (-not $__ktq)){$__ktf=@(); if(Test-Path function:claude){$__ktf=@([regex]::Matches(\"$function:claude\",'--[a-z][a-z0-9-]*')|ForEach-Object{$_.Value}|Select-Object -Unique)}; $global:__ktcs=$__kts; $global:__ktcf=$__ktf; function global:claude { $a=$global:__ktcf; & $global:__ktcs @a @args }}}",
);

/// Git bash 칸의 PROMPT_COMMAND — PS1 을 OSC 133 A/B 로 한 번만 감싼다. 테마가 PS1 을 다시 지으면 다음
/// 프롬프트에 다시 감싼다.
#[cfg(windows)]
const BASH_PROMPT_MARKS: &str = r#"[[ "$PS1" == *'133;B'* ]] || PS1='\[\e]133;A\a\]'"$PS1"'\[\e]133;B\a\]'"#;

/// 셸이 떨어질 홈. Windows GUI 프로세스엔 `HOME` 이 없고 `USERPROFILE` 만 있다.
/// ConPTY 는 셸이 끝나도 의사 콘솔을 닫기 전엔 출력 통로를 열어 둬서, `exit` 한 칸이 빈 콘솔째
/// 남았다(2026-11-13). Windows Terminal 처럼 처음 띄운 셸이 끝나면 칸을 걷는다 — 칸을 걷으면 세션이
/// 의사 콘솔을 닫는다. 읽기 루프가 셸의 마지막 줄을 마저 그릴 틈을 잠깐 준다.
#[cfg(windows)]
fn watch_shell_exit(
    pid: u32,
    events: crate::events::Source,
    tx: Sender<ScreenUpdate>,
    screen_taps: Arc<Mutex<Vec<TapSender<ScreenUpdate>>>>,
    byte_taps: ByteTaps,
    output_closed: Arc<std::sync::atomic::AtomicBool>,
) {
    let Some(exit) = crate::procinfo::ExitWait::open(pid) else { return };
    let _ = std::thread::Builder::new().name("pty-exit-watch".into()).spawn(move || {
        exit.wait();
        std::thread::sleep(std::time::Duration::from_millis(200));
        if super::reader::announce_closed(&events, &output_closed, &tx, &screen_taps, &byte_taps) {
            eprintln!("[pty-backend] shell {pid} exited — closing {}", events.pane());
        }
    });
}

fn home_dir() -> Option<std::ffi::OsString> {
    std::env::var_os("HOME")
        .filter(|h| !h.is_empty())
        .or_else(|| std::env::var_os("USERPROFILE").filter(|h| !h.is_empty()))
}

/// Build the "Last login: <time> on <tty>" banner Terminal.app shows.
/// Returns None on first ever spawn (no stored timestamp) or when we
/// couldn't resolve a tty name — both cases would render as an
/// awkward partial line.
///
/// State lives at `<dir>/last_login` as one line of
/// pre-formatted text (e.g. "Tue May 26 13:05:54"). We re-emit the
/// *previous* contents and overwrite with `date(1)`-formatted "now"
/// so the next spawn sees this run's timestamp. `dir` 는 호스트가 정한다
/// (`HostPolicy::last_login_dir`).
fn build_last_login_line(dir: &std::path::Path, tty: Option<&str>) -> Option<String> {
    let tty = tty?;
    let path = dir.join("last_login");
    let previous = std::fs::read_to_string(&path)
        .ok()
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    // Shell out to date(1) — saves pulling chrono/time into the
    // workspace just for one strftime call. Format matches what
    // Terminal.app writes ("%a %b %e %H:%M:%S").
    let now = std::process::Command::new("date")
        .args(["+%a %b %e %H:%M:%S"])
        .output()
        .ok()
        .and_then(|o| String::from_utf8(o.stdout).ok())
        .map(|s| s.trim().to_string())
        .filter(|s| !s.is_empty());
    if let Some(now) = &now {
        let _ = std::fs::create_dir_all(&dir);
        let _ = std::fs::write(&path, now);
    }
    previous.map(|p| format!("Last login: {p} on {tty}"))
}

/// 테스트가 띄우는 POSIX 셸. 재려는 것은 셸이 아니라 **PTY** 라, 플랫폼마다 셸만
/// 갈아 끼우면 검증은 그대로 성립한다 — `/bin/sh` 를 박아 두면 Windows 에서
/// `CreateProcessW` 가 「지정된 경로를 찾을 수 없습니다」로 죽는다(2026-08-31 실측,
/// 이 크레이트에서 7개가 그렇게 넘어졌다). Windows 는 Git for Windows 가 같은 셸을
/// 동봉하고, GitHub Actions 의 windows 러너에도 Git 이 기본으로 깔려 있다.
///
/// 못 찾으면 건너뛰지 않고 **죽인다.** 조용히 넘기면 「초록인데 아무것도 안 잰 CI」가
/// 되어, 정작 ConPTY 가 깨진 날에도 아무도 모른다.
///
/// `cfg!` 로 가르는 것은 양쪽 갈래가 다 컴파일되게 하려는 것이다 — `#[cfg]` 로 꺼
/// 두면 맥에서 Windows 갈래의 오타가 영영 안 잡힌다(이 레포가 반복해 밟은 함정).
#[cfg(test)]
mod missing_cwd_tests {
    use super::*;

    #[test]
    fn missing_cwd_falls_back_to_home() {
        let s = PtySession::start(PtyOptions {
            shell: Some(test_posix_shell()),
            cwd: Some("/nonexistent-kasaterm-cwd-xyz".into()),
            cols: 80,
            rows: 10,
            pane_id: "%cwd".into(),
            ..Default::default()
        })
        .expect("없는 폴더여도 셸은 떠야 한다");
        s.send_bytes(b"pwd\n").unwrap();
        let home = home_dir().expect("HOME/USERPROFILE").to_string_lossy().into_owned();
        // Windows 의 테스트 셸은 Git sh 라 `C:\Users\x` 를 `/c/Users/x` 로 보여 준다.
        #[cfg(windows)]
        let home = match home.split_once(":\\") {
            Some((drive, rest)) => format!("/{}/{}", drive.to_ascii_lowercase(), rest.replace('\\', "/")),
            None => home,
        };
        let deadline = Instant::now() + std::time::Duration::from_secs(5);
        while Instant::now() < deadline {
            if s.visible_text(10).contains(&home) {
                return;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        panic!("홈으로 안 떨어졌다: {}", s.visible_text(10));
    }
}

#[cfg(test)]
mod external_session_tests {
    use super::*;

    #[test]
    fn restoration_generation_waits_for_the_last_fragment() {
        let (tx, rx) = crossbeam_channel::unbounded();
        let parsed = Arc::new(std::sync::atomic::AtomicU64::new(0));
        let mut reader = ExtReader { events: rx, size: Arc::new(Mutex::new((80, 24))),
            pending: Vec::new(), deferred: None, generation: 0, parsed_generation: parsed.clone() };
        tx.send(ExtEvent::Generation(1)).unwrap();
        tx.send(ExtEvent::Bytes(b"firstframe".to_vec())).unwrap();
        let mut small = [0u8; 5];
        assert_eq!(reader.read(&mut small).unwrap(), 5);
        assert_eq!(parsed.load(std::sync::atomic::Ordering::Acquire), 0);
        assert_eq!(reader.read(&mut small).unwrap(), 5);
        assert_eq!(parsed.load(std::sync::atomic::Ordering::Acquire), 1);
        tx.send(ExtEvent::Generation(2)).unwrap();
        tx.send(ExtEvent::Bytes(b"secondframe".to_vec())).unwrap();
        assert_eq!(reader.read(&mut small).unwrap(), 5);
        assert_eq!(parsed.load(std::sync::atomic::Ordering::Acquire), 1, "stale frame must not claim new connection readiness");
        assert_eq!(reader.read(&mut small).unwrap(), 5);
        assert_eq!(reader.read(&mut small).unwrap(), 1);
        assert_eq!(parsed.load(std::sync::atomic::Ordering::Acquire), 2);
        tx.send(ExtEvent::Bytes(b"ab".to_vec())).unwrap();
        tx.send(ExtEvent::Generation(3)).unwrap();
        tx.send(ExtEvent::Bytes(b"cd".to_vec())).unwrap();
        let mut big = [0u8; 64];
        assert_eq!(reader.read(&mut big).unwrap(), 2, "밀린 바이트를 붙여 읽어도 세대가 바뀌는 자리는 넘지 않는다");
        assert_eq!(parsed.load(std::sync::atomic::Ordering::Acquire), 2);
        assert_eq!(reader.read(&mut big).unwrap(), 2);
        assert_eq!(parsed.load(std::sync::atomic::Ordering::Acquire), 3);
    }

    #[test]
    fn restoration_live_frame_is_parsed_but_history_and_resize_are_not() {
        let (session, events, _, _) = ext_session(20, 5);
        assert!(!session.full_snapshot().live_output);
        events.send(ExtEvent::Generation(7)).unwrap();
        events.send(ExtEvent::Bytes(b"LIVE".to_vec())).unwrap();
        let update = session.screens.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        assert!(update.live_output);
        assert_eq!(update.output_generation, 7);
        assert!(session.visible_text(5).contains("LIVE"));
        session.resize(30, 8).unwrap();
        let update = session.screens.recv_timeout(std::time::Duration::from_secs(2)).unwrap();
        assert!(!update.live_output);
        assert_eq!(update.output_generation, 0);
    }

    #[test]
    fn dropping_a_pane_whose_output_nobody_reads_returns_at_once() {
        let sess = PtySession::start(PtyOptions {
            pane_id: format!("undrained-{}", std::process::id()),
            shell: Some(test_posix_shell()),
            cols: 80,
            rows: 24,
            ..Default::default()
        })
        .unwrap();
        // 읽기 스레드가 패닉으로 죽은 칸과 같은 자리 — 출력을 아무도 안 뺀다.
        sess.stop_reader();
        sess.send_bytes(b"echo x\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        sess.send_bytes(b"yes\n").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(500));
        let (tx, rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || {
            drop(sess);
            let _ = tx.send(());
        });
        rx.recv_timeout(std::time::Duration::from_secs(3))
            .expect("Drop 이 끝나지 못하는 셸을 기다리며 부른 스레드를 붙들었다");
    }

    #[test]
    fn external_bytes_land_in_local_grid_and_input_goes_to_writer() {
        let (sess, etx, wrx, resized) = ext_session(20, 5);
        etx.send(ExtEvent::Bytes(b"hello".to_vec())).unwrap();
        assert!(wait_text(&sess, "hello"), "원격 바이트가 로컬 그리드에 실려야 한다");
        // 입력은 writer(원격 송신로)로 나간다.
        sess.send_bytes(b"ls\r").unwrap();
        assert_eq!(
            wrx.recv_timeout(std::time::Duration::from_secs(1)).unwrap(),
            b"ls\r".to_vec()
        );
        // resize 는 ioctl 이 아니라 콜백으로 나가고, 로컬 격자는 낙관 적용된다.
        sess.resize(30, 6).unwrap();
        assert_eq!(resized.lock().unwrap().as_slice(), &[(30, 6)]);
        assert_eq!(sess.size(), (30, 6));
    }

    #[test]
    fn external_eof_emits_reap_sentinel() {
        let (sess, etx, _wrx, _resized) = ext_session(20, 5);
        etx.send(ExtEvent::Bytes(b"x".to_vec())).unwrap();
        etx.send(ExtEvent::Eof).unwrap();
        let deadline = Instant::now() + std::time::Duration::from_secs(2);
        let mut saw_eof = false;
        while Instant::now() < deadline {
            match sess.screens.recv_timeout(std::time::Duration::from_millis(200)) {
                Ok(u) if u.eof => {
                    saw_eof = true;
                    break;
                }
                Ok(_) => continue,
                Err(_) => continue,
            }
        }
        assert!(saw_eof, "Eof 이벤트는 eof 센티널 프레임이 되어야 한다");
    }

    /// ConPTY 는 셸이 끝나도 출력 통로를 열어 둔다 — 칸이 걷히려면 셸의 끝을 따로 봐야 한다.
    #[cfg(windows)]
    #[test]
    fn windows_shell_exit_emits_reap_sentinel() {
        let sess = PtySession::start(PtyOptions {
            shell: Some("cmd.exe".into()),
            pane_id: "win-exit".into(),
            ..Default::default()
        })
        .unwrap();
        let deadline = Instant::now() + std::time::Duration::from_secs(10);
        let mut sent = false;
        let mut saw_eof = false;
        while Instant::now() < deadline {
            match sess.screens.recv_timeout(std::time::Duration::from_millis(200)) {
                Ok(u) if u.eof => {
                    saw_eof = true;
                    break;
                }
                _ if !sent && sess.visible_text(40).contains('>') => {
                    sess.send_bytes(b"exit\r").unwrap();
                    sent = true;
                }
                _ => {}
            }
        }
        assert!(sent, "cmd 프롬프트가 떠야 exit 를 보낸다");
        assert!(saw_eof, "셸이 끝나면 eof 센티널이 와야 한다");
    }

    #[test]
    fn external_reconnect_ris_clears_history() {
        // 재접속 시나리오: RIS(ESC c) 한 방이 화면과 스크롤백을 모두 비워, 이어지는
        // 스냅샷 재생이 중복 없이 상태를 다시 세운다(alacritty Grid::reset 이
        // clear_history 를 부르는 것에 기댄다 — 이 테스트가 그 계약의 회귀 감시다).
        let (sess, etx, _wrx, _resized) = ext_session(20, 5);
        let mut long = Vec::new();
        for i in 0..30 {
            long.extend_from_slice(format!("line{i}\r\n").as_bytes());
        }
        etx.send(ExtEvent::Bytes(long)).unwrap();
        assert!(wait_text(&sess, "line29"));
        assert!(sess.view_state().1 > 0, "스크롤백이 쌓여 있어야 전제 성립");
        etx.send(ExtEvent::Bytes(b"\x1bcfresh".to_vec())).unwrap();
        assert!(wait_text(&sess, "fresh"));
        assert_eq!(sess.view_state().1, 0, "RIS 뒤 히스토리는 0 이어야 한다");
    }

    /// 보내는 쪽이 잘게 보낸 바이트를 한 번에 읽는다 — 크기 이벤트는 넘지 않는다.
    #[test]
    fn queued_bytes_are_read_together_but_never_across_a_size_change() {
        let (tx, rx) = crossbeam_channel::unbounded();
        let size = Arc::new(Mutex::new((20, 5)));
        let mut reader = ExtReader { events: rx, size: size.clone(), pending: Vec::new(), deferred: None,
            generation: 0, parsed_generation: Default::default() };
        for chunk in [&b"ab"[..], b"cd", b"ef"] {
            tx.send(ExtEvent::Bytes(chunk.to_vec())).unwrap();
        }
        tx.send(ExtEvent::SetSize(30, 6)).unwrap();
        tx.send(ExtEvent::Bytes(b"gh".to_vec())).unwrap();
        let mut buf = [0u8; 64];
        let n = reader.read(&mut buf).unwrap();
        assert_eq!(&buf[..n], b"abcdef");
        assert_eq!(*size.lock().unwrap(), (20, 5), "크기 앞의 바이트는 옛 크기로 파싱된다");
        let n = reader.read(&mut buf).unwrap();
        assert_eq!(&buf[..n], b"gh");
        assert_eq!(*size.lock().unwrap(), (30, 6));
    }

    #[test]
    fn held_session_ends_its_shell_only_on_explicit_close() {
        let closes = Arc::new(std::sync::atomic::AtomicUsize::new(0));
        let start = |closes: &Arc<std::sync::atomic::AtomicUsize>| {
            let (etx, erx) = crossbeam_channel::unbounded();
            let counted = Arc::clone(closes);
            let sess = PtySession::start_held(
                PtyOptions { cols: 20, rows: 5, pane_id: "%7".into(), shell: Some("/bin/zsh".into()), ..Default::default() },
                ExternalIo { events: erx, writer: Box::new(std::io::sink()), on_resize: Arc::new(|_, _| {}) },
                HeldProcess {
                    shell_pid: Some(std::process::id()),
                    tty: Some("ttys999".into()),
                    on_close: Arc::new(move || {
                        counted.fetch_add(1, std::sync::atomic::Ordering::SeqCst);
                    }),
                    resume_token: None,
                },
            )
            .unwrap();
            (sess, etx)
        };
        let (sess, etx) = start(&closes);
        etx.send(ExtEvent::Bytes(b"held-screen".to_vec())).unwrap();
        assert!(wait_text(&sess, "held-screen"));
        assert!(!sess.is_external(), "셸은 이 기계의 프로세스다");
        assert_eq!(sess.shell_pid(), Some(std::process::id()));
        assert_eq!(sess.tty(), Some("ttys999"));
        assert_eq!(sess.shell_program(), Some("/bin/zsh"), "복원이 셸 종류를 저장한다");
        drop(sess);
        assert_eq!(closes.load(std::sync::atomic::Ordering::SeqCst), 0, "앱이 꺼져 떨어진 칸은 셸을 끝내지 않는다");
        let (sess, _etx) = start(&closes);
        sess.terminate_local();
        assert_eq!(closes.load(std::sync::atomic::Ordering::SeqCst), 1, "사람이 닫은 칸은 쥐는 쪽 셸을 끝낸다");
        sess.disarm_kill();
        sess.terminate_local();
        assert_eq!(closes.load(std::sync::atomic::Ordering::SeqCst), 1, "넘겨준 칸은 끝내지 않는다");
    }
}

#[cfg(all(test, unix))]
mod handoff_tests {
    use super::*;
    use std::os::fd::FromRawFd;

    fn wait_contains(s: &PtySession, needle: &str) -> bool {
        let deadline = Instant::now() + std::time::Duration::from_secs(6);
        while Instant::now() < deadline {
            if s.visible_text(40).contains(needle) {
                return true;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        false
    }

    #[test]
    fn close_terminates_owned_process_even_with_a_retained_viewer_arc() {
        let source = Arc::new(PtySession::start(PtyOptions {
            shell: Some("/bin/sh".into()), pane_id: "close-grace-owned".into(),
            ..Default::default()
        }).unwrap());
        let retained_viewer = source.clone();
        source.set_input_closed(true, true).unwrap();
        source.terminate_local();
        let SessionIo::Local { child, .. } = &source.io else { panic!("expected owned child") };
        let end = Instant::now() + std::time::Duration::from_secs(2);
        while child.lock().unwrap().try_wait().unwrap().is_none() && Instant::now() < end {
            std::thread::sleep(std::time::Duration::from_millis(10));
        }
        assert!(child.lock().unwrap().try_wait().unwrap().is_some());
        assert!(retained_viewer.send_bytes(b"late work").is_err());
    }

    /// 핸드오프 전 구간: 산 셸의 fd 를 다른 세션이 입양해도 셸이 재시작되지 않고
    /// (변수 기억 유지), 껍데기 drop 은 무해하며, 입양자 drop 만 셸을 죽인다.
    #[test]
    fn adopt_takes_over_live_shell_without_restart() {
        let a = PtySession::start(PtyOptions {
            cols: 60,
            rows: 12,
            pane_id: "hand-a".into(),
            ..Default::default()
        })
        .expect("start");
        a.send_bytes(b"MARK=alive-42; echo ready-$MARK\r").unwrap();
        assert!(wait_contains(&a, "ready-alive-42"), "셸 부팅/에코 실패");
        let pid = a.shell_pid().expect("pid");
        let raw = a.master_raw_fd().expect("fd");
        // 넘기기: reader 정지 → 마지막 청크가 Term 에 앉게 잠깐 → 스크롤백 뜨기
        a.stop_reader();
        std::thread::sleep(std::time::Duration::from_millis(400));
        let scroll = a.scrollback_text(200);
        let dup = unsafe { libc::dup(raw) };
        assert!(dup >= 0);
        let owned = unsafe { std::os::fd::OwnedFd::from_raw_fd(dup) };
        let b = PtySession::adopt(
            PtyOptions {
                cols: 60,
                rows: 12,
                pane_id: "hand-b".into(),
                initial_scrollback: scroll,
                ..Default::default()
            },
            owned,
            Some(pid),
        )
        .expect("adopt");
        a.disarm_kill();
        drop(a); // 껍데기 폐기 — 셸은 살아 있어야 한다
        std::thread::sleep(std::time::Duration::from_millis(300));
        assert_eq!(unsafe { libc::kill(pid as i32, 0) }, 0, "핸드오프 뒤 셸이 죽었다");
        // 입양자로 이어서 타이핑 — **같은** 셸이어야 변수를 기억한다
        b.send_bytes(b"echo again-$MARK\r").unwrap();
        assert!(wait_contains(&b, "again-alive-42"), "입양자 쪽 왕복 실패(다른 셸?)");
        // 스크롤백 이어받기
        assert!(
            b.scrollback_text(300).iter().any(|l| l.contains("ready-alive-42")),
            "이어받은 스크롤백에 이전 출력이 없다"
        );
        // 입양자 drop = 진짜 종료(SIGHUP). 부모는 이 테스트 프로세스라 waitpid 로 걷는다.
        drop(b);
        let mut reaped = false;
        for _ in 0..40 {
            let mut st = 0i32;
            let r = unsafe { libc::waitpid(pid as i32, &mut st, libc::WNOHANG) };
            if r == pid as i32 {
                reaped = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(100));
        }
        assert!(reaped, "입양자를 버렸는데 셸이 안 죽었다");
    }

    /// 버전 전환: 넘겨받은 쪽은 화면(VT)·프롬프트 표식·OSC 7577 토큰까지 이어받아, 셸이 다음 출력을 내기 전에도
    /// 화면이 그대로고 셸이 준비된 것으로 보이며 같은 토큰의 보고를 받는다. 닫기는 넘겨받은 셸을 끝낸다.
    #[test]
    fn adopt_live_keeps_the_screen_prompt_and_resume_token() {
        let a = PtySession::start(PtyOptions {
            cols: 60,
            rows: 12,
            pane_id: "live-a".into(),
            shell: Some("/bin/sh".into()),
            env: vec![("PS1".into(), "$ ".into())],
            ..Default::default()
        })
        .expect("start");
        a.send_bytes(b"printf 'SCREEN-KEPT\\n\\033]133;B\\007'\r").unwrap();
        assert!(wait_contains(&a, "SCREEN-KEPT"));
        std::thread::sleep(std::time::Duration::from_millis(300));
        let token = a.resume_token().expect("직접 띄운 칸은 토큰을 안다");
        let pid = a.shell_pid().expect("pid");
        a.stop_reader();
        std::thread::sleep(std::time::Duration::from_millis(400));
        let (screen, (cols, rows)) = a.sized_snapshot_bytes();
        let dup = unsafe { libc::dup(a.master_raw_fd().expect("fd")) };
        let owned = unsafe { std::os::fd::OwnedFd::from_raw_fd(dup) };
        let b = PtySession::adopt_live(
            PtyOptions { cols, rows, pane_id: "live-b".into(), ..Default::default() },
            owned,
            Adoption { child_pid: Some(pid), tty: a.tty().map(str::to_string), screen, resume_token: Some(token.clone()) },
        )
        .expect("adopt");
        a.disarm_kill();
        drop(a);
        assert!(b.visible_text(12).contains("SCREEN-KEPT"), "셸이 다시 그리기 전에도 화면이 이어져야 한다");
        assert!(b.prompt_at.lock().unwrap().is_some(), "프롬프트 표식이 이어져야 한다");
        assert_eq!(b.resume_token(), Some(token));
        assert!(b.owns_resume());
        b.send_bytes(b"echo ADOPTED-$$\r").unwrap();
        assert!(wait_contains(&b, &format!("ADOPTED-{pid}")), "같은 셸이어야 한다");
        b.terminate_local();
        let mut gone = false;
        for _ in 0..40 {
            let mut st = 0i32;
            if unsafe { libc::waitpid(pid as i32, &mut st, libc::WNOHANG) } == pid as i32 {
                gone = true;
                break;
            }
            std::thread::sleep(std::time::Duration::from_millis(50));
        }
        assert!(gone, "넘겨받은 칸을 닫으면 그 셸이 끝나야 한다");
    }
}

#[cfg(test)]
mod split_tests {
    use super::split_shell;

    #[test]
    fn options_follow_the_shell_and_quotes_keep_spaces() {
        let split = |s: &str| { let (program, args) = split_shell(s); (program, args.join("|")) };
        assert_eq!(split("/bin/zsh"), ("/bin/zsh".into(), String::new()));
        assert_eq!(split(" /bin/zsh -f  -i "), ("/bin/zsh".into(), "-f|-i".into()));
        assert_eq!(split(r#""C:\Program Files\Git\bin\bash.exe" -l"#), (r"C:\Program Files\Git\bin\bash.exe".into(), "-l".into()));
        assert_eq!(split("tmux new -s 'my room' ''"), ("tmux".into(), "new|-s|my room|".into()));
    }
}
