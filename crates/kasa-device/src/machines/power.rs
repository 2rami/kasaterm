//! 앱에 안 닿는 기기가 켜져 있나. 끊김의 이유는 길(터널·직통·중계)만 말해서, 카사텀만 꺼진 건지 기기 전원이
//! 꺼진 건지 미니맵에서 가를 수 없었다(2026-12-10 지적). 기기마다 띄워 둔 ssh 역터널(서울 중계, OS 서비스)은
//! 카사텀과 따로 돌아서 그 기기의 ssh 에 닿는지가 전원·망의 증거다 — 중계가 그 기기 역터널 포트를 못 열면
//! (`stdio forwarding failed`) 기기가 꺼졌거나 잠들었거나 망이 끊긴 것이고, ssh 가 답하면 기기는 켜져 있다.

use std::collections::HashMap;
use std::sync::{Mutex, OnceLock};
use std::time::{Duration, Instant};

/// 끊긴 기기 하나를 다시 물어보는 간격. ssh 한 번이 중계를 거쳐 몇 초 걸리고, 전원은 자주 안 바뀐다.
const EVERY: Duration = Duration::from_secs(60);

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub(super) enum Host {
    On,
    Off,
}

#[derive(Default)]
struct Probe {
    host: Option<Host>,
    at: Option<Instant>,
    running: bool,
}

fn probes() -> &'static Mutex<HashMap<String, Probe>> {
    static P: OnceLock<Mutex<HashMap<String, Probe>>> = OnceLock::new();
    P.get_or_init(Default::default)
}

/// 마지막으로 잰 그 기기의 전원. 붙어 있는 동안·잰 적 없으면 None.
pub(super) fn host(label: &str) -> Option<Host> {
    probes().lock().ok()?.get(label)?.host
}

/// 끊긴 기기(라벨, ssh 대상)를 뒤에서 잰다. 다시 붙은 기기는 지난 값을 버린다 — 다음에 끊길 때 묵은 「켜짐」을
/// 말하지 않게.
pub(super) fn track(down: &[(String, String)], up: &[String]) {
    // 시험의 가짜 명부로 진짜 ssh 를 띄우지 않는다.
    if cfg!(test) {
        return;
    }
    let Ok(mut table) = probes().lock() else { return };
    for label in up {
        table.remove(label);
    }
    for (label, ssh) in down {
        let probe = table.entry(label.clone()).or_default();
        if probe.running || probe.at.is_some_and(|at| at.elapsed() < EVERY) {
            continue;
        }
        probe.running = true;
        let (label, ssh) = (label.clone(), ssh.clone());
        std::thread::spawn(move || {
            // `-v` 가 있어야 점프 호스트가 「그 포트 닫힘」을 말한다 — 없으면 꺼진 기기도 빈 stderr 로 끝난다.
            let host = classify(&super::ssh_run(&["-v", "-T", &ssh, "exit"]));
            if let Ok(mut table) = probes().lock() {
                // 재는 사이 다시 붙어 지워졌으면 적지 않는다.
                if let Some(probe) = table.get_mut(&label) {
                    *probe = Probe { host, at: Some(Instant::now()), running: false };
                }
            }
        });
    }
}

/// ssh 한 번의 결과 → 전원. 거절도 그 기기 sshd 가 답한 것이라 켜짐이다. 중계까지는 닿았는데 그 기기 역터널
/// 포트가 닫혀 있으면 꺼짐. 그 밖(이쪽 망·중계 자체가 안 닿음)은 모른다.
pub(super) fn classify(result: &Result<String, String>) -> Option<Host> {
    let stderr = match result {
        Ok(_) => return Some(Host::On),
        Err(stderr) => stderr,
    };
    // 포트 닫힘을 먼저 본다 — 상세 로그엔 점프 호스트 쪽 줄도 섞여 거절 글이 그 기기 것이라는 보장이 없다.
    if stderr.contains("stdio forwarding failed") || stderr.contains("open failed: connect failed") {
        Some(Host::Off)
    } else if stderr.contains("Permission denied") || stderr.contains("Host key verification failed") {
        Some(Host::On)
    } else {
        None
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_relay_saying_the_reverse_port_is_closed_means_the_machine_is_off() {
        let off = "channel 0: open failed: connect failed: Connection refused\nstdio forwarding failed\n\
                   kex_exchange_identification: Connection closed by remote host";
        assert_eq!(classify(&Err(off.into())), Some(Host::Off));
        assert_eq!(classify(&Ok(String::new())), Some(Host::On));
        assert_eq!(classify(&Err("kasa@127.0.0.1: Permission denied (publickey).".into())), Some(Host::On));
        assert_eq!(classify(&Err("ssh: connect to host 211.233.212.132 port 22: Operation timed out".into())), None,
            "the relay itself not answering says nothing about the machine");
    }
}
