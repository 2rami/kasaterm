//! 빌드 표식을 KASA_SERVE_BUILD 로 박는다 — 붙는 앱이 `/version` 의 build 를 제 것과 견줘
//! 「빌드 다름」을 가른다. 앱(app/kasaterm/build.rs)과 같은 꼴(8자리, 고친 트리는 `+`)이어야 같은 커밋이 같게 보인다.
//! git 이 없는 자리(빈 컨테이너)에서는 빈 값이고, 그때 서버는 크레이트 판으로 물러선다.

use std::process::Command;

fn main() {
    println!("cargo:rustc-env=KASA_SERVE_BUILD={}", git_rev().unwrap_or_default());
    println!("cargo:rerun-if-changed=../../.git/HEAD");
    println!("cargo:rerun-if-changed=../../.git/index");
}

fn git_rev() -> Option<String> {
    let short = Command::new("git").args(["rev-parse", "--short=8", "HEAD"]).output().ok()?;
    if !short.status.success() {
        return None;
    }
    let mut rev = String::from_utf8(short.stdout).ok()?.trim().to_string();
    if rev.is_empty() {
        return None;
    }
    if let Ok(status) = Command::new("git").args(["status", "--porcelain"]).output() {
        if status.status.success() && !status.stdout.is_empty() {
            rev.push('+');
        }
    }
    Some(rev)
}
