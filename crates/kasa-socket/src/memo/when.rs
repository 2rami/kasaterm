//! 메모 알림 시각 — 사람이나 캐릭터가 적은 말(`18:30`·`내일 9시`·`+30분`)을 이 기기 현지 시각으로 풀고 되돌린다.

/// 1970-01-01 부터의 날수(그레고리력).
fn days(y: i64, m: i64, d: i64) -> i64 {
    let y = if m <= 2 { y - 1 } else { y };
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let doy = (153 * (m + if m > 2 { -3 } else { 9 }) + 2) / 5 + d - 1;
    era * 146_097 + yoe * 365 + yoe / 4 - yoe / 100 + doy - 719_468
}

fn civil(days: i64) -> (i64, i64, i64) {
    let z = days + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    (yoe + era * 400 + i64::from(m <= 2), m, doy - (153 * mp + 2) / 5 + 1)
}

/// 그 순간 이 기기 시간대가 UTC 보다 앞선 초.
#[cfg(unix)]
fn offset(at: u64) -> i64 {
    let time = at.min(i64::MAX as u64) as libc::time_t;
    let mut local: libc::tm = unsafe { std::mem::zeroed() };
    if unsafe { libc::localtime_r(&time, &mut local) }.is_null() { 0 } else { local.tm_gmtoff }
}

#[cfg(windows)]
fn offset(at: u64) -> i64 {
    use windows_sys::Win32::Foundation::{FILETIME, SYSTEMTIME};
    use windows_sys::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTime};
    let ticks = at.saturating_mul(10_000_000).saturating_add(116_444_736_000_000_000);
    let file = FILETIME { dwLowDateTime: ticks as u32, dwHighDateTime: (ticks >> 32) as u32 };
    let (mut utc, mut local): (SYSTEMTIME, SYSTEMTIME) = unsafe { (std::mem::zeroed(), std::mem::zeroed()) };
    if unsafe { FileTimeToSystemTime(&file, &mut utc) } == 0
        || unsafe { SystemTimeToTzSpecificLocalTime(std::ptr::null(), &utc, &mut local) } == 0
    {
        return 0;
    }
    let secs = |t: &SYSTEMTIME| days(t.wYear.into(), t.wMonth.into(), t.wDay.into()) * 86_400
        + i64::from(t.wHour) * 3600 + i64::from(t.wMinute) * 60 + i64::from(t.wSecond);
    secs(&local) - secs(&utc)
}

/// 현지 벽시계를 초로 센 값.
pub(super) fn wall(at: u64) -> i64 {
    at as i64 + offset(at)
}

/// 현지 날짜를 센 수 — 날이 바뀌었는지 볼 때 쓴다.
pub fn day(at: u64) -> i64 {
    wall(at).div_euclid(86_400)
}

/// 현지 시각을 0시부터 센 분.
pub fn minute(at: u64) -> i64 {
    wall(at).rem_euclid(86_400) / 60
}

fn from_wall(wall: i64) -> Option<u64> {
    // 서머타임 경계에서는 첫 어림의 시차가 그 순간의 시차와 다르다 — 한 번 더 맞춘다.
    let guess = wall - offset(u64::try_from(wall).ok()?);
    u64::try_from(wall - offset(u64::try_from(guess).ok()?)).ok()
}

/// `days_from_now` 일 뒤의 `minute`(0시부터 센 분).
pub fn on_day(now: u64, days_from_now: i64, minute: i64) -> Option<u64> {
    from_wall((day(now) + days_from_now) * 86_400 + minute * 60)
}

/// 알림 단추·CLI 가 보이는 시각 — `오늘 18:30`·`내일 09:00`·`12월 31일 09:00`.
pub fn label(at: u64, now: u64) -> String {
    let (then, today) = (wall(at), day(now));
    let day = then.div_euclid(86_400);
    let minute = minute(at);
    let clock = format!("{:02}:{:02}", minute / 60, minute % 60);
    let (y, m, d) = civil(day);
    match day - today {
        0 => format!("오늘 {clock}"),
        1 => format!("내일 {clock}"),
        -1 => format!("어제 {clock}"),
        _ if y == civil(today).0 => format!("{m}월 {d}일 {clock}"),
        _ => format!("{y}년 {m}월 {d}일 {clock}"),
    }
}

fn number(text: &str) -> Option<i64> {
    (!text.is_empty() && text.len() <= 4 && text.bytes().all(|b| b.is_ascii_digit())).then(|| text.parse().ok()).flatten()
}

/// `90분`·`2시간`·`1d` — 초.
fn span(text: &str) -> Option<u64> {
    let split = text.find(|c: char| !c.is_ascii_digit())?;
    let n = u64::try_from(number(&text[..split])?).ok()?;
    let unit = match &text[split..] {
        "분" | "m" | "min" => 60,
        "시간" | "h" => 3600,
        "일" | "d" => 86_400,
        _ => return None,
    };
    Some(n * unit)
}

fn date(text: &str) -> Option<(Option<i64>, i64, i64)> {
    let parts: Vec<i64> = text.split(['-', '/', '.']).map(number).collect::<Option<_>>()?;
    let (y, m, d) = match parts[..] {
        [y, m, d] => (Some(y), m, d),
        [m, d] => (None, m, d),
        _ => return None,
    };
    // 없는 날(2월 30일)은 다음 달로 넘기지 않고 거절한다.
    ((1..=12).contains(&m) && civil(days(y.unwrap_or(2024), m, d)) == (y.unwrap_or(2024), m, d)).then_some((y, m, d))
}

/// 적은 말을 앞으로 올 시각으로. 날짜 없이 이미 지난 시각이면 다음 날, 해 없이 지난 날짜면 다음 해다.
pub fn parse(text: &str, now: u64) -> Result<u64, String> {
    let fail = || format!("「{}」 — 18:30 · 오후 6시 · 내일 9:00 · 12-31 09:00 · +30분 꼴로 적어 주세요", text.trim());
    let joined = text.trim().replace('T', " ");
    let soon = joined.strip_prefix('+').or_else(|| joined.strip_suffix(" 뒤")).or_else(|| joined.strip_suffix(" 후"));
    if let Some(soon) = soon {
        return Ok(now + span(&soon.replace(' ', "")).ok_or_else(fail)?);
    }
    let today = day(now);
    let (mut day, mut hour, mut minute, mut half, mut dated) = (None, None, 0, None, None);
    for word in joined.split_whitespace() {
        match word {
            "오늘" | "today" if day.is_none() => day = Some(today),
            "내일" | "tomorrow" if day.is_none() => day = Some(today + 1),
            "모레" if day.is_none() => day = Some(today + 2),
            "오전" | "아침" | "am" => half = Some(0),
            "오후" | "저녁" | "밤" | "pm" => half = Some(12),
            _ => {
                if let Some((h, m)) = word.split_once(':').filter(|_| hour.is_none()) {
                    // `09:30:00` 의 초는 버린다.
                    (hour, minute) = (Some(number(h).ok_or_else(fail)?), number(m.split(':').next().unwrap_or(m)).ok_or_else(fail)?);
                } else if let Some((h, rest)) = word.split_once('시').filter(|_| hour.is_none()) {
                    hour = Some(number(h).ok_or_else(fail)?);
                    minute = match rest {
                        "" => 0,
                        "반" => 30,
                        rest => number(rest.strip_suffix('분').ok_or_else(fail)?).ok_or_else(fail)?,
                    };
                } else if let Some(m) = word.strip_suffix('분').filter(|_| hour.is_some()) {
                    minute = number(m).ok_or_else(fail)?;
                } else if let Some(d) = date(word).filter(|_| day.is_none()) {
                    dated = Some(d);
                    let year = d.0.unwrap_or_else(|| civil(today).0);
                    day = Some(days(year, d.1, d.2));
                } else {
                    return Err(fail());
                }
            }
        }
    }
    let mut hour = match hour {
        Some(hour) => hour,
        // 날짜만 적었으면 그날 아침.
        None if day.is_some() && half.is_none() => 9,
        None => return Err(fail()),
    };
    if let Some(half) = half {
        if !(1..=12).contains(&hour) {
            return Err(fail());
        }
        hour = hour % 12 + half;
    }
    if !(0..24).contains(&hour) || !(0..60).contains(&minute) {
        return Err(fail());
    }
    let at = |day: i64| from_wall(day * 86_400 + hour * 3600 + minute * 60).ok_or_else(fail);
    let when = at(day.unwrap_or(today))?;
    if when > now {
        return Ok(when);
    }
    match (day, dated) {
        (None, _) => at(today + 1),
        (_, Some((None, m, d))) => at(days(civil(today).0 + 1, m, d)),
        _ => Err(format!("{} 은 이미 지났어요", label(when, now))),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// 이 기기 시간대로 2026-12-24 19:40.
    fn now() -> u64 {
        from_wall(days(2026, 12, 24) * 86_400 + 19 * 3600 + 40 * 60).unwrap()
    }

    #[test]
    fn calendar_round_trips() {
        for n in [-1, 0, 59, 60, 11_016, 20_811, 50_000] {
            let (y, m, d) = civil(n);
            assert_eq!(days(y, m, d), n);
        }
        assert_eq!(civil(0), (1970, 1, 1));
        assert_eq!(days(2024, 2, 29) + 1, days(2024, 3, 1));
    }

    #[test]
    fn words_become_the_next_such_moment() {
        for (text, want) in [
            ("20:30", "오늘 20:30"), ("18:30", "내일 18:30"), ("저녁 9시", "오늘 21:00"), ("오후 11시 5분", "오늘 23:05"),
            ("밤 10시반", "오늘 22:30"), ("22시30분", "오늘 22:30"), ("내일", "내일 09:00"), ("내일 9:05", "내일 09:05"),
            ("모레 오전 12시", "12월 26일 00:00"), ("12-31 08:00", "12월 31일 08:00"), ("1/3", "2027년 1월 3일 09:00"),
            ("2027-02-01T07:15", "2027년 2월 1일 07:15"), ("+30분", "오늘 20:10"), ("+2h", "오늘 21:40"), ("30분 뒤", "오늘 20:10"),
            ("1시간 뒤", "오늘 20:40"),
        ] {
            assert_eq!(label(parse(text, now()).unwrap(), now()), want, "{text}");
        }
    }

    #[test]
    fn nonsense_and_the_past_are_refused() {
        for text in ["", "아무 때나", "25:00", "18:75", "오후 18시", "2-30 09:00", "오늘 09:00", "2025-01-01", "+3주", "30", "내일 모레"] {
            assert!(parse(text, now()).is_err(), "{text}");
        }
    }
}
