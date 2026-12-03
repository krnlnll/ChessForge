//! Nightly engine tournament: once a day, at an hour you choose, the app runs a
//! round-robin between the engines you picked; results feed the same internal
//! Elo leaderboard as every tournament. It only runs while the app is open (it
//! never wakes or starts the computer); if the app was closed at that hour, it
//! runs the next time the app opens on the same day.
use serde::{Deserialize, Serialize};

pub const KEY: &str = "nightly";
pub const LAST_KEY: &str = "nightlyLast";

fn hour() -> u32 {
    3
}
fn ms() -> u64 {
    300
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
#[serde(rename_all = "camelCase")]
pub struct Config {
    #[serde(default)]
    pub enabled: bool,
    /// Local hour, 0..23.
    #[serde(default = "hour")]
    pub hour: u32,
    /// Saved engine or preset ids.
    #[serde(default)]
    pub engines: Vec<String>,
    #[serde(default = "ms")]
    pub move_time_ms: u64,
    /// Local time = UTC - this many minutes (JavaScript's getTimezoneOffset).
    #[serde(default)]
    pub tz_offset_min: i64,
}

impl Default for Config {
    fn default() -> Self {
        Config { enabled: false, hour: hour(), engines: vec![], move_time_ms: ms(), tz_offset_min: 0 }
    }
}

pub fn validate(c: &Config) -> Result<(), String> {
    if c.hour > 23 {
        return Err("the hour must be 0-23".into());
    }
    if c.enabled && c.engines.len() < 2 {
        return Err("pick at least two engines for the nightly tournament".into());
    }
    if !(100..=10_000).contains(&c.move_time_ms) {
        return Err("time per move must be 0.1-10 s".into());
    }
    Ok(())
}

/// (local day number, local hour) for a UTC unix time.
pub fn local(utc_secs: i64, tz_offset_min: i64) -> (i64, u32) {
    let t = utc_secs - tz_offset_min * 60;
    (t.div_euclid(86_400), (t.rem_euclid(86_400) / 3600) as u32)
}

/// "YYYY-MM-DD" for a day number since 1970-01-01 (proleptic Gregorian calendar).
pub fn ymd(day: i64) -> String {
    // Howard Hinnant's days-to-civil algorithm.
    let z = day + 719_468;
    let era = z.div_euclid(146_097);
    let doe = z.rem_euclid(146_097);
    let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
    let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
    let mp = (5 * doy + 2) / 153;
    let d = doy - (153 * mp + 2) / 5 + 1;
    let m = if mp < 10 { mp + 3 } else { mp - 9 };
    let y = yoe + era * 400 + i64::from(m <= 2);
    format!("{:04}-{:02}-{:02}", y, m, d)
}

/// Should the nightly run start now? `last_day` = local day of the last run.
pub fn due(c: &Config, utc_secs: i64, last_day: Option<i64>) -> bool {
    let (day, h) = local(utc_secs, c.tz_offset_min);
    c.enabled && c.engines.len() >= 2 && h >= c.hour && last_day != Some(day)
}

/// Seconds to wait before checking again: until the run hour if it is ahead
/// today, else until tomorrow's; at most 15 minutes so settings changes apply.
pub fn wait_secs(c: &Config, utc_secs: i64) -> u64 {
    let t = utc_secs - c.tz_offset_min * 60;
    let into_day = t.rem_euclid(86_400);
    let target = c.hour as i64 * 3600;
    let until = if into_day < target { target - into_day } else { 86_400 - into_day + target };
    until.clamp(30, 900) as u64
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn runs_once_a_day_after_the_hour_in_local_time() {
        // 2026-12-03 02:30 UTC; the user is UTC-3 (offset +180): 23:30 local on the 2nd.
        let t = 1_796_265_000;
        let c = Config { enabled: true, hour: 3, engines: vec!["a".into(), "b".into()], move_time_ms: 300, tz_offset_min: 180 };
        let (day, h) = local(t, 180);
        assert_eq!(h, 23);
        assert!(due(&c, t, None), "23:30 is after 03:00 and it has not run today");
        assert!(!due(&c, t, Some(day)), "already ran today");
        let early = Config { hour: 23, ..c.clone() };
        assert!(due(&early, t, Some(day - 1)));
        let late = t - 23 * 3600; // 00:30 local
        assert!(!due(&c, late, Some(day - 1)), "before the hour");
        assert_eq!(wait_secs(&c, late), 900, "capped at 15 minutes");
        assert!(!due(&Config { enabled: false, ..c.clone() }, t, None));
        assert!(validate(&Config { engines: vec!["a".into()], ..c.clone() }).is_err());
        assert!(validate(&Config { hour: 24, ..c.clone() }).is_err());
        assert!(validate(&c).is_ok());
        assert_eq!(ymd(day), "2026-12-02");
        assert_eq!(ymd(0), "1970-01-01");
        assert_eq!(ymd(11_016), "2000-02-29");
    }
}
