//! `kasaterm-cli cp <파일>… <기기>:[경로]` — 이 기기 파일을 다른 기기로(scp 꼴, docs/remote-file-drop.md).
//! 올리기는 앱이 한다(`file.copy`) — 기기로 가는 길(카사넷·터널)과 그 열쇠는 앱만 안다.

use anyhow::{anyhow, Result};
use serde_json::{json, Value};

pub(super) const USAGE: &str = "cp <파일>… <기기>:[경로]";

pub(super) fn params(args: &[String]) -> Result<(&'static str, Value)> {
    let (target, sources) = args.split_last().ok_or_else(|| anyhow!("{USAGE}"))?;
    let (machine, dest) = target.split_once(':').ok_or_else(|| anyhow!("{USAGE} — 마지막 인자는 기기:경로 꼴이에요(예: 맥미니:~/받은것/)"))?;
    if machine.is_empty() || sources.is_empty() {
        return Err(anyhow!("{USAGE}"));
    }
    let here = std::env::current_dir()?;
    let mut files = Vec::with_capacity(sources.len());
    for source in sources {
        let path = here.join(source);
        let meta = std::fs::metadata(&path).map_err(|e| anyhow!("{source}: {e}"))?;
        if meta.is_dir() {
            return Err(anyhow!("{source}: 폴더는 아직 못 옮겨요"));
        }
        files.push(path.to_string_lossy().into_owned());
    }
    // 여럿을 한 이름으로 받으면 서로 덮는다 — 폴더로 본다(scp 와 같다).
    let dest = match dest {
        "" => None,
        d if files.len() > 1 && !d.ends_with('/') => Some(format!("{d}/")),
        d => Some(d.to_string()),
    };
    Ok(("file.copy", json!({ "machine": machine, "files": files, "dest": dest })))
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v(args: &[&str]) -> Vec<String> {
        args.iter().map(|s| s.to_string()).collect()
    }

    #[test]
    fn copy_args_follow_scp() {
        let dir = std::env::temp_dir().join(format!("kt-cp-args-{}", std::process::id()));
        std::fs::create_dir_all(&dir).unwrap();
        let (a, b) = (dir.join("a.csv"), dir.join("b.pdf"));
        std::fs::write(&a, b"a").unwrap();
        std::fs::write(&b, b"b").unwrap();
        let (a, b) = (a.to_string_lossy().into_owned(), b.to_string_lossy().into_owned());
        let (method, one) = params(&v(&[&a, "맥미니:"])).unwrap();
        assert_eq!(method, "file.copy");
        assert_eq!(one, json!({ "machine": "맥미니", "files": [a], "dest": null }));
        let (_, two) = params(&v(&[&a, &b, "맥미니:~/inbox"])).unwrap();
        assert_eq!(two["dest"], "~/inbox/", "여러 파일이면 폴더로");
        assert!(params(&v(&[&a, "맥미니"])).is_err(), "기기: 가 없으면 어디로 갈지 모른다");
        assert!(params(&v(&[dir.to_str().unwrap(), "맥미니:"])).unwrap_err().to_string().contains("폴더"));
        let _ = std::fs::remove_dir_all(&dir);
    }
}
