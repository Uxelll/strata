//! Timestamps. History entries are named by UTC time, so names sort by age.

use std::path::{Path, PathBuf};
use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};

pub fn now() -> i64 {
    SystemTime::now().duration_since(UNIX_EPOCH).map_or(0, |d| d.as_secs() as i64)
}

/// (year, month, day, hour, minute, second)
fn civil(t: i64) -> (i64, i64, i64, i64, i64, i64) {
    let (days, secs) = (t.div_euclid(86400), t.rem_euclid(86400));
    // Count from 0000-03-01, so leap days fall at the end of a year.
    let z = days + 719_468;
    let (era, doe) = (z.div_euclid(146_097), z.rem_euclid(146_097));
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let month = if mp < 10 { mp + 3 } else { mp - 9 };
    let year = yoe + era * 400 + i64::from(month <= 2);
    (year, month, doy - (153 * mp + 2) / 5 + 1, secs / 3600, secs / 60 % 60, secs % 60)
}

pub fn stamp(t: i64) -> String {
    let (y, mo, d, h, mi, s) = civil(t);
    format!("{y:04}{mo:02}{d:02}-{h:02}{mi:02}{s:02}")
}

pub fn parse_stamp(name: &str) -> Option<i64> {
    let part = |from: usize, to: usize| name.get(from..to)?.parse::<i64>().ok();
    if name.as_bytes().get(8) != Some(&b'-') {
        return None;
    }
    let (y, m, d) = (part(0, 4)?, part(4, 6)?, part(6, 8)?);
    let (y, mp) = if m > 2 { (y, m - 3) } else { (y - 1, m + 9) };
    let (era, yoe) = (y.div_euclid(400), y.rem_euclid(400));
    let doe = yoe * 365 + yoe / 4 - yoe / 100 + (153 * mp + 2) / 5 + d - 1;
    let days = era * 146_097 + doe - 719_468;
    Some(days * 86400 + part(9, 11)? * 3600 + part(11, 13)? * 60 + part(13, 15)?)
}

/// A free path in `dir` named after the current time. Moves forward a second at
/// a time on collision, which also covers clocks stuck at the same boot time.
pub fn unused_name(dir: &Path, suffix: &str) -> PathBuf {
    let taken: Vec<String> = std::fs::read_dir(dir)
        .map(|d| d.flatten().map(|e| e.file_name().to_string_lossy().into_owned()).collect())
        .unwrap_or_default();
    let free = (now()..).map(stamp).find(|s| !taken.iter().any(|t| t.starts_with(s.as_str())));
    dir.join(format!("{}{suffix}", free.unwrap_or_default()))
}

/// Local time for display, using the current UTC offset.
pub fn local(t: i64) -> String {
    static OFFSET: OnceLock<i64> = OnceLock::new();
    let offset = OFFSET.get_or_init(|| {
        let z = crate::files::run("date", &["+%z"]).unwrap_or_default();
        let hhmm: i64 = z.trim().parse().unwrap_or(0);
        hhmm / 100 * 3600 + hhmm % 100 * 60
    });
    let (y, mo, d, h, mi, _) = civil(t + offset);
    format!("{y:04}-{mo:02}-{d:02} {h:02}:{mi:02}")
}

pub fn ago(t: i64) -> String {
    match now() - t {
        s if s < 60 => "just now".into(),
        s if s < 3600 => format!("{}m ago", s / 60),
        s if s < 86400 => format!("{}h ago", s / 3600),
        s => format!("{}d ago", s / 86400),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stamps_round_trip() {
        assert_eq!(stamp(951_782_400), "20000229-000000");
        for t in [0, 951_782_399, 951_868_800, 1_798_061_710, 4_107_542_400] {
            assert_eq!(parse_stamp(&stamp(t)), Some(t));
        }
        assert_eq!(parse_stamp("lost+found"), None);
    }
}
