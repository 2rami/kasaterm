//! 지역 시각 — 초 단위 유닉스 시각을 이 기기의 연·월·일·시로 푼다.

#[cfg(not(windows))]
pub(crate) fn local_tm(secs: u64) -> Option<libc::tm> {
    let t = secs.min(libc::time_t::MAX as u64) as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    (!unsafe { libc::localtime_r(&t, &mut tm) }.is_null()).then_some(tm)
}

#[cfg(windows)]
pub(crate) fn local_tm(secs: u64) -> Option<libc::tm> {
    let t = secs.min(libc::time_t::MAX as u64) as libc::time_t;
    let mut tm: libc::tm = unsafe { std::mem::zeroed() };
    (unsafe { libc::localtime_s(&mut tm, &t) } == 0).then_some(tm)
}
