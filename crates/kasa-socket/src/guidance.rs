//! 카사텀 지침 — 칸의 Claude·Codex 는 kasapane 스킬로 받는다. 늘 지킬 규칙(마지막 답·폰·다른 기기 학생)은
//! 스킬 설명에 짧게 두어 늘 실리고, 나머지는 `kasaterm-cli guide <주제>` 로 필요할 때 하나씩 읽는다. 실행 지침에
//! 붙이면 일과 무관한 글이 대화마다 쌓인다. 정본은 kasapane 스킬 폴더이고, 바이너리에 실어 어느 폴더·기기에서
//! 불러도 같은 글이 나오고 앱이 칸마다 같은 스킬을 깐다.
//!
//! 글은 한국어(`skills/kasapane`)와 영어(`skills/kasapane-en`) 두 벌이고 앱의 「언어」를 따른다. 한쪽만 고치면 아래
//! 시험이 막는다. 카사텀 자체를 고치는 절차는 쓰는 사람에게 필요 없어 싣지 않는다(저장소의 `docs/develop.md`).

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Lang {
    Ko,
    En,
}

impl Lang {
    /// 설정의 `language`. 없거나 모르는 값이면 한국어다 — 앱 화면과 같은 규칙이다.
    pub fn of(setting: &str) -> Self {
        if setting == "en" { Lang::En } else { Lang::Ko }
    }

    /// `guide` 는 앱에 묻지 않으므로 설정 파일에서 읽는다.
    pub fn from_settings() -> Self {
        let settings = crate::disk_guard::settings_path()
            .and_then(|path| std::fs::read(path).ok())
            .and_then(|bytes| serde_json::from_slice::<serde_json::Value>(&bytes).ok());
        Self::of(settings.as_ref().and_then(|s| s["language"].as_str()).unwrap_or_default())
    }
}

pub struct Text {
    pub summary: &'static str,
    pub text: &'static str,
}

pub struct Topic {
    pub name: &'static str,
    /// 스킬 폴더 안 자리 — 칸에 까는 스킬이 SKILL.md 의 링크를 그대로 쓰게.
    pub file: &'static str,
    ko: Text,
    en: Text,
}

impl Topic {
    pub fn text(&self, lang: Lang) -> &Text {
        match lang {
            Lang::Ko => &self.ko,
            Lang::En => &self.en,
        }
    }
}

macro_rules! topic {
    ($name:literal, $file:literal, $ko:literal, $en:literal) => {
        topic!($name, $file, $ko, $en, "kasapane-en")
    };
    ($name:literal, $file:literal, $ko:literal, $en:literal, $en_dir:literal) => {
        Topic {
            name: $name,
            file: $file,
            ko: Text { summary: $ko, text: include_str!(concat!("../../../skills/kasapane/", $file)) },
            en: Text { summary: $en, text: include_str!(concat!("../../../skills/", $en_dir, "/", $file)) },
        }
    };
}

pub const TOPICS: &[Topic] = &[
    topic!("collab", "collab.md", "캐릭터에게 일 맡기기·보고·쪽지 전달", "hand work to a character, report, send messages"),
    topic!("panes", "references/panes.md", "칸·방 조회, 만들기, 이름·배치·닫기", "look up, create, name, arrange and close panes and rooms"),
    topic!("jobs", "references/jobs.md", "빌드·검사·서버 등 긴 잡 실행", "run long builds, tests and servers"),
    // 원문이 처음부터 영어라 한 벌을 함께 쓴다.
    topic!("media", "references/media.md", "보여 줄 그림·캡처·음성·영상·PDF·웹 카드 전달", "show images, captures, audio, video, PDF and web cards", "kasapane"),
    topic!("transfer", "references/transfer.md", "다른 기기로 세션 옮기기", "move a session to another machine"),
    topic!("devices", "references/devices.md", "폰·컴퓨터를 카사텀에 추가하기", "add a phone or computer to KasaTerm"),
    topic!("lua", "references/lua.md", "init.lua 고치기·kasaterm-cli do 스크립트", "edit init.lua, run kasaterm-cli do scripts"),
];

pub fn topic(name: &str) -> Option<&'static Topic> {
    TOPICS.iter().find(|t| t.name == name)
}

/// (SKILL.md, plugin.json)
fn skill(lang: Lang) -> (&'static str, &'static str) {
    match lang {
        Lang::Ko => (include_str!("../../../skills/kasapane/SKILL.md"), include_str!("../../../skills/kasapane/.claude-plugin/plugin.json")),
        Lang::En => (include_str!("../../../skills/kasapane-en/SKILL.md"), include_str!("../../../skills/kasapane-en/.claude-plugin/plugin.json")),
    }
}

/// 칸에 깔 kasapane 스킬 폴더의 (자리, 내용) — claude 는 `--plugin-dir` 로, codex 는 칸 홈 `skills/` 로 싣는다.
pub fn skill_files(lang: Lang) -> Vec<(&'static str, &'static str)> {
    let (body, manifest) = skill(lang);
    let mut files = vec![("SKILL.md", body), (".claude-plugin/plugin.json", manifest)];
    files.extend(TOPICS.iter().map(|t| (t.file, t.text(lang).text)));
    files
}

/// `guide` 무인자·`--help` 가 내는 목록.
pub fn index(lang: Lang) -> String {
    let width = TOPICS.iter().map(|t| t.name.len()).max().unwrap_or(0);
    let mut out = String::from(match lang {
        Lang::Ko => "kasaterm-cli guide <주제> — 카사텀 지침을 주제 하나만 읽는다(앱·소켓 없이).\n\n",
        Lang::En => "kasaterm-cli guide <topic> — read one KasaTerm guide topic (no app or socket needed).\n\n",
    });
    for t in TOPICS {
        out.push_str(&format!("  {:width$}  {}\n", t.name, t.text(lang).summary));
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 스킬 설명이 늘 실리는 유일한 자리다 — 마지막 답 규칙이 빠지면 알림이 인사말로 오고, 카드 명령이
    /// 빠지면 결과물이 경로로만 건너간다(본문을 열어야 보이던 때 자주 빠졌다).
    /// codex 는 설명이 1024 바이트를 넘는 스킬을 싣지 않는다.
    #[test]
    fn the_skill_description_carries_the_standing_rules() {
        let shared = ["⟦폰⟧", "⟦태블릿⟧", "imgopen --block", "mediaopen --block", "PDF", "kasaterm-cli memo", "rename-window %N", "kasaterm-cli summon"];
        let ko = ["kasaterm-cli tell 이름@기기", "상태 보고·확인·감사에는 답장하지 않고", "받은 일은 직접 한다", "다시 소환하지 않는다", "완료된 직접 소환 칸은 정리", "사용자에게 직접 질문", "마지막 답의 첫 문장"];
        let en = ["kasaterm-cli tell name@machine", "never reply to status reports or thanks", "Do your own work", "one level deep", "close finished panes you summoned", "Ask the user directly", "first sentence of your last reply"];
        for (lang, own) in [(Lang::Ko, ko), (Lang::En, en)] {
            let body = skill(lang).0;
            let description = body.lines().find_map(|l| l.strip_prefix("description: ")).unwrap();
            for rule in shared.iter().chain(&own) {
                assert!(description.contains(rule), "{lang:?}: {rule}");
            }
            assert!(description.len() <= 1024, "{lang:?}: {}", description.len());
            let files = skill_files(lang);
            for t in TOPICS {
                assert!(body.contains(&format!("]({})", t.file)) && body.contains(&format!("`kasaterm-cli guide {}`", t.name)), "{lang:?}: {}", t.name);
                assert!(files.iter().any(|(path, _)| *path == t.file), "{}", t.file);
            }
        }
        let collab = topic("collab").unwrap().text(Lang::Ko).text;
        assert!(collab.contains("board --wait") && collab.contains("close --address"));
        assert!(collab.contains("소환자에게 별도 완료 쪽지를 보내지 않는다"));
        assert!(collab.contains("2번 자신의 칸에서 사용자에게 직접 묻는다"));
        assert!(collab.contains("사용자가 직접 닫거나 소환자가"));
    }

    fn code_spans(text: &str) -> impl Iterator<Item = &str> {
        text.split('`').skip(1).step_by(2)
    }

    /// 백틱 안의 명령에서 옮기지 않는 앞머리(`tell 이름@기계` → `tell`).
    fn commands(text: &str) -> Vec<&str> {
        code_spans(text)
            .map(|span| span.split(|c: char| !c.is_ascii() || "'\"<".contains(c)).next().unwrap_or("").trim_end_matches(|c: char| !c.is_ascii_alphanumeric()))
            .filter(|command| command.len() > 2)
            .collect()
    }

    /// 어느 말로도 같은 낱말 — 옵션(`--room-if-last`)과 밑줄이나 점이 든 이름(`needs_approval`·`init.lua`).
    fn names(text: &str) -> Vec<&str> {
        code_spans(text)
            .flat_map(|span| span.split(|c: char| !c.is_ascii() || " '\"<>[]()|:=".contains(c)))
            .filter(|word| !word.starts_with('/') && (word.starts_with("--") && word.len() > 2 || word.trim_matches('.').contains(['_', '.'])))
            .collect()
    }

    /// 두 언어의 지침이 갈라지지 않게 한다 — 한쪽에 명령이나 항목을 더하고 다른 쪽을 잊으면 여기서 걸린다.
    #[test]
    fn both_languages_carry_the_same_rules() {
        let shape = |text: &str| {
            let count = |mark: &str| text.lines().filter(|l| l.starts_with(mark)).count();
            (count("#"), count("- "), text.lines().filter(|l| l.starts_with(|c: char| c.is_ascii_digit())).count(), count("|"))
        };
        for ((file, ko), (_, en)) in skill_files(Lang::Ko).into_iter().zip(skill_files(Lang::En)).filter(|((file, _), _)| file.ends_with(".md")) {
            assert_eq!(shape(ko), shape(en), "{file}: 제목·항목·번호·표 줄 수");
            for command in commands(ko).into_iter().chain(names(ko)) {
                assert!(en.contains(command), "{file}: 영어 글에 `{command}` 가 없다");
            }
            for name in names(en) {
                assert!(ko.contains(name), "{file}: 한국어 글에 `{name}` 가 없다");
            }
            if file != topic("media").unwrap().file {
                let body: String = en.split('`').step_by(2).collect::<String>().replace("「붙음」", "");
                assert!(!body.contains(|c| ('가'..='힣').contains(&c)), "{file}: 영어 글에 한글이 남았다");
            }
        }
    }

    /// 카사텀을 고치는 절차는 저장소에만 있다 — 쓰는 사람의 에이전트에게는 싣지 않는다.
    #[test]
    fn the_development_guide_stays_in_the_repository() {
        assert!(topic("develop").is_none());
        for lang in [Lang::Ko, Lang::En] {
            assert!(skill_files(lang).iter().all(|(file, text)| !file.contains("develop") && !text.contains("guide develop")));
        }
    }
}
