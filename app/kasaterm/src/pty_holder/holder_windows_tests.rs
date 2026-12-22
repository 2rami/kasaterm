//! Windows 시험. 맥의 `cargo check` 는 이 파일을 보지 않는다 — Windows 러너(.github/workflows/pty-holder-windows.yml)가
//! 돌린다. 실행 파일이 있어야 하는 시험(`KASATERM_HOLDER_EXE`)은 그 워크플로가 `--ignored` 로 부른다.

use super::*;
use std::path::{Path, PathBuf};
use std::sync::Mutex;

fn wait_for(what: &str, mut f: impl FnMut() -> bool) {
    let deadline = std::time::Instant::now() + std::time::Duration::from_secs(30);
    while std::time::Instant::now() < deadline {
        if f() {
            return;
        }
        std::thread::sleep(std::time::Duration::from_millis(20));
    }
    panic!("{what}");
}

/// 이 시험 프로세스가 쥐는 프로세스 노릇을 한다 — 칸 ConPTY 의 입력 파이프를 넘길 수 있게 띄운다.
fn act_as_holder() {
    static ONCE: std::sync::Once = std::sync::Once::new();
    ONCE.call_once(|| {
        kasa_pty::set_host_policy(kasa_pty::HostPolicy {
            clipboard: Some(Arc::new(NoClipboard)),
            shared_input: true,
            ..Default::default()
        })
    });
}

fn pipe(tag: &str) -> String {
    format!(r"\\.\pipe\kasaterm-holder-test-{tag}-{}", uuid::Uuid::new_v4().simple())
}

fn serve_on(name: &str) -> Arc<super::super::pipe::PipeListener> {
    let listener = Arc::new(super::super::pipe::PipeListener::bind(name, true).unwrap());
    let accepting = listener.clone();
    std::thread::spawn(move || {
        while let Ok(stream) = accepting.accept() {
            std::thread::spawn(move || serve(stream, &serde_json::json!({})));
        }
    });
    listener
}

fn cmd_process() -> kasa_remote::remote::Held {
    kasa_remote::remote::Held { shell: Some("cmd.exe".into()), shell_pid: None, tty: None, resume_token: None }
}

fn spawn_cmd(pane: &str) -> String {
    let reply = handle(
        "spawn",
        &serde_json::json!({
            "shell": "cmd.exe", "cols": 70, "rows": 12,
            "env": [["KASATERM_PANE_ID", pane], ["PROMPT", "$G"]],
        }),
        &serde_json::json!({}),
    )
    .unwrap();
    reply["id"].as_str().unwrap().to_string()
}

#[test]
fn a_pipe_attached_pane_types_into_the_conpty_and_survives_a_detach() {
    act_as_holder();
    let name = pipe("attach");
    let _listener = serve_on(&name);
    let id = spawn_cmd("%93");
    let held = kasa_pty::lookup_session(&id).unwrap();
    assert!(held.input_handle().is_some(), "쥐는 쪽 칸은 넘길 입력 파이프를 가진다");
    let attach = || {
        super::super::attach_stream(Path::new(&name), "%93", &id, 70, 12, &cmd_process())
            .unwrap()
            .expect("이 쥐는 프로세스는 attach 를 안다")
    };
    let pane = attach();
    pane.send_bytes(b"echo pane=%KASATERM_PANE_ID%\r").unwrap();
    wait_for("키가 ConPTY 에 바로 가고 출력이 파이프로 온다", || pane.visible_text(12).contains("pane=%93"));
    pane.resize(50, 8).unwrap();
    wait_for("앱이 접은 크기를 쥐는 쪽이 따른다", || held.size() == (50, 8));

    drop(pane);
    std::thread::sleep(std::time::Duration::from_millis(300));
    assert!(kasa_pty::kept_sessions().contains(&id), "앱이 떨어져도 셸은 산다");
    held.send_bytes(b"echo while-away\r").unwrap();
    let again = attach();
    wait_for("다시 붙으면 떨어진 사이의 출력까지 화면으로 받는다", || {
        let text = again.visible_text(8);
        text.contains("pane=%93") && text.contains("while-away")
    });
    again.terminate_local();
    wait_for("닫으면 쥐는 쪽 셸이 끝난다", || !kasa_pty::kept_sessions().contains(&id));
    wait_for("셸이 끝나면 붙은 칸도 끝을 받는다", || again.output_closed());
}

/// 물러난 이전 버전(개인 파이프)의 셸은 새 버전의 목록에 `via` 로 보이고, 새 버전에 보낸 닫기가 그 버전에 닿는다.
#[test]
fn a_retired_holders_shells_are_listed_and_closed_through_the_new_one() {
    let elder = pipe("elder");
    let listener = Arc::new(super::super::pipe::PipeListener::bind(&elder, true).unwrap());
    let closed = Arc::new(Mutex::new(Vec::<String>::new()));
    {
        let (listener, closed) = (listener.clone(), closed.clone());
        std::thread::spawn(move || {
            while let Ok(stream) = listener.accept() {
                let closed = closed.clone();
                std::thread::spawn(move || {
                    let mut lines = BufReader::new(stream.try_clone().unwrap());
                    let mut line = String::new();
                    while matches!(lines.read_line(&mut line), Ok(n) if n > 0) {
                        let req: serde_json::Value = serde_json::from_str(&line).unwrap();
                        line.clear();
                        let result = match req["method"].as_str() {
                            Some("list") => {
                                assert_eq!(req["params"]["local"].as_bool(), Some(true), "이전 버전에는 자기 셸만 묻는다");
                                serde_json::json!([{ "id": "held-old", "alive": true, "shell_pid": 7 }])
                            }
                            Some("close") => {
                                closed.lock().unwrap().push(req["params"]["id"].as_str().unwrap().to_string());
                                serde_json::json!({})
                            }
                            _ => serde_json::json!({ "pid": 4242 }),
                        };
                        writeln!(&stream, "{}", serde_json::json!({ "ok": true, "result": result })).unwrap();
                    }
                });
            }
        });
    }
    ELDERS.lock().unwrap().push((elder.clone(), 4242));
    let rows = handle("list", &serde_json::json!({}), &serde_json::json!({})).unwrap();
    let old = rows.as_array().unwrap().iter().find(|r| r["id"] == "held-old").expect("이전 버전의 셸이 보여야 한다").clone();
    assert_eq!(old["via"].as_str(), Some(elder.as_str()));
    assert_eq!(old["holder_pid"].as_u64(), Some(4242));
    let mine = handle("list", &serde_json::json!({ "local": true }), &serde_json::json!({})).unwrap();
    assert!(mine.as_array().unwrap().iter().all(|r| r["id"] != "held-old"), "local 이면 이전 버전을 묻지 않는다");
    handle("close", &serde_json::json!({ "id": "held-old" }), &serde_json::json!({})).unwrap();
    assert_eq!(*closed.lock().unwrap(), vec!["held-old".to_string()]);
    listener.retire();
    wait_for("답 없는 이전 버전은 명부에서 빠진다", || {
        let _ = handle("list", &serde_json::json!({}), &serde_json::json!({}));
        !ELDERS.lock().unwrap().iter().any(|(pipe, _)| pipe == &elder)
    });
}

#[test]
fn the_holder_breaks_away_from_the_apps_job_when_it_may_and_stays_inside_otherwise() {
    use super::super::job::{decide, Breakaway};
    use windows_sys::Win32::System::JobObjects::{
        JOB_OBJECT_LIMIT_BREAKAWAY_OK, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE, JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK,
    };
    assert!(matches!(decide(JOB_OBJECT_LIMIT_BREAKAWAY_OK | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE), Breakaway::Allowed));
    assert!(matches!(decide(JOB_OBJECT_LIMIT_SILENT_BREAKAWAY_OK | JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE), Breakaway::NotNeeded));
    // GitHub 러너의 단계가 이렇다 — 앱이 꺼져도 job 을 연 쪽이 닫기 전까지는 산다.
    assert!(matches!(decide(JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE), Breakaway::Stay));
    assert!(matches!(decide(0), Breakaway::Stay));
}

// ── 실행 파일이 있어야 하는 시험 ──────────────────────────────────────────────────────────────────

fn holder_exe() -> PathBuf {
    PathBuf::from(std::env::var_os("KASATERM_HOLDER_EXE").expect("KASATERM_HOLDER_EXE(빌드한 kasaterm.exe)가 있어야 한다"))
}

fn session_dir(tag: &str) -> PathBuf {
    let dir = std::env::temp_dir().join(format!("kt-holder-{tag}-{}", uuid::Uuid::new_v4().simple()));
    std::fs::create_dir_all(&dir).unwrap();
    dir
}

fn hello(control: &Path) -> Option<serde_json::Value> {
    super::super::request_within(control, "hello", serde_json::json!({}), std::time::Duration::from_secs(2)).ok()
}

fn wait_hello(control: &Path, pid: u32) -> serde_json::Value {
    let mut got = None;
    wait_for("쥐는 프로세스가 제어 파이프에 답해야 한다", || {
        got = hello(control).filter(|h| h["pid"].as_u64() == Some(u64::from(pid)));
        got.is_some()
    });
    got.unwrap()
}

fn spawn_over(control: &Path, pane: &str) -> serde_json::Value {
    super::super::request_within(
        control,
        "spawn",
        serde_json::json!({
            "shell": "cmd.exe", "cols": 80, "rows": 12,
            "env": [["KASATERM_PANE_ID", pane], ["PROMPT", "$G"]],
        }),
        std::time::Duration::from_secs(20),
    )
    .unwrap()
}

fn attach_over(endpoint: &Path, pane: &str, row: &serde_json::Value) -> Arc<kasa_pty::PtySession> {
    super::super::attach_stream(endpoint, pane, row["id"].as_str().unwrap(), 80, 12, &super::super::held_process(row))
        .unwrap_or_else(|e| panic!("{} 로 {pane} 에 붙지 못했다: {e:#}", endpoint.display()))
        .expect("attach 를 안다")
}

struct Reap(Vec<std::process::Child>);

impl Drop for Reap {
    fn drop(&mut self) {
        for child in &mut self.0 {
            let _ = child.kill();
            let _ = child.wait();
        }
    }
}

#[test]
#[ignore = "빌드한 kasaterm.exe(KASATERM_HOLDER_EXE)가 있어야 한다 — Windows 워크플로가 돌린다"]
fn the_holder_process_outlives_its_app_and_leaves_the_installed_exe_free() {
    let src = holder_exe();
    let dir = session_dir("e2e");
    let control = dir.join("pty-holder.sock");
    let exe = super::super::holder_bin::prepare(&dir, &src).unwrap();
    assert!(exe.starts_with(&dir), "판별 복사본으로 돈다: {}", exe.display());
    let mut reap = Reap(Vec::new());
    reap.0.push(super::super::spawn_holder(&exe, &control, false).unwrap());
    let first_pid = reap.0[0].id();
    let first = wait_hello(&control, first_pid);
    assert_eq!(first["generations"].as_u64(), Some(1), "Windows 쥐는 프로세스는 세대를 쌓는다");
    assert!(first["handoff"].is_null(), "의사 콘솔을 넘기는 척하지 않는다");

    // 설치본이 잠기지 않았다 — MSI 가 바꿀 수 있다.
    let moved = src.with_extension("exe.moved");
    std::fs::rename(&src, &moved).expect("쥐는 프로세스가 도는 동안에도 설치본을 옮길 수 있어야 한다");
    std::fs::rename(&moved, &src).unwrap();

    // 앱이 떨어졌다 붙어도 같은 셸.
    let row = spawn_over(&control, "%71");
    let shell_pid = row["shell_pid"].as_u64().unwrap();
    let pane = attach_over(&control, "%71", &row);
    pane.send_bytes(b"set MARK=e2e-71\r").unwrap();
    pane.send_bytes(b"echo mark-%MARK%\r").unwrap();
    wait_for("붙은 칸이 셸에 닿는다", || pane.visible_text(12).contains("mark-e2e-71"));
    drop(pane);
    std::thread::sleep(std::time::Duration::from_millis(300));
    let again = attach_over(&control, "%71", &row);
    again.send_bytes(b"echo still-%MARK%\r").unwrap();
    wait_for("다시 붙어도 같은 셸이다", || again.visible_text(12).contains("still-e2e-71"));
    drop(again);
    let listed = super::super::request(&control, "list", serde_json::json!({})).unwrap();
    assert!(listed.as_array().unwrap().iter().any(|r| r["shell_pid"].as_u64() == Some(shell_pid)));

    // 버전 전환: 새 버전이 공용 이름을 잇고, 옛 셸은 이전 버전에 남아 개인 파이프로 붙는다.
    reap.0.push(super::super::spawn_holder(&exe, &control, true).unwrap());
    let second_pid = reap.0[1].id();
    wait_hello(&control, second_pid);
    let listed = super::super::request(&control, "list", serde_json::json!({})).unwrap();
    let old = listed.as_array().unwrap().iter().find(|r| r["id"] == row["id"]).expect("이전 버전의 셸이 새 버전 목록에 보인다").clone();
    assert_eq!(old["holder_pid"].as_u64(), Some(u64::from(first_pid)));
    let via = PathBuf::from(old["via"].as_str().expect("이전 버전의 개인 파이프"));
    let elder_pane = attach_over(&via, "%71", &old);
    elder_pane.send_bytes(b"echo elder-%MARK%\r").unwrap();
    wait_for("이전 버전의 셸에 개인 파이프로 붙는다", || elder_pane.visible_text(12).contains("elder-e2e-71"));
    let fresh = spawn_over(&control, "%72");
    let mine = super::super::request_within(&control, "list", serde_json::json!({ "local": true }), std::time::Duration::from_secs(5)).unwrap();
    assert!(mine.as_array().unwrap().iter().any(|r| r["id"] == fresh["id"]), "새 칸은 새 버전이 맡는다");
    super::super::request(&control, "close", serde_json::json!({ "id": row["id"] })).unwrap();
    wait_for("새 버전에 보낸 닫기가 이전 버전의 셸을 끝낸다", || elder_pane.output_closed());

    // 쥐는 프로세스가 죽으면 붙은 칸이 끝을 받는다(앱은 이것으로 그 칸을 다시 세운다).
    let fresh_pane = attach_over(&control, "%72", &fresh);
    fresh_pane.send_bytes(b"echo alive\r").unwrap();
    wait_for("새 버전의 칸이 산다", || fresh_pane.visible_text(12).contains("alive"));
    reap.0[1].kill().unwrap();
    let _ = reap.0[1].wait();
    wait_for("쥐는 프로세스가 죽으면 붙은 칸이 끝난다", || fresh_pane.output_closed());
    assert!(hello(&control).is_none_or(|h| h["pid"].as_u64() != Some(u64::from(second_pid))), "죽은 버전은 답하지 않는다");
    drop(reap);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 같은 기계에서 직접 쥔 칸과 붙은 칸을 같은 틀로 잰다(macOS 표와 같은 항목). 결과는 표준 오류로 낸다.
#[test]
#[ignore = "빌드한 kasaterm.exe(KASATERM_HOLDER_EXE)가 있어야 한다 — Windows 워크플로가 돌린다"]
fn held_and_direct_panes_measured_with_the_same_rig() {
    // 직접 쥔 칸도 쥐는 프로세스와 같은 ConPTY 여야 견줄 수 있다 — 이 시험 실행 파일 옆 `conpty\` 가 있으면 동봉 버전을 싣는다
    // (쥐는 프로세스는 `KASATERM_HOLDER_EXE` 옆의 것을 복사해 싣는다).
    crate::bootstrap::preload_bundled_conpty();
    let src = holder_exe();
    let dir = session_dir("bench");
    let control = dir.join("pty-holder.sock");
    let exe = super::super::holder_bin::prepare(&dir, &src).unwrap();
    let reap = Reap(vec![super::super::spawn_holder(&exe, &control, false).unwrap()]);
    let holder_pid = reap.0[0].id();
    wait_hello(&control, holder_pid);
    let big = dir.join("big.txt");
    {
        let line = "0123456789abcdefghijklmnopqrstuvwxyzABCDEFGHIJKLMNOPQRSTUVWXYZ-0123456789\r\n";
        let mut file = std::io::BufWriter::new(std::fs::File::create(&big).unwrap());
        for _ in 0..(8 * 1024 * 1024 / line.len()) {
            file.write_all(line.as_bytes()).unwrap();
        }
    }
    let direct = Arc::new(
        kasa_pty::PtySession::start(kasa_pty::PtyOptions {
            shell: Some("cmd.exe".into()),
            cols: 100,
            rows: 30,
            env: vec![("PROMPT".into(), "$G".into())],
            pane_id: "%bench-direct".into(),
            ..Default::default()
        })
        .unwrap(),
    );
    let row = spawn_over(&control, "%bench-held");
    let held = super::super::attach_stream(&control, "%bench-held", row["id"].as_str().unwrap(), 100, 30, &super::super::held_process(&row))
        .unwrap()
        .unwrap();
    let mut report = Vec::new();
    for (label, pane, other) in [("직접 쥔 칸", &direct, None), ("붙은 칸", &held, Some(holder_pid))] {
        report.push(format!("{label}: {}", measure(pane, other, &big)));
    }
    let conpty = if kasa_pty::bundled_conpty_loaded() { "동봉 ConPTY" } else { "시스템 ConPTY" };
    eprintln!("\n[pty-holder bench] {conpty}\n{}\n", report.join("\n"));
    drop(reap);
    let _ = std::fs::remove_dir_all(&dir);
}

/// 받은 바이트와, 거기서 표식을 찾을 때 이미 훑은 자리. 매번 처음부터 훑으면 잠금이 길어져 tap 채널(64조각)이 넘치고,
/// 그러면 kasa-pty 가 그 구독을 끊는다(러너 실측: 2만 줄 출력에서 끝 표식이 영영 안 왔다).
struct Seen(Arc<Mutex<Vec<u8>>>);

impl Seen {
    fn len(&self) -> usize {
        self.0.lock().unwrap().len()
    }

    /// `from` 뒤에 `needle` 이 왔나. `cursor` 앞은 다시 훑지 않는다.
    fn has(&self, from: usize, cursor: &mut usize, needle: &[u8]) -> bool {
        let seen = self.0.lock().unwrap();
        let start = (*cursor).saturating_sub(needle.len().saturating_sub(1)).max(from);
        let hit = seen.get(start..).is_some_and(|tail| tail.windows(needle.len()).any(|w| w == needle));
        *cursor = seen.len();
        hit
    }
}

/// 키 에코(p50·p95)·출력 몰아치기·CPU. 에코는 PowerShell 이 키 하나를 읽을 때마다 `[키]` 한 줄을 돌려주는 틀이다.
fn measure(pane: &Arc<kasa_pty::PtySession>, holder: Option<u32>, big: &Path) -> String {
    let taps = pane.tap_bytes();
    let seen = Seen(Arc::new(Mutex::new(Vec::new())));
    {
        let seen = seen.0.clone();
        std::thread::spawn(move || {
            while let Ok(bytes) = taps.recv() {
                seen.lock().unwrap().extend_from_slice(&bytes);
            }
        });
    }
    let wait = |from: usize, needle: &[u8], limit: std::time::Duration, nap: std::time::Duration| {
        let (start, mut cursor) = (std::time::Instant::now(), from);
        while !seen.has(from, &mut cursor, needle) {
            assert!(start.elapsed() < limit, "{} 가 안 온다: {:?}", String::from_utf8_lossy(needle), tail(&seen));
            std::thread::sleep(nap);
        }
    };
    // `q` 로 끝낸다 — ReadKey 중인 PowerShell 은 Ctrl+C 로 안 끝났다(러너 실측: 뒤에 친 명령이 모두 키로 읽혔다).
    pane.send_bytes(b"powershell -NoProfile -NonInteractive -Command \"while(($k=[Console]::ReadKey($true)).KeyChar -ne 'q'){[Console]::Write('['+$k.KeyChar+']'+[char]10)}\"\r").unwrap();
    wait_for("에코 틀이 서야 한다", || {
        let from = seen.len();
        pane.send_bytes(b"a").unwrap();
        std::thread::sleep(std::time::Duration::from_millis(300));
        seen.has(from, &mut from.clone(), b"[a]")
    });
    std::thread::sleep(std::time::Duration::from_millis(300));
    let mut echoes = Vec::new();
    for i in 0..200 {
        let key = [b"xyzw"[i % 4]];
        let needle = [b"[", &key[..], b"]"].concat();
        let from = seen.len();
        let start = std::time::Instant::now();
        pane.send_bytes(&key).unwrap();
        wait(from, &needle, std::time::Duration::from_secs(5), std::time::Duration::from_micros(200));
        echoes.push(start.elapsed().as_secs_f64() * 1000.0);
        std::thread::sleep(std::time::Duration::from_millis(5));
    }
    echoes.sort_by(f64::total_cmp);
    let pct = |p: f64| echoes[((echoes.len() as f64 - 1.0) * p).round() as usize];
    pane.send_bytes(b"q").unwrap();
    std::thread::sleep(std::time::Duration::from_millis(1000));
    let run = |line: String, done: &[u8]| {
        let from = seen.len();
        let cpu = cpu_ms(holder);
        let start = std::time::Instant::now();
        pane.send_bytes(line.as_bytes()).unwrap();
        wait(from, done, std::time::Duration::from_secs(300), std::time::Duration::from_millis(1));
        (start.elapsed().as_millis(), cpu_ms(holder) - cpu)
    };
    // 끝 표식은 친 명령줄의 되울림에 안 걸리게 `^` 로 가른다(cmd 가 지우고 낸다).
    let (yes_ms, yes_cpu) = run("for /L %i in (1,1,20000) do @echo y\r@echo DONE^-Y1\r".into(), b"DONE-Y1");
    let (cat_ms, cat_cpu) = run(format!("type \"{}\" & echo DONE^-C1\r", big.display()), b"DONE-C1");
    format!(
        "키 에코 p50 {:.2}ms p95 {:.2}ms · echo 2만 줄 {yes_ms}ms(CPU {yes_cpu}ms) · type 8MB {cat_ms}ms(CPU {cat_cpu}ms)",
        pct(0.5),
        pct(0.95)
    )
}

fn tail(seen: &Seen) -> String {
    let seen = seen.0.lock().unwrap();
    String::from_utf8_lossy(&seen[seen.len().saturating_sub(300)..]).into_owned()
}

/// 이 프로세스(앱 자리)와, 있으면 쥐는 프로세스의 CPU 시간 합(ms).
fn cpu_ms(holder: Option<u32>) -> u128 {
    use windows_sys::Win32::Foundation::{CloseHandle, FILETIME};
    use windows_sys::Win32::System::Threading::{GetCurrentProcess, GetProcessTimes, OpenProcess, PROCESS_QUERY_LIMITED_INFORMATION};
    let times = |process| {
        let zero = FILETIME { dwLowDateTime: 0, dwHighDateTime: 0 };
        let (mut a, mut b, mut kernel, mut user) = (zero, zero, zero, zero);
        if unsafe { GetProcessTimes(process, &mut a, &mut b, &mut kernel, &mut user) } == 0 {
            return 0;
        }
        let ticks = |t: FILETIME| (u128::from(t.dwHighDateTime) << 32) | u128::from(t.dwLowDateTime);
        (ticks(kernel) + ticks(user)) / 10_000
    };
    let mut total = times(unsafe { GetCurrentProcess() });
    if let Some(pid) = holder {
        let process = unsafe { OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid) };
        if !process.is_null() {
            total += times(process);
            unsafe { CloseHandle(process) };
        }
    }
    total
}
