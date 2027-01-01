//! 셸 입력줄 뒤의 흐린 글자. 무엇을 권할지는 `kasa_git::shell_history` 가 고르고, 여기는 뒤 스레드에 물어 답을 이어 붙인다 —
//! 기록과 폴더를 읽는 일이 화면을 세우지 않게.

use std::collections::HashMap;
use std::sync::mpsc::{channel, Sender};
use std::sync::{Arc, Mutex};

use kasa_git::shell_history::{runs_path, suggest, Here, ShellHistory};
use winit::event_loop::EventLoopProxy;

use crate::UserEvent;

#[derive(Clone, PartialEq)]
struct Question {
    line: String,
    here: Here,
    /// 거울 칸이면 그 기기의 주소와 원본 칸 번호 — 기록도 폴더도 그쪽 것이라 그쪽에 묻는다.
    remote: Option<(String, String)>,
}

fn ask_remote(base: &str, pane: &str, line: &str) -> Option<String> {
    let encode = |text: &str| text.bytes().map(|b| format!("%{b:02X}")).collect::<String>();
    let path = format!("/term/suggest?pane={}&text={}", encode(pane), encode(line));
    let found = kasa_remote::remote::remote_get_json_bounded(base, &path, 64 * 1024).ok()?;
    found["commands"][0].as_str().filter(|full| full.starts_with(line)).map(str::to_owned)
}

enum Job {
    Ask(Question),
    Record(String),
}

type Answer = (Question, Option<String>);

pub(crate) struct Suggester {
    jobs: Option<Sender<Job>>,
    history: Arc<Mutex<ShellHistory>>,
    answer: Arc<Mutex<Option<Answer>>>,
    asked: Option<Question>,
    /// 마지막으로 받은 온전한 명령. 다음 답이 오기 전에도 친 글이 이대로 이어지면 나머지를 보인다.
    full: Option<String>,
}

impl Suggester {
    pub(crate) fn new(proxy: EventLoopProxy<UserEvent>) -> Self {
        let (history, answer) = (Arc::<Mutex<ShellHistory>>::default(), Arc::<Mutex<Option<Answer>>>::default());
        let (jobs, inbox) = channel();
        let (store, out) = (history.clone(), answer.clone());
        let runs = crate::socket::settings_file_path().map(|settings| runs_path(&settings));
        let started = std::env::var_os("KASATERM_NO_AUTOSUGGEST").is_none()
            && std::thread::Builder::new().name("kasa-suggest".into()).spawn(move || {
                while let Ok(first) = inbox.recv() {
                    let mut ask = None;
                    for job in std::iter::once(first).chain(std::iter::from_fn(|| inbox.try_recv().ok())) {
                        match job {
                            Job::Ask(question) => ask = Some(question),
                            Job::Record(cmd) => store.lock().unwrap().record(&cmd),
                        }
                    }
                    let Some(question) = ask else { continue };
                    let full = if let Some((base, pane)) = &question.remote { ask_remote(base, pane, &question.line) } else {
                        let mut history = store.lock().unwrap();
                        history.refresh(runs.clone());
                        suggest(&history, &question.line, &question.here)
                    };
                    *out.lock().unwrap() = Some((question, full));
                    let _ = proxy.send_event(UserEvent::Redraw);
                }
            }).is_ok();
        Self { jobs: started.then_some(jobs), history, answer, asked: None, full: None }
    }

    pub(crate) fn enabled(&self) -> bool {
        self.jobs.is_some()
    }

    fn send(&self, job: Job) {
        if let Some(jobs) = &self.jobs { let _ = jobs.send(job); }
    }

    pub(crate) fn record(&self, cmd: &str) {
        self.send(Job::Record(cmd.to_owned()));
    }

    /// 아직 화면에 못 올린 답이 있나.
    pub(crate) fn answered(&self) -> bool {
        self.answer.lock().unwrap().is_some()
    }

    /// `line` 뒤에 이어 보일 글. 답이 오면 다시 그리게 한다.
    pub(crate) fn rest(&mut self, line: &str, here: Here, remote: Option<(String, String)>) -> Option<String> {
        let question = Question { line: line.to_owned(), here, remote };
        if self.asked.as_ref() != Some(&question) {
            self.send(Job::Ask(question.clone()));
            self.asked = Some(question);
        }
        if let Some((answered, full)) = self.answer.lock().unwrap().take() {
            if Some(&answered) == self.asked.as_ref() { self.full = full; }
        }
        self.full.as_deref()?.strip_prefix(line).filter(|rest| !rest.is_empty()).map(str::to_owned)
    }

    /// `head` 뒤에 자주 온 낱말의 차례. 뒤 스레드가 기록을 쥐고 있으면 기다리지 않고 비운다.
    pub(crate) fn words_after(&self, head: &str, here: &Here) -> HashMap<String, usize> {
        let words = self.history.try_lock().map(|history| history.words_after(head, here)).unwrap_or_default();
        words.into_iter().enumerate().map(|(at, word)| (word, at)).collect()
    }
}
