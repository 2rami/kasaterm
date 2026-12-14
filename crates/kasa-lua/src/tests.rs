use super::*;
use std::sync::Mutex;

#[derive(Default)]
struct FakeHost {
    calls: Mutex<Vec<(String, Value)>>,
    cli: Mutex<Vec<Vec<String>>>,
    toasts: Mutex<Vec<String>>,
    events: Mutex<Vec<Value>>,
}

impl Host for FakeHost {
    fn call(&self, method: &str, params: Value) -> Result<Value, CallError> {
        if method == EVENTS_METHOD {
            let evs: Vec<Value> = std::mem::take(&mut *self.events.lock().unwrap());
            if evs.is_empty() {
                std::thread::sleep(Duration::from_millis(20));
            }
            return Ok(json!({"events": evs, "last": 1}));
        }
        self.calls.lock().unwrap().push((method.to_string(), params));
        match method {
            "surface.split" => Ok(json!({"surface": {"id": "%9"}})),
            "surface.peek" => Ok(json!({"text": "hello"})),
            "boom" => Err(CallError { code: -32603, message: "망가짐".into() }),
            _ => Ok(json!({"ok": true})),
        }
    }
    fn cli(&self, args: &[String]) -> Result<Value, String> {
        self.cli.lock().unwrap().push(args.to_vec());
        Ok(json!({"ok": true, "code": 0}))
    }
    fn toast(&self, text: &str) {
        self.toasts.lock().unwrap().push(text.into());
    }
}

fn dir(tag: &str) -> PathBuf {
    let d = std::env::temp_dir().join(format!("kasa-lua-test-{}-{tag}", std::process::id()));
    let _ = std::fs::remove_dir_all(&d);
    std::fs::create_dir_all(&d).unwrap();
    d
}

fn start(d: &Path) -> (Config, Arc<FakeHost>, mpsc::Receiver<Report>) {
    let host = Arc::new(FakeHost::default());
    let (tx, rx) = mpsc::channel();
    let config = Config::start(host.clone(), d.to_path_buf(), Box::new(move |r: Report| {
        let _ = tx.send(r.clone());
        r
    }));
    (config, host, rx)
}

fn first(rx: &mpsc::Receiver<Report>) -> Report {
    rx.recv_timeout(Duration::from_secs(5)).unwrap()
}

#[test]
fn bindings_and_settings_load_with_bad_calls_skipped_and_located() {
    let d = dir("bind");
    std::fs::write(d.join("init.lua"), concat!(
        "kasa.bind(\"cmd+shift+d\", \"pane.split\", { direction = \"down\" })\n",
        "kasa.bind({ \"cmd+k\" }, \"pane.split\")\n",
        "kasa.bind(\"cmd+j\", function(ctx) kasa.pane.split{ pane = ctx.pane } end, { desc = \"쪼개기\" })\n",
        "kasa.bind(\"cmd+u\", \"pane.fly\")\n",
        "kasa.set(\"cursor.shape\", \"bar\")\n",
        "kasa.bind(\"j\", \"room.new\")\n",
    )).unwrap();
    let (_config, _host, rx) = start(&d);
    let r = first(&rx);
    assert!(r.exists && !r.fatal);
    assert_eq!(r.bindings.len(), 2);
    assert_eq!(r.bindings[0].target, Target::Action { name: "pane.split".into(), args: json!({"direction": "down"}) });
    assert!(matches!(r.bindings[1].target, Target::Function { id } if id > 0));
    assert_eq!(r.bindings[1].desc.as_deref(), Some("쪼개기"));
    assert_eq!(r.bindings[1].source, "init.lua:3");
    assert_eq!(r.settings[0].key, "cursor.shape");
    assert_eq!(r.settings[0].source, "init.lua:5");
    let errors: Vec<&str> = r.errors().map(|p| p.text.as_str()).collect();
    assert_eq!(errors.len(), 3, "{errors:?}");
    assert!(errors[0].starts_with("init.lua:2: kasa.bind: 키는 글자"), "{errors:?}");
    assert!(errors[1].starts_with("init.lua:4: kasa.bind: 모르는 동작"), "{errors:?}");
    assert!(errors[2].starts_with("init.lua:6: kasa.bind:"), "{errors:?}");
}

#[test]
fn bound_function_runs_on_the_lua_thread_with_the_pressed_pane() {
    let d = dir("fire");
    std::fs::write(d.join("init.lua"), concat!(
        "kasa.bind(\"cmd+d\", function(ctx)\n",
        "  local new = kasa.pane.split{ pane = ctx.pane }\n",
        "  kasa.pane.launch(new, \"cargo test\")\n",
        "end)\n",
    )).unwrap();
    let (config, host, rx) = start(&d);
    let r = first(&rx);
    let Target::Function { id } = r.bindings[0].target else { panic!() };
    config.fire(id, json!({"pane": "%3"}));
    let until = Instant::now() + Duration::from_secs(5);
    while host.calls.lock().unwrap().len() < 2 && Instant::now() < until {
        std::thread::sleep(Duration::from_millis(10));
    }
    let calls = host.calls.lock().unwrap().clone();
    assert_eq!(calls[0], ("surface.split".into(), json!({"from": "%3", "direction": "right", "focus": false})));
    assert_eq!(calls[1], ("surface.launch".into(), json!({"surface_id": "%9", "command": "cargo test"})));
}

#[test]
fn broken_reload_keeps_the_previous_config_and_reports_the_line() {
    let d = dir("reload");
    std::fs::write(d.join("init.lua"), "kasa.bind(\"cmd+d\", \"room.new\")\n").unwrap();
    let (config, _host, rx) = start(&d);
    assert_eq!(first(&rx).bindings.len(), 1);
    std::fs::write(d.join("init.lua"), "kasa.bind(\"cmd+d\", \"room.new\")\nlocal x = = 1\n").unwrap();
    let r = config.reload(Duration::from_secs(5)).unwrap();
    assert!(r.fatal);
    assert!(r.errors().next().unwrap().text.starts_with("init.lua:2:"), "{:?}", r.problems);
    let _ = first(&rx);
    std::fs::write(d.join("init.lua"), "error('그만', 0)").unwrap();
    let r = config.reload(Duration::from_secs(5)).unwrap();
    assert!(r.fatal && r.errors().next().unwrap().text == "그만");
    std::fs::remove_file(d.join("init.lua")).unwrap();
    let r = config.reload(Duration::from_secs(5)).unwrap();
    assert!(!r.exists && !r.fatal && r.bindings.is_empty());
}

#[test]
fn runaway_loops_hit_the_time_limit_even_through_pcall() {
    let d = dir("limit");
    std::fs::write(d.join("init.lua"), "while true do pcall(function() while true do end end) end").unwrap();
    let (_config, _host, rx) = start(&d);
    let started = Instant::now();
    let r = first(&rx);
    assert!(r.fatal);
    assert!(r.errors().next().unwrap().text.contains("시간 상한"), "{:?}", r.problems);
    assert!(started.elapsed() < Duration::from_secs(5));
}

#[test]
fn app_calls_are_refused_while_loading_and_lua_methods_always() {
    let d = dir("loading");
    std::fs::write(d.join("init.lua"), concat!(
        "local r, e = kasa.call('surface.list')\n",
        "assert(r == nil and e:find('불러오는 동안'))\n",
    )).unwrap();
    let (_config, host, rx) = start(&d);
    assert!(!first(&rx).fatal);
    assert!(host.calls.lock().unwrap().is_empty());
    let scripts = Scripts::new(host.clone(), d.clone());
    let out = run(&scripts, "local r, e = kasa.call('config.reload') return e");
    assert!(out["result"].as_str().unwrap().contains("Lua 안에서는"), "{out}");
}

#[test]
fn require_reads_only_the_config_folder() {
    let d = dir("require");
    std::fs::create_dir_all(d.join("sub")).unwrap();
    std::fs::write(d.join("sub/keys.lua"), "return { n = 7 }").unwrap();
    std::fs::write(d.join("init.lua"), concat!(
        "assert(require('sub.keys').n == 7)\n",
        "assert(not pcall(require, '../etc/passwd'))\n",
        "assert(io == nil and dofile == nil and loadfile == nil and os.execute == nil and os.getenv == nil)\n",
        "assert(load(string.dump and 'return 1' or 'return 1')() == 1)\n",
    )).unwrap();
    let (_config, _host, rx) = start(&d);
    let r = first(&rx);
    assert!(!r.fatal && r.problems.is_empty(), "{:?}", r.problems);
}

fn run(scripts: &Scripts, source: &str) -> Value {
    let id = scripts.run(RunRequest {
        source: source.into(), name: "-e".into(), args: json!({"n": 2}), machine: None, here: Some("%1".into()), max_life: None,
    }).unwrap();
    let mut since = 0;
    let mut lines = Vec::new();
    loop {
        let r = scripts.poll(id, since, Duration::from_secs(5)).unwrap();
        since = r["next"].as_u64().unwrap() as usize;
        lines.extend(r["lines"].as_array().unwrap().iter().cloned());
        if !r["done"].is_null() {
            let mut done = r["done"].clone();
            done["lines"] = json!(lines);
            return done;
        }
    }
}

#[test]
fn scripts_return_values_print_and_wait_for_timers() {
    let d = dir("script");
    let host = Arc::new(FakeHost::default());
    let scripts = Scripts::new(host.clone(), d);
    let out = run(&scripts, "print('hi', kasa.args.n, kasa.here) return { tabs = {1, 2} }");
    assert_eq!(out["result"], json!({"tabs": [1, 2]}));
    assert_eq!(out["lines"], json!(["hi\t2\t%1"]));
    let out = run(&scripts, "local n = 0 kasa.timer(0.05, function() n = n + 1 print(n) if n == 3 then kasa.stop(4) end end)");
    assert_eq!(out["lines"], json!(["1", "2", "3"]));
    assert_eq!(out["code"], json!(4));
    let out = run(&scripts, "error('없다', 0)");
    assert_eq!((out["ok"].clone(), out["error"].clone()), (json!(false), json!("없다")));
    let out = run(&scripts, "local t = kasa.after(0.05, function() print('x') end) t:cancel() return 1");
    assert_eq!(out["lines"], json!([]));
    assert!(run(&scripts, "kasa.set('a', 1)")["code"] == json!(0));
}

#[test]
fn script_handlers_receive_events_and_stop_when_asked() {
    let d = dir("events");
    let host = Arc::new(FakeHost::default());
    host.events.lock().unwrap().push(json!({"seq": 1, "kind": "pane.exited", "pane": "%2"}));
    host.events.lock().unwrap().push(json!({"seq": 2, "kind": "pane.command_finished", "pane": "%2", "exit_code": 3}));
    let scripts = Scripts::new(host.clone(), d);
    let out = run(&scripts, concat!(
        "kasa.on('pane.command_finished', function(ev) print(ev.pane, ev.exit_code) kasa.stop(ev.exit_code) end)\n",
        "kasa.on('*', function(ev) print(ev.kind) end)\n",
    ));
    assert_eq!(out["lines"], json!(["pane.exited", "%2\t3"]));
    assert_eq!(out["code"], json!(3));
}

#[test]
fn stopping_a_script_ends_its_handlers() {
    let d = dir("stop");
    let scripts = Scripts::new(Arc::new(FakeHost::default()), d);
    let id = scripts.run(RunRequest {
        source: "kasa.timer(1, function() end)".into(), name: "-e".into(), args: json!({}), machine: None, here: None, max_life: None,
    }).unwrap();
    let first = scripts.poll(id, 0, Duration::from_millis(50)).unwrap();
    assert!(first["done"].is_null(), "{first}");
    assert!(scripts.stop(id));
    let r = scripts.poll(id, 0, Duration::from_secs(5)).unwrap();
    assert_eq!(r["done"]["code"], json!(0));
}

#[test]
fn wrappers_pass_through_cli_and_machine() {
    let d = dir("cli");
    let host = Arc::new(FakeHost::default());
    let scripts = Scripts::new(host.clone(), d);
    let id = scripts.run(RunRequest {
        source: "kasa.summon{ brief = '테스트 고쳐', new_room = '빌드' } kasa.tell('%3@mini', '안녕') kasa.room.new{}".into(),
        name: "-e".into(), args: json!({}), machine: Some("mini".into()), here: None, max_life: None,
    }).unwrap();
    assert!(!scripts.poll(id, 0, Duration::from_secs(5)).unwrap()["done"].is_null());
    let cli = host.cli.lock().unwrap().clone();
    assert_eq!(cli[0], ["summon", "--machine", "mini", "--new-room", "빌드", "테스트 고쳐"]);
    assert_eq!(cli[1], ["tell", "%3@mini", "안녕"]);
    assert_eq!(cli[2], ["window-new", "--on", "mini"]);
}

/// 래퍼가 부르는 메서드가 진짜 디스패처에 있는지, 래퍼가 문서에 다 실렸는지.
#[test]
fn wrappers_match_the_dispatcher_and_the_docs() {
    use kasa_socket::backend::{Backend, SplitDirection, SurfaceInfo, WorkspaceInfo};
    struct Stub;
    impl Backend for Stub {
        fn list_workspaces(&self) -> anyhow::Result<Vec<WorkspaceInfo>> { Ok(vec![]) }
        fn current_workspace(&self) -> anyhow::Result<Option<WorkspaceInfo>> { Ok(None) }
        fn list_surfaces(&self) -> anyhow::Result<Vec<SurfaceInfo>> { Ok(vec![]) }
        fn focus_surface(&self, _: &str) -> anyhow::Result<()> { Ok(()) }
        fn split_surface(&self, _: SplitDirection, _: bool, _: Option<&str>) -> anyhow::Result<SurfaceInfo> { anyhow::bail!("stub") }
        fn send_text(&self, _: Option<&str>, _: &str) -> anyhow::Result<()> { Ok(()) }
        fn send_key(&self, _: Option<&str>, _: &str) -> anyhow::Result<()> { Ok(()) }
    }
    let prelude = include_str!("prelude.lua");
    let docs = include_str!("../../../docs/lua.md");
    let mut methods = Vec::new();
    for part in prelude.split("call(\"").skip(1) {
        methods.push(part.split('"').next().unwrap().to_string());
    }
    assert!(methods.len() >= 12, "{methods:?}");
    for method in &methods {
        let reply = kasa_socket::methods::dispatch(&Stub, kasa_socket::Request { id: json!(1), method: method.clone(), params: json!({}) });
        assert!(reply.error.as_ref().is_none_or(|e| e.code != METHOD_NOT_FOUND), "{method} 가 디스패처에 없다");
    }
    let mut wrappers = Vec::new();
    for line in prelude.lines() {
        if let Some(rest) = line.strip_prefix("function ") {
            wrappers.push(rest.split('(').next().unwrap().to_string());
        }
    }
    for name in wrappers.iter().map(String::as_str).chain(["kasa.call", "kasa.cli", "kasa.bind", "kasa.set", "kasa.on", "kasa.after", "kasa.timer", "kasa.toast", "kasa.stop", "kasa.json.encode"]) {
        assert!(docs.contains(&format!("`{name}")), "docs/lua.md 에 {name} 가 없다");
    }
    for action in ACTIONS {
        assert!(docs.contains(&format!("`{action}`")), "docs/lua.md 에 동작 {action} 가 없다");
    }
}
