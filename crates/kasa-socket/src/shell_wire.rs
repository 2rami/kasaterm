//! 카사셸이 주고받는 틀 — CLI(`cli/shell.rs`)와 앱(`kasa-remote` `shell.rs`)이 같이 쓴다. 설계는 `docs/kasa-shell.md`.

use serde::{Deserialize, Serialize};

/// 한 틀의 가장 큰 내용. 이보다 길다고 적혀 오면 끊는다.
pub const MAX_FRAME: usize = 256 * 1024;

/// 틀의 종류. 0·1 은 부르는 쪽, 나머지는 돌리는 쪽이 보낸다.
pub mod kind {
    pub const STDIN: u8 = 0;
    pub const EOF: u8 = 1;
    pub const STDOUT: u8 = 2;
    pub const STDERR: u8 = 3;
    /// `{"code": n, "path"?: …}` — 끝.
    pub const EXIT: u8 = 4;
    /// 사람이 읽을 까닭 — 명령이 돌지 못했거나 끝을 모른다.
    pub const ERROR: u8 = 5;
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Start {
    pub what: What,
    /// 돌릴 폴더. 없으면 그 기기 홈.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub cwd: Option<String>,
    #[serde(default)]
    pub from: From,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum What {
    /// 로그인 셸에 줄 한 줄.
    Line(String),
    /// 낱말 그대로 돌릴 명령 — 받는 기기가 제 셸 문법으로 감싼다.
    Words(Vec<String>),
    /// 표준입력으로 오는 tar 를 `dest` 에 푼다. `names` 는 맨 위 이름들 — 있는 폴더를 말없이 덮지 않게 먼저 본다.
    Unpack { dest: String, names: Vec<String>, merge: bool },
    /// `paths` 를 tar 로 묶어 표준출력으로 낸다.
    Pack { paths: Vec<String> },
}

/// 누가 불렀나 — 받는 기기의 기록에 남는다. 부른 기기의 앱이 채운다.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct From {
    #[serde(default)]
    pub machine: String,
    #[serde(default)]
    pub who: String,
}
