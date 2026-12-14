//! Lua 상태 하나(init.lua 한 번 불러온 것, 또는 `do` 스크립트 하나)와 그 위의 `kasa` 표.
//!
//! 상태는 만든 스레드에서만 산다(mlua `Lua` 는 스레드를 넘지 않는다). 앱 GUI 스레드는 이 스레드에
//! 메시지만 보내고 기다리지 않으므로, Lua 가 멈춰도 화면은 멈추지 않는다.

use crate::{convert, keys, Binding, CallError, Host, Problem, Setting, Target};
use mlua::{Function, HookTriggers, Lua, LuaOptions, MultiValue, RegistryKey, StdLib, Table, Value as LuaValue, VmState};
use serde_json::{json, Value};
use std::cell::{Cell, RefCell};
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::rc::Rc;
use std::sync::Arc;
use std::time::{Duration, Instant};

pub(crate) const LOAD_LIMIT: Duration = Duration::from_secs(3);
pub(crate) const CALLBACK_LIMIT: Duration = Duration::from_secs(3);
pub(crate) const SCRIPT_LIMIT: Duration = Duration::from_secs(30);
const MEMORY_LIMIT: usize = 64 << 20;
const PRELUDE: &str = include_str!("prelude.lua");
// `kasa.stop` 이 오류처럼 풀려 나오는 것을 진짜 오류와 가르는 표식.
const STOP_MARK: &str = "\u{1}kasa.stop";

#[derive(Clone)]
pub(crate) enum Kind {
    Config,
    Script { args: Value, machine: Option<String>, here: Option<String> },
}

pub(crate) struct Timer {
    pub due: Instant,
    pub every: Option<Duration>,
    pub func: RegistryKey,
}

struct St {
    kind: Kind,
    loading: bool,
    bindings: Vec<Binding>,
    settings: Vec<Setting>,
    fns: HashMap<u64, RegistryKey>,
    handlers: Vec<(String, RegistryKey)>,
    timers: HashMap<u64, Timer>,
    next_id: u64,
    problems: Vec<Problem>,
    stop: Option<i32>,
    dir: PathBuf,
}

pub(crate) struct Program {
    lua: Lua,
    st: Rc<RefCell<St>>,
    deadline: Rc<Cell<(Instant, Duration)>>,
}

/// 줄 하나를 내보낼 곳: init.lua 는 앱 로그, 스크립트는 `do` 를 부른 터미널.
pub(crate) type Out = Arc<dyn Fn(&str) + Send + Sync>;

fn rt(msg: impl std::fmt::Display) -> mlua::Error {
    mlua::Error::runtime(msg)
}

/// 사람이 읽을 오류 한 줄. mlua 의 콜백 감싸기·역추적을 걷고 `init.lua:3: …` 만 남긴다.
pub(crate) fn describe(error: &mlua::Error) -> String {
    match error {
        mlua::Error::CallbackError { cause, .. } => describe(cause),
        mlua::Error::RuntimeError(m) | mlua::Error::MemoryError(m) => m.lines().next().unwrap_or("").to_string(),
        mlua::Error::SyntaxError { message, .. } => message.clone(),
        mlua::Error::WithContext { cause, .. } => describe(cause),
        other => other.to_string().lines().next().unwrap_or("").to_string(),
    }
}

impl Program {
    pub(crate) fn new(kind: Kind, host: Arc<dyn Host>, dir: &Path, out: Out) -> mlua::Result<Self> {
        let libs = StdLib::COROUTINE | StdLib::TABLE | StdLib::STRING | StdLib::MATH | StdLib::UTF8 | StdLib::OS;
        let lua = Lua::new_with(libs, LuaOptions::new())?;
        lua.set_memory_limit(MEMORY_LIMIT)?;
        let st = Rc::new(RefCell::new(St {
            kind: kind.clone(),
            loading: true,
            bindings: Vec::new(),
            settings: Vec::new(),
            fns: HashMap::new(),
            handlers: Vec::new(),
            timers: HashMap::new(),
            next_id: 1,
            problems: Vec::new(),
            stop: None,
            dir: dir.to_path_buf(),
        }));
        let deadline = Rc::new(Cell::new((Instant::now() + LOAD_LIMIT, LOAD_LIMIT)));
        // 코루틴도 같은 상한을 지게 전역 훅으로 단다. 한 번 넘으면 다음 검사마다 다시 터지므로
        // pcall 로 삼켜도 바깥 고리에서 결국 풀려 나온다.
        let d = deadline.clone();
        lua.set_global_hook(HookTriggers::new().every_nth_instruction(4096), move |_, _| {
            let (until, limit) = d.get();
            if Instant::now() > until {
                return Err(rt(format!("시간 상한 {}초를 넘어 멈췄다", limit.as_secs())));
            }
            Ok(VmState::Continue)
        })?;
        let program = Program { lua, st, deadline };
        program.install(host, out)?;
        Ok(program)
    }

    fn arm(&self, limit: Duration) {
        self.deadline.set((Instant::now() + limit, limit));
    }

    /// 파일 맨 위에서 아래로 한 번. 돌려준 값은 스크립트의 답이 된다.
    pub(crate) fn run_main(&self, source: &str, name: &str, limit: Duration) -> Result<Value, String> {
        self.arm(limit);
        let result = self.lua.load(source).set_name(format!("={name}")).call::<LuaValue>(());
        self.st.borrow_mut().loading = false;
        match result {
            Ok(v) => convert::from_lua(v).map_err(|e| describe(&e)),
            Err(e) if self.stopped(&e) => Ok(Value::Null),
            Err(e) => Err(describe(&e)),
        }
    }

    fn stopped(&self, e: &mlua::Error) -> bool {
        self.st.borrow().stop.is_some() && describe(e).contains(STOP_MARK)
    }

    /// 손잡이 하나를 부른다. 실패는 문구로 돌려주고 상태는 산 채로 둔다.
    fn callback(&self, key: &RegistryKey, arg: &Value) -> Result<(), String> {
        let func: Function = self.lua.registry_value(key).map_err(|e| describe(&e))?;
        let arg = convert::to_lua(&self.lua, arg).map_err(|e| describe(&e))?;
        self.arm(CALLBACK_LIMIT);
        match func.call::<()>(arg) {
            Ok(()) => Ok(()),
            Err(e) if self.stopped(&e) => Ok(()),
            Err(e) => Err(describe(&e)),
        }
    }

    pub(crate) fn fire(&self, id: u64, ctx: &Value) -> Result<(), String> {
        let key = {
            let st = self.st.borrow();
            match st.fns.get(&id) {
                Some(k) => self.lua.registry_value::<Function>(k).and_then(|f| self.lua.create_registry_value(f)),
                None => return Ok(()),
            }
        }
        .map_err(|e| describe(&e))?;
        self.callback(&key, ctx)
    }

    pub(crate) fn event(&self, ev: &Value) -> Vec<String> {
        let kind = ev.get("kind").and_then(Value::as_str).unwrap_or("");
        let keys: Vec<RegistryKey> = {
            let st = self.st.borrow();
            st.handlers
                .iter()
                .filter(|(want, _)| want == "*" || want == kind)
                .filter_map(|(_, k)| self.lua.registry_value::<Function>(k).and_then(|f| self.lua.create_registry_value(f)).ok())
                .collect()
        };
        let mut errors = Vec::new();
        for k in &keys {
            if self.st.borrow().stop.is_some() {
                break;
            }
            errors.extend(self.callback(k, ev).err());
        }
        errors
    }

    pub(crate) fn next_due(&self) -> Option<Instant> {
        self.st.borrow().timers.values().map(|t| t.due).min()
    }

    /// 때가 된 타이머를 돌린다. 반복 타이머는 다음 때를 잡고, 한 번짜리는 지운다.
    pub(crate) fn run_due(&self, now: Instant) -> Vec<String> {
        let due: Vec<u64> = {
            let st = self.st.borrow();
            let mut ids: Vec<(Instant, u64)> = st.timers.iter().filter(|(_, t)| t.due <= now).map(|(id, t)| (t.due, *id)).collect();
            ids.sort();
            ids.into_iter().map(|(_, id)| id).collect()
        };
        let mut errors = Vec::new();
        for id in due {
            let key = {
                let mut st = self.st.borrow_mut();
                let Some(timer) = st.timers.get_mut(&id) else { continue };
                let key = self.lua.registry_value::<Function>(&timer.func).and_then(|f| self.lua.create_registry_value(f));
                match timer.every {
                    Some(every) => timer.due = now + every,
                    None => {
                        st.timers.remove(&id);
                    }
                }
                key
            };
            match key {
                Ok(key) => errors.extend(self.callback(&key, &Value::Null).err()),
                Err(e) => errors.push(describe(&e)),
            }
        }
        errors
    }

    pub(crate) fn has_handlers(&self) -> bool {
        !self.st.borrow().handlers.is_empty()
    }

    /// 스크립트가 아직 살아 있어야 하는가 — 손잡이나 타이머가 남아 있고 멈춤을 부르지 않았다.
    pub(crate) fn alive(&self) -> bool {
        let st = self.st.borrow();
        st.stop.is_none() && (!st.handlers.is_empty() || !st.timers.is_empty())
    }

    pub(crate) fn stop_code(&self) -> Option<i32> {
        self.st.borrow().stop
    }

    pub(crate) fn take_report(&self) -> (Vec<Binding>, Vec<Setting>, usize, Vec<Problem>) {
        let mut st = self.st.borrow_mut();
        (st.bindings.clone(), st.settings.clone(), st.handlers.len(), std::mem::take(&mut st.problems))
    }

    fn install(&self, host: Arc<dyn Host>, out: Out) -> mlua::Result<()> {
        let lua = &self.lua;
        let g = lua.globals();
        // 파일은 설정 폴더의 것만 읽는다 — 아무 경로나 여는 함수는 뺀다.
        for name in ["dofile", "loadfile"] {
            g.raw_set(name, LuaValue::Nil)?;
        }
        let os: Table = g.get("os")?;
        for name in ["execute", "exit", "remove", "rename", "tmpname", "setlocale", "getenv"] {
            os.raw_set(name, LuaValue::Nil)?;
        }
        let kasa = lua.create_table()?;
        let printer = out.clone();
        let print = lua.create_function(move |lua, args: MultiValue| {
            let tostring: Function = lua.globals().get("tostring")?;
            let mut parts = Vec::with_capacity(args.len());
            for v in args {
                parts.push(tostring.call::<String>(v)?);
            }
            printer(&parts.join("\t"));
            Ok(())
        })?;
        g.raw_set("print", print.clone())?;
        kasa.raw_set("log", print)?;

        let st = self.st.clone();
        let d = self.deadline.clone();
        let h = host.clone();
        kasa.raw_set("call", lua.create_function(move |lua, (method, params): (String, Option<LuaValue>)| {
            // 설정·스크립트 실행 메서드는 Lua 스레드가 자기 자신을 기다리게 만든다.
            if method.starts_with("lua.") || method.starts_with("config.") {
                return Ok((LuaValue::Nil, Some(format!("{method}: Lua 안에서는 부를 수 없다"))));
            }
            if st.borrow().loading && matches!(st.borrow().kind, Kind::Config) {
                return Ok((LuaValue::Nil, Some("init.lua 를 불러오는 동안에는 앱을 부를 수 없다 — 단축키·손잡이 안에서 부른다".into())));
            }
            let params = match params {
                Some(p) => convert::from_lua(p)?,
                None => json!({}),
            };
            let started = Instant::now();
            let reply = h.call(&method, params);
            let (until, limit) = d.get();
            d.set((until + started.elapsed(), limit));
            match reply {
                Ok(v) => Ok((convert::to_lua(lua, &v)?, None)),
                Err(CallError { message, .. }) => Ok((LuaValue::Nil, Some(message))),
            }
        })?)?;

        let st = self.st.clone();
        let d = self.deadline.clone();
        let h = host.clone();
        kasa.raw_set("cli", lua.create_function(move |lua, args: MultiValue| {
            if st.borrow().loading && matches!(st.borrow().kind, Kind::Config) {
                return Ok((LuaValue::Nil, Some("init.lua 를 불러오는 동안에는 kasaterm-cli 를 부를 수 없다".into())));
            }
            let mut words = Vec::new();
            for v in args {
                match v {
                    LuaValue::Table(t) => for w in t.sequence_values::<LuaValue>() { words.push(word(w?)?) },
                    other => words.push(word(other)?),
                }
            }
            let started = Instant::now();
            let reply = h.cli(&words);
            let (until, limit) = d.get();
            d.set((until + started.elapsed(), limit));
            match reply {
                Ok(v) => Ok((convert::to_lua(lua, &v)?, None)),
                Err(message) => Ok((LuaValue::Nil, Some(message))),
            }
        })?)?;

        let h = host.clone();
        kasa.raw_set("toast", lua.create_function(move |_, text: String| {
            h.toast(&text);
            Ok(())
        })?)?;

        let st = self.st.clone();
        kasa.raw_set("bind", lua.create_function(move |lua, (key, target, opts): (LuaValue, LuaValue, Option<LuaValue>)| {
            let at = here(lua);
            let func = match &target { LuaValue::Function(f) => Some(f.clone()), _ => None };
            let mut s = st.borrow_mut();
            let check = || -> Result<Binding, String> {
                if !matches!(s.kind, Kind::Config) {
                    return Err("kasa.bind 는 init.lua 에서만 쓴다".into());
                }
                if !s.loading {
                    return Err("kasa.bind 는 init.lua 를 불러오는 동안에만 쓴다".into());
                }
                let LuaValue::String(key) = key else { return Err(format!("kasa.bind: 키는 글자여야 한다, 받은 것 {}", key.type_name())) };
                let key = key.to_string_lossy();
                let chord = keys::parse_chord(&key, cfg!(target_os = "macos")).map_err(|e| format!("kasa.bind: {e}"))?;
                let opts = match opts {
                    Some(LuaValue::Table(t)) => convert::from_lua(LuaValue::Table(t)).map_err(|e| format!("kasa.bind: {}", describe(&e)))?,
                    Some(LuaValue::Nil) | None => json!({}),
                    Some(other) => return Err(format!("kasa.bind: 셋째 인자는 표여야 한다, 받은 것 {}", other.type_name())),
                };
                let target = match target {
                    LuaValue::String(name) => {
                        let name = name.to_string_lossy();
                        keys::check_action(&name, &opts).map_err(|e| format!("kasa.bind: {e}"))?;
                        Target::Action { name, args: opts.clone() }
                    }
                    LuaValue::Function(_) => Target::Function { id: 0 },
                    other => return Err(format!("kasa.bind: 둘째 인자는 동작 이름이나 함수여야 한다, 받은 것 {}", other.type_name())),
                };
                Ok(Binding { key, chord, target, desc: opts.get("desc").and_then(Value::as_str).map(str::to_string), source: at.clone() })
            };
            match check() {
                Ok(mut binding) => {
                    if let (Target::Function { id }, Some(f)) = (&mut binding.target, func) {
                        let new = s.next_id;
                        s.next_id += 1;
                        *id = new;
                        s.fns.insert(new, lua.create_registry_value(f)?);
                    }
                    s.bindings.retain(|b| b.chord != binding.chord);
                    s.bindings.push(binding);
                }
                Err(text) => s.problems.push(Problem::error(&at, text)),
            }
            Ok(())
        })?)?;

        let st = self.st.clone();
        kasa.raw_set("set", lua.create_function(move |lua, (key, value): (LuaValue, LuaValue)| {
            let at = here(lua);
            let mut s = st.borrow_mut();
            let result = (|| -> Result<Setting, String> {
                if !matches!(s.kind, Kind::Config) || !s.loading {
                    return Err("kasa.set 은 init.lua 를 불러오는 동안에만 쓴다".into());
                }
                let LuaValue::String(key) = key else { return Err(format!("kasa.set: 키는 글자여야 한다, 받은 것 {}", key.type_name())) };
                let value = convert::from_lua(value).map_err(|e| format!("kasa.set: {}", describe(&e)))?;
                Ok(Setting { key: key.to_string_lossy(), value, source: at.clone() })
            })();
            match result {
                Ok(setting) => {
                    s.settings.retain(|x| x.key != setting.key);
                    s.settings.push(setting);
                }
                Err(text) => s.problems.push(Problem::error(&at, text)),
            }
            Ok(())
        })?)?;

        let st = self.st.clone();
        kasa.raw_set("on", lua.create_function(move |lua, (kind, f): (String, Function)| {
            let at = here(lua);
            let mut s = st.borrow_mut();
            if !s.loading {
                return Err(rt("kasa.on 은 파일을 불러오는 동안(맨 위에서)만 쓴다"));
            }
            if kind != "*" && !kind.contains('.') {
                s.problems.push(Problem::warning(&at, format!("kasa.on: '{kind}' 는 이벤트 이름 꼴(pane.exited 같은)이 아니다")));
            }
            let key = lua.create_registry_value(f)?;
            s.handlers.push((kind, key));
            Ok(())
        })?)?;

        for (name, repeat) in [("after", false), ("timer", true)] {
            let st = self.st.clone();
            let f = lua.create_function(move |lua, (secs, f): (f64, Function)| {
                if !secs.is_finite() || secs < 0.0 || (repeat && secs < 0.05) {
                    return Err(rt(format!("kasa.{name}: 초가 맞지 않다({secs})")));
                }
                let every = Duration::from_secs_f64(secs);
                let mut s = st.borrow_mut();
                let id = s.next_id;
                s.next_id += 1;
                s.timers.insert(id, Timer { due: Instant::now() + every, every: repeat.then_some(every), func: lua.create_registry_value(f)? });
                drop(s);
                let handle = lua.create_table()?;
                handle.raw_set("id", id)?;
                let st = st.clone();
                handle.raw_set("cancel", lua.create_function(move |_, _: MultiValue| {
                    Ok(st.borrow_mut().timers.remove(&id).is_some())
                })?)?;
                Ok(handle)
            })?;
            kasa.raw_set(name, f)?;
        }

        let st = self.st.clone();
        kasa.raw_set("stop", lua.create_function(move |_, code: Option<i32>| -> mlua::Result<()> {
            let mut s = st.borrow_mut();
            if matches!(s.kind, Kind::Config) {
                return Err(rt("kasa.stop 은 kasaterm-cli do 스크립트에서만 쓴다"));
            }
            s.stop = Some(code.unwrap_or(0));
            Err(rt(STOP_MARK))
        })?)?;

        // 시간 상한·kasa.stop 은 pcall 로 삼키지 못한다(prelude 의 pcall 감싸개가 이것을 본다).
        let st = self.st.clone();
        let d = self.deadline.clone();
        g.raw_set("__kasa_fatal", lua.create_function(move |_, ()| {
            Ok(st.borrow().stop.is_some() || Instant::now() > d.get().0)
        })?)?;

        let st = self.st.clone();
        g.raw_set("require", lua.create_function(move |lua, name: String| require(lua, &st.borrow().dir.clone(), &name))?)?;

        let jsonlib = lua.create_table()?;
        jsonlib.raw_set("encode", lua.create_function(|_, v: LuaValue| {
            serde_json::to_string(&convert::from_lua(v)?).map_err(rt)
        })?)?;
        jsonlib.raw_set("decode", lua.create_function(|lua, text: String| {
            let v: Value = serde_json::from_str(&text).map_err(|e| rt(format!("kasa.json.decode: {e}")))?;
            convert::to_lua(lua, &v)
        })?)?;
        kasa.raw_set("json", jsonlib)?;

        kasa.raw_set("os", if cfg!(target_os = "macos") { "macos" } else if cfg!(windows) { "windows" } else { "linux" })?;
        if let Kind::Script { args, machine, here } = &self.st.borrow().kind {
            kasa.raw_set("args", convert::to_lua(lua, args)?)?;
            kasa.raw_set("machine", machine.clone())?;
            kasa.raw_set("here", here.clone())?;
        } else {
            kasa.raw_set("args", lua.create_table()?)?;
        }
        g.raw_set("kasa", kasa)?;
        lua.load(PRELUDE).set_name("=kasa").exec()
    }
}

fn word(v: LuaValue) -> mlua::Result<String> {
    match v {
        LuaValue::String(s) => Ok(s.to_string_lossy()),
        LuaValue::Integer(i) => Ok(i.to_string()),
        LuaValue::Number(n) => Ok(n.to_string()),
        LuaValue::Boolean(b) => Ok(b.to_string()),
        other => Err(rt(format!("kasa.cli: {} 값은 인자로 못 쓴다", other.type_name()))),
    }
}

/// 부른 Lua 줄(`init.lua:3`). 단계 1 은 지금 도는 Rust 함수를 부른 쪽이다.
fn here(lua: &Lua) -> String {
    (1..6)
        .filter_map(|level| {
            lua.inspect_stack(level, |d| {
                let src = d.source().short_src.map(|s| s.to_string()).unwrap_or_default();
                let line = d.current_line()?;
                (src != "kasa" && src != "[C]").then(|| format!("{src}:{line}"))
            })
            .flatten()
        })
        .next()
        .unwrap_or_else(|| "?".into())
}

/// `require("keys")` → 설정 폴더의 `keys.lua`. 폴더 밖(`..`·심볼릭 링크)은 막는다.
fn require(lua: &Lua, dir: &Path, name: &str) -> mlua::Result<LuaValue> {
    let valid = !name.is_empty()
        && name.split('.').all(|part| !part.is_empty() && part.chars().all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-'));
    if !valid {
        return Err(rt(format!("require: '{name}' 는 모듈 이름이 아니다(글자·숫자·_·- 와 점)")));
    }
    let loaded: Table = match lua.named_registry_value::<LuaValue>("kasa.loaded")? {
        LuaValue::Table(t) => t,
        _ => {
            let t = lua.create_table()?;
            lua.set_named_registry_value("kasa.loaded", t.clone())?;
            t
        }
    };
    match loaded.raw_get::<LuaValue>(name)? {
        LuaValue::Nil => {}
        LuaValue::Boolean(false) => return Err(rt(format!("require: '{name}' 가 자기 자신을 다시 불렀다"))),
        v => return Ok(v),
    }
    let rel = format!("{}.lua", name.replace('.', "/"));
    let path = dir.join(&rel);
    let root = dir.canonicalize().map_err(|_| rt(format!("require: 설정 폴더 {} 가 없다", dir.display())))?;
    let real = path.canonicalize().map_err(|_| rt(format!("require: {} 가 없다", path.display())))?;
    if !real.starts_with(&root) {
        return Err(rt(format!("require: {rel} 는 설정 폴더 밖을 가리킨다")));
    }
    let source = std::fs::read_to_string(&real).map_err(|e| rt(format!("require: {rel}: {e}")))?;
    loaded.raw_set(name, false)?;
    let value = lua.load(source).set_name(format!("={rel}")).call::<LuaValue>(());
    let value = match value {
        Ok(LuaValue::Nil) => LuaValue::Boolean(true),
        Ok(v) => v,
        Err(e) => {
            loaded.raw_set(name, LuaValue::Nil)?;
            return Err(e);
        }
    };
    loaded.raw_set(name, value.clone())?;
    Ok(value)
}
