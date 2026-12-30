//! 폴더를 한 줄기로 묶고 푼다 — 카사셸의 폴더 `cp` 양쪽(CLI·받는 앱)이 쓴다.
//!
//! 시스템 `tar` 를 부르지 않는 까닭: 맥 tar 는 풀 때 한글 이름을 자모(NFD)로 바꿔 놓는다. 다른 기기에서 「안」이 「ㅇㅏㄴ」으로
//! 보이고, 같은 이름으로 찾지도 못한다(2026-12-30 실측). 여기서는 묶을 때 NFC 로 모은다.

use std::io::{Read, Write};
use std::path::{Path, PathBuf};

use anyhow::{ensure, Context as _, Result};
use unicode_normalization::UnicodeNormalization as _;

fn nfc(name: &std::ffi::OsStr) -> String {
    name.to_string_lossy().nfc().collect()
}

/// 묶음 안에서 쓸 맨 위 이름. 폴더가 아니라 자리(`/`·`..`)면 없다.
pub fn top_name(path: &Path) -> Option<String> {
    path.file_name().map(nfc)
}

/// 링크는 가리키는 것을 따라가지 않고 링크로, 권한과 고친 때는 그대로 싣는다. 소켓·장치처럼 옮길 수 없는 것은 건너뛴다.
pub fn pack(sources: &[PathBuf], to: impl Write) -> Result<()> {
    let mut builder = tar::Builder::new(to);
    builder.follow_symlinks(false);
    for source in sources {
        let name = top_name(source).with_context(|| format!("{} 은(는) 통째로 못 옮겨요", source.display()))?;
        add(&mut builder, source, Path::new(&name))?;
    }
    builder.into_inner()?.flush()?;
    Ok(())
}

fn add(builder: &mut tar::Builder<impl Write>, from: &Path, name: &Path) -> Result<()> {
    let kind = std::fs::symlink_metadata(from).with_context(|| from.display().to_string())?.file_type();
    if !(kind.is_dir() || kind.is_file() || kind.is_symlink()) {
        return Ok(());
    }
    builder.append_path_with_name(from, name).with_context(|| from.display().to_string())?;
    if kind.is_dir() {
        let mut inside: Vec<_> = std::fs::read_dir(from).with_context(|| from.display().to_string())?.collect::<std::io::Result<_>>()?;
        inside.sort_by_key(std::fs::DirEntry::file_name);
        for entry in inside {
            add(builder, &entry.path(), &name.join(nfc(&entry.file_name())))?;
        }
    }
    Ok(())
}

/// `dest` 밖으로 나가는 이름은 풀지 않는다. 맨 위 이름이 부른 쪽이 말한 `names` 와 다르면 멈춘다.
pub fn unpack(from: impl Read, dest: &Path, names: &[String]) -> Result<()> {
    let mut archive = tar::Archive::new(from);
    archive.set_preserve_permissions(true);
    archive.set_overwrite(true);
    for entry in archive.entries()? {
        let mut entry = entry?;
        let path = entry.path()?.into_owned();
        let top = path.components().next().map(|c| c.as_os_str().to_string_lossy().into_owned()).unwrap_or_default();
        ensure!(names.contains(&top), "말하지 않은 것이 들어 있어요: {}", path.display());
        ensure!(entry.unpack_in(dest).with_context(|| path.display().to_string())?, "받을 폴더 밖으로 나가는 이름이에요: {}", path.display());
    }
    Ok(())
}

pub fn size_label(bytes: u64) -> String {
    match bytes {
        0..1024 => format!("{bytes}B"),
        1024..1_048_576 => format!("{:.0}KB", bytes as f64 / 1024.0),
        1_048_576..1_073_741_824 => format!("{:.1}MB", bytes as f64 / 1_048_576.0),
        _ => format!("{:.1}GB", bytes as f64 / 1_073_741_824.0),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn scratch(name: &str) -> PathBuf {
        let dir = std::env::temp_dir().join(format!("kasa-folder-{name}-{}-{}", std::process::id(), crate::board::now_ms()));
        std::fs::create_dir_all(&dir).unwrap();
        dir
    }

    #[test]
    fn korean_names_links_and_run_bits_survive_the_trip() {
        let (from, to) = (scratch("from"), scratch("to"));
        let jamo: String = unicode_normalization::UnicodeNormalization::nfd("한글 폴더").collect();
        let top = from.join(&jamo);
        std::fs::create_dir_all(top.join("빈 폴더")).unwrap();
        std::fs::write(top.join("a.txt"), "하나").unwrap();
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink("a.txt", top.join("링크")).unwrap();
            std::fs::set_permissions(top.join("a.txt"), std::os::unix::fs::PermissionsExt::from_mode(0o755)).unwrap();
        }
        let mut bytes = Vec::new();
        pack(&[top.clone()], &mut bytes).unwrap();
        unpack(&bytes[..], &to, &["한글 폴더".into()]).unwrap();
        let seen: Vec<String> = std::fs::read_dir(&to).unwrap().map(|e| e.unwrap().file_name().to_string_lossy().into_owned()).collect();
        assert_eq!(seen, ["한글 폴더"], "자모가 아니라 한 글자로");
        let got = to.join("한글 폴더");
        assert_eq!(std::fs::read_to_string(got.join("a.txt")).unwrap(), "하나");
        assert!(got.join("빈 폴더").is_dir());
        #[cfg(unix)]
        {
            assert_eq!(std::fs::read_link(got.join("링크")).unwrap(), Path::new("a.txt"));
            assert_eq!(std::os::unix::fs::PermissionsExt::mode(&std::fs::metadata(got.join("a.txt")).unwrap().permissions()) & 0o777, 0o755);
        }
        let _ = (std::fs::remove_dir_all(from), std::fs::remove_dir_all(to));
    }

    #[test]
    fn nothing_lands_outside_or_under_an_unannounced_name() {
        let to = scratch("escape");
        let crafted = |name: &str| {
            let mut header = tar::Header::new_gnu();
            let raw = header.as_old_mut();
            raw.name[..name.len()].copy_from_slice(name.as_bytes());
            header.set_size(3);
            header.set_mode(0o644);
            header.set_cksum();
            let mut b = tar::Builder::new(Vec::new());
            b.append(&header, &b"bad"[..]).unwrap();
            b.into_inner().unwrap()
        };
        assert!(unpack(&crafted("x/../../kasa-escaped")[..], &to, &["x".into()]).is_err());
        assert!(unpack(&crafted("다른것")[..], &to, &["x".into()]).is_err());
        assert!(!to.parent().unwrap().join("kasa-escaped").exists());
        assert_eq!(std::fs::read_dir(&to).unwrap().count(), 0);
        assert_eq!([size_label(12), size_label(3_000_000), size_label(3 << 30)], ["12B", "2.9MB", "3.0GB"]);
        std::fs::remove_dir_all(to).unwrap();
    }
}
