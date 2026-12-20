//! Local times and play durations of RetroArch and ES-DE files (tanda C
//! spec §6.5). Frontends write local time without a zone; it is turned
//! into Unix seconds with an explicit UTC offset the caller passes (the
//! webview's, or the CLI's `--utc-offset`, or this computer's). No time
//! zone crate (C21). Untrusted text is checked to be ASCII first and read
//! by characters, never sliced at byte offsets.

/// A civil date and time, no zone.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct CivilTime {
    pub y: i32,
    pub mo: u32,
    pub d: u32,
    pub h: u32,
    pub mi: u32,
    pub s: u32,
}

fn is_leap(y: i32) -> bool {
    (y % 4 == 0 && y % 100 != 0) || y % 400 == 0
}

fn days_in_month(y: i32, m: u32) -> u32 {
    match m {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(y) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Days since 1970-01-01 of a civil date (Howard Hinnant's algorithm).
fn days_from_civil(y: i32, m: u32, d: u32) -> i64 {
    let y = i64::from(y) - i64::from(m <= 2);
    let era = y.div_euclid(400);
    let yoe = y - era * 400;
    let m = i64::from(m);
    let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(d) - 1;
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
    era * 146_097 + doe - 719_468
}

impl CivilTime {
    fn valid(&self) -> bool {
        (1970..=2100).contains(&self.y)
            && (1..=12).contains(&self.mo)
            && self.d >= 1
            && self.d <= days_in_month(self.y, self.mo)
            && self.h < 24
            && self.mi < 60
            && self.s < 60
    }

    /// Unix seconds of this local time at UTC offset `offset_secs`
    /// (east positive: `+01:00` is `3600`).
    pub fn to_unix(&self, offset_secs: i32) -> i64 {
        days_from_civil(self.y, self.mo, self.d) * 86_400
            + i64::from(self.h) * 3600
            + i64::from(self.mi) * 60
            + i64::from(self.s)
            - i64::from(offset_secs)
    }
}

/// The ASCII digits of `s` as numbers, when every char of `s` is one.
fn digits(s: &str) -> Option<Vec<u32>> {
    s.chars()
        .map(|c| c.to_digit(10).filter(|_| c.is_ascii_digit()))
        .collect()
}

fn number(d: &[u32]) -> u32 {
    d.iter().fold(0, |acc, x| acc * 10 + x)
}

/// Parses ES-DE's `YYYYMMDDTHHMMSS` and RetroArch's `YYYY-MM-DD HH:MM:SS`.
/// Anything else (another length, a non-ASCII digit, an impossible date)
/// is `None`.
pub fn parse_local(s: &str) -> Option<CivilTime> {
    let s = s.trim();
    if !s.is_ascii() {
        return None;
    }
    let chars: Vec<char> = s.chars().collect();
    let (date, time): (String, String) = match chars.len() {
        // 20261340T256161
        15 if chars[8] == 'T' => (chars[..8].iter().collect(), chars[9..].iter().collect()),
        // 2026-01-02 10:00:00
        19 if chars[4] == '-'
            && chars[7] == '-'
            && chars[10] == ' '
            && chars[13] == ':'
            && chars[16] == ':' =>
        {
            let pick = |idx: &[usize]| idx.iter().map(|&i| chars[i]).collect::<String>();
            (
                pick(&[0, 1, 2, 3, 5, 6, 8, 9]),
                pick(&[11, 12, 14, 15, 17, 18]),
            )
        }
        _ => return None,
    };
    let date = digits(&date)?;
    let time = digits(&time)?;
    if date.len() != 8 || time.len() != 6 {
        return None;
    }
    let t = CivilTime {
        y: i32::try_from(number(&date[..4])).ok()?,
        mo: number(&date[4..6]),
        d: number(&date[6..8]),
        h: number(&time[..2]),
        mi: number(&time[2..4]),
        s: number(&time[4..6]),
    };
    t.valid().then_some(t)
}

/// The largest play time read, in hours (100 000 h, C7).
const MAX_RUNTIME_HOURS: u64 = 100_000;

/// RetroArch's `runtime` `H:MM:SS` (hours unpadded) in seconds; minutes and
/// seconds below 60, hours at most 100 000.
pub fn parse_runtime(s: &str) -> Option<u64> {
    let s = s.trim();
    if !s.is_ascii() {
        return None;
    }
    let mut parts = s.split(':');
    let (h, m, sec) = (parts.next()?, parts.next()?, parts.next()?);
    if parts.next().is_some() || h.is_empty() || h.len() > 6 || m.len() != 2 || sec.len() != 2 {
        return None;
    }
    let num = |p: &str| -> Option<u64> {
        digits(p).map(|d| d.iter().fold(0u64, |acc, x| acc * 10 + u64::from(*x)))
    };
    let (h, m, sec) = (num(h)?, num(m)?, num(sec)?);
    if h > MAX_RUNTIME_HOURS || m >= 60 || sec >= 60 {
        return None;
    }
    Some(h * 3600 + m * 60 + sec)
}

/// This computer's current UTC offset in seconds (Unix: `tm_gmtoff`);
/// `None` where it cannot be read.
#[cfg(unix)]
pub fn local_offset_secs() -> Option<i32> {
    // SAFETY: time(NULL) has no preconditions; localtime_r writes into
    // the zeroed `tm` we own and returns NULL on failure.
    let (ok, tm) = unsafe {
        let now = libc::time(std::ptr::null_mut());
        let mut tm: libc::tm = std::mem::zeroed();
        let ok = !libc::localtime_r(&now, &mut tm).is_null();
        (ok, tm)
    };
    if !ok {
        return None;
    }
    i32::try_from(tm.tm_gmtoff)
        .ok()
        .filter(|o| o.abs() <= 14 * 3600)
}

/// This computer's current UTC offset in seconds; `None` off Unix.
#[cfg(not(unix))]
pub fn local_offset_secs() -> Option<i32> {
    None
}

/// Parses `±HH:MM` (also `Z`, `+HH`, `±HHMM`) into seconds east of UTC,
/// within −14:00…+14:00.
pub fn parse_utc_offset(s: &str) -> Option<i32> {
    let s = s.trim();
    if s.eq_ignore_ascii_case("z") || s == "0" {
        return Some(0);
    }
    if !s.is_ascii() {
        return None;
    }
    let (sign, rest) = match s.chars().next()? {
        '+' => (1, s.get(1..)?),
        '-' => (-1, s.get(1..)?),
        _ => return None,
    };
    let compact: String = rest.chars().filter(|c| *c != ':').collect();
    let d = digits(&compact)?;
    let (h, m) = match d.len() {
        2 => (number(&d), 0),
        4 => (number(&d[..2]), number(&d[2..])),
        _ => return None,
    };
    if m >= 60 || (h * 60 + m) > 14 * 60 || rest.matches(':').count() > 1 {
        return None;
    }
    Some(sign * i32::try_from(h * 3600 + m * 60).ok()?)
}

/// A person's `YYYY-MM-DD` (the CLI's `--last-played`) at local midnight.
pub fn parse_date(s: &str) -> Option<CivilTime> {
    let s = s.trim();
    if !s.is_ascii() || s.chars().count() != 10 {
        return None;
    }
    parse_local(&format!("{s} 00:00:00"))
}

/// A person's play time: `H:MM` or `H:MM:SS` (hours unpadded).
pub fn parse_play_time(s: &str) -> Option<u64> {
    let s = s.trim();
    match s.matches(':').count() {
        1 => parse_runtime(&format!("{s}:00")),
        2 => parse_runtime(s),
        _ => None,
    }
}

/// The civil date of Unix time `t` at UTC offset `offset_secs` (Howard
/// Hinnant's inverse), for printing.
pub fn civil_date(t: i64, offset_secs: i32) -> (i64, u32, u32) {
    let z = (t + i64::from(offset_secs)).div_euclid(86_400) + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z - era * 146_097;
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = (doy - (153 * mp + 2) / 5 + 1) as u32;
    let m = if mp < 10 { mp + 3 } else { mp - 9 } as u32;
    let y = yoe + era * 400 + i64::from(m <= 2);
    (y, m, d)
}
