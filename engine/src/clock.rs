//! Calendar and time primitives: civil dates, the canonical UTC instant
//! ([`SimTime`]), the baseline's source timezone, and the exchange's
//! trading-session calendar.
//!
//! Hand-rolled on purpose (no `chrono`/`chrono-tz` dependency): the engine
//! needs exactly two DST rule sets and a handful of date operations, and every
//! one of them must be deterministic and reviewable. Dates use the proleptic
//! Gregorian calendar via Howard Hinnant's `days_from_civil` algorithms.
//!
//! Section 1 of the schema (simulation clock, tick phase) is not implemented
//! yet; this module supplies only the time *types* the other sections need
//! (timestamps, trading-day schedules). The schema's `DateTime<ET>` fields are
//! implemented as UTC [`SimTime`]s: one standard representation for a
//! deterministic benchmark. ET is used only to decide when the exchange is
//! open.

use serde::{Deserialize, Serialize, Serializer};
use std::fmt;

/// Minutes in a day.
const MINUTES_PER_DAY: i64 = 24 * 60;

/// A calendar date (proleptic Gregorian).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct Date {
    year: i32,
    month: u8,
    day: u8,
}

/// Day of the week.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Weekday {
    Mon,
    Tue,
    Wed,
    Thu,
    Fri,
    Sat,
    Sun,
}

impl Date {
    /// Construct a date, rejecting impossible ones (Feb 30, month 13, …).
    pub fn new(year: i32, month: u8, day: u8) -> Option<Self> {
        if !(1..=12).contains(&month) || day == 0 || day > days_in_month(year, month) {
            return None;
        }
        Some(Self { year, month, day })
    }

    /// Compile-time-checked constructor for literal dates in the crate.
    /// Panics during const evaluation (i.e. fails the build) if invalid.
    pub(crate) const fn ymd(year: i32, month: u8, day: u8) -> Self {
        assert!(month >= 1 && month <= 12 && day >= 1 && day <= 31);
        Self { year, month, day }
    }

    pub fn year(self) -> i32 {
        self.year
    }
    pub fn month(self) -> u8 {
        self.month
    }
    pub fn day(self) -> u8 {
        self.day
    }

    /// Days since 1970-01-01 (negative before it).
    pub fn days_since_epoch(self) -> i64 {
        // Hinnant, "chrono-Compatible Low-Level Date Algorithms".
        let y = i64::from(self.year) - i64::from(self.month <= 2);
        let era = y.div_euclid(400);
        let yoe = y - era * 400;
        let m = i64::from(self.month);
        let doy = (153 * (if m > 2 { m - 3 } else { m + 9 }) + 2) / 5 + i64::from(self.day) - 1;
        let doe = yoe * 365 + yoe / 4 - yoe / 100 + doy;
        era * 146_097 + doe - 719_468
    }

    /// Inverse of [`Date::days_since_epoch`].
    pub fn from_days_since_epoch(days: i64) -> Self {
        let z = days + 719_468;
        let era = z.div_euclid(146_097);
        let doe = z - era * 146_097;
        let yoe = (doe - doe / 1460 + doe / 36_524 - doe / 146_096) / 365;
        let doy = doe - (365 * yoe + yoe / 4 - yoe / 100);
        let mp = (5 * doy + 2) / 153;
        let day = (doy - (153 * mp + 2) / 5 + 1) as u8;
        let month = (if mp < 10 { mp + 3 } else { mp - 9 }) as u8;
        let year = (yoe + era * 400 + i64::from(month <= 2)) as i32;
        Self { year, month, day }
    }

    pub fn add_days(self, n: i64) -> Self {
        Self::from_days_since_epoch(self.days_since_epoch() + n)
    }

    pub fn weekday(self) -> Weekday {
        // 1970-01-01 was a Thursday.
        match (self.days_since_epoch() + 3).rem_euclid(7) {
            0 => Weekday::Mon,
            1 => Weekday::Tue,
            2 => Weekday::Wed,
            3 => Weekday::Thu,
            4 => Weekday::Fri,
            5 => Weekday::Sat,
            _ => Weekday::Sun,
        }
    }

    pub fn is_weekend(self) -> bool {
        matches!(self.weekday(), Weekday::Sat | Weekday::Sun)
    }

    /// The `n`th (1-based) `weekday` of a month.
    fn nth_weekday(year: i32, month: u8, weekday: Weekday, n: u8) -> Self {
        let first = Self {
            year,
            month,
            day: 1,
        };
        let offset = (weekday_index(weekday) - weekday_index(first.weekday())).rem_euclid(7);
        first.add_days(offset + 7 * (i64::from(n) - 1))
    }

    /// The last day of this date's month.
    pub fn end_of_month(self) -> Self {
        Self {
            day: days_in_month(self.year, self.month),
            ..self
        }
    }

    /// The same day `n` months later (earlier when negative), clamped to the
    /// end of a shorter month: Jan 31 + 1 month is Feb 28 (or 29).
    pub fn add_months(self, n: i32) -> Self {
        let m0 = self.year * 12 + i32::from(self.month) - 1 + n;
        let year = m0.div_euclid(12);
        let month = (m0.rem_euclid(12) + 1) as u8;
        Self {
            year,
            month,
            day: self.day.min(days_in_month(year, month)),
        }
    }

    /// `December 10, 2026`.
    pub fn long(self) -> String {
        format!(
            "{} {}, {}",
            MONTH_NAMES[usize::from(self.month) - 1],
            self.day,
            self.year
        )
    }

    /// The last `weekday` of a month.
    fn last_weekday(year: i32, month: u8, weekday: Weekday) -> Self {
        let last = Self {
            year,
            month,
            day: days_in_month(year, month),
        };
        let back = (weekday_index(last.weekday()) - weekday_index(weekday)).rem_euclid(7);
        last.add_days(-back)
    }
}

impl fmt::Display for Date {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "{:04}-{:02}-{:02}", self.year, self.month, self.day)
    }
}

impl Serialize for Date {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl std::str::FromStr for Date {
    type Err = String;
    /// Parses `YYYY-MM-DD`.
    fn from_str(s: &str) -> Result<Self, String> {
        let bad = || format!("invalid date {s:?}, expected YYYY-MM-DD");
        let b = s.as_bytes();
        if b.len() != 10 || b[4] != b'-' || b[7] != b'-' {
            return Err(bad());
        }
        let year = parse_digits(&b[0..4]).ok_or_else(bad)?;
        let month = parse_digits(&b[5..7]).ok_or_else(bad)?;
        let day = parse_digits(&b[8..10]).ok_or_else(bad)?;
        Date::new(year as i32, month as u8, day as u8).ok_or_else(bad)
    }
}

impl TryFrom<String> for Date {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}

/// English month names, January first.
pub const MONTH_NAMES: [&str; 12] = [
    "January",
    "February",
    "March",
    "April",
    "May",
    "June",
    "July",
    "August",
    "September",
    "October",
    "November",
    "December",
];

impl Weekday {
    /// `Monday` … `Sunday`.
    pub fn name(self) -> &'static str {
        match self {
            Weekday::Mon => "Monday",
            Weekday::Tue => "Tuesday",
            Weekday::Wed => "Wednesday",
            Weekday::Thu => "Thursday",
            Weekday::Fri => "Friday",
            Weekday::Sat => "Saturday",
            Weekday::Sun => "Sunday",
        }
    }
}

fn weekday_index(w: Weekday) -> i64 {
    w as i64
}

fn is_leap(year: i32) -> bool {
    (year % 4 == 0 && year % 100 != 0) || year % 400 == 0
}

fn days_in_month(year: i32, month: u8) -> u8 {
    match month {
        1 | 3 | 5 | 7 | 8 | 10 | 12 => 31,
        4 | 6 | 9 | 11 => 30,
        2 if is_leap(year) => 29,
        2 => 28,
        _ => 0,
    }
}

/// Parse ASCII decimal digits; `None` on any non-digit.
pub(crate) fn parse_digits(b: &[u8]) -> Option<u32> {
    if b.is_empty() {
        return None;
    }
    b.iter().try_fold(0u32, |acc, &c| {
        c.is_ascii_digit().then(|| acc * 10 + u32::from(c - b'0'))
    })
}

/// A wall-clock reading without a timezone: what the baseline Parquet files
/// store verbatim in their `datetime` column (`YYYY-MM-DD HH:MM:SS`).
///
/// Kept as minutes since 1970-01-01T00:00 *in the source's local time*. The
/// baseline's seconds field is always `00`; parsing rejects anything else so
/// no information is dropped silently.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
pub struct NaiveDateTime {
    local_minutes: i64,
}

impl NaiveDateTime {
    pub fn new(date: Date, hour: u8, minute: u8) -> Option<Self> {
        (hour < 24 && minute < 60).then(|| Self {
            local_minutes: date.days_since_epoch() * MINUTES_PER_DAY
                + i64::from(hour) * 60
                + i64::from(minute),
        })
    }

    /// Parse the baseline format `YYYY-MM-DD HH:MM:SS` (seconds must be `00`).
    pub fn parse_baseline(s: &str) -> Option<Self> {
        let b = s.as_bytes();
        if b.len() != 19 || b[10] != b' ' || b[13] != b':' || b[16] != b':' {
            return None;
        }
        let date: Date = s[0..10].parse().ok()?;
        let hour = parse_digits(&b[11..13])?;
        let minute = parse_digits(&b[14..16])?;
        let second = parse_digits(&b[17..19])?;
        if second != 0 {
            return None;
        }
        Self::new(date, hour as u8, minute as u8)
    }

    pub fn date(self) -> Date {
        Date::from_days_since_epoch(self.local_minutes.div_euclid(MINUTES_PER_DAY))
    }

    /// `(hour, minute)` of the wall clock.
    pub fn hm(self) -> (u8, u8) {
        let m = self.local_minutes.rem_euclid(MINUTES_PER_DAY);
        ((m / 60) as u8, (m % 60) as u8)
    }

    pub fn local_minutes(self) -> i64 {
        self.local_minutes
    }
}

impl fmt::Display for NaiveDateTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (h, m) = self.hm();
        write!(f, "{} {:02}:{:02}:00", self.date(), h, m)
    }
}

/// A simulation instant — the canonical time of the engine, in **UTC**.
///
/// Stored as whole minutes since the Unix epoch, so ordering and arithmetic
/// are unambiguous across every DST change. Serializes as RFC 3339 UTC
/// (`2026-12-09T21:00:00Z`): every published timestamp, archive record and
/// log line uses this one representation.
///
/// The simulation clock covers **all 24 hours** of every day, weekends and
/// holidays included ([`SimTime::next_hour`]); events and publications can
/// happen at any hour. US Eastern Time appears only as the *rule* for when the
/// exchange session is open ([`SimTime::market_slot`]), because NYSE hours are
/// defined in ET and move in UTC when US DST changes.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Deserialize)]
#[serde(try_from = "String")]
pub struct SimTime {
    utc_minutes: i64,
}

impl SimTime {
    pub fn from_utc_minutes(utc_minutes: i64) -> Self {
        Self { utc_minutes }
    }

    /// The instant `date hour:minute` UTC.
    pub fn from_utc(date: Date, hour: u8, minute: u8) -> Self {
        Self {
            utc_minutes: date.days_since_epoch() * MINUTES_PER_DAY
                + i64::from(hour) * 60
                + i64::from(minute),
        }
    }

    pub fn utc_minutes(self) -> i64 {
        self.utc_minutes
    }

    pub fn utc_date(self) -> Date {
        Date::from_days_since_epoch(self.utc_minutes.div_euclid(MINUTES_PER_DAY))
    }

    /// UTC `(hour, minute)`.
    pub fn utc_hm(self) -> (u8, u8) {
        let m = self.utc_minutes.rem_euclid(MINUTES_PER_DAY);
        ((m / 60) as u8, (m % 60) as u8)
    }

    /// The instant at which the US-Eastern wall clock reads `date hour:minute`.
    ///
    /// Used to place exchange-session boundaries. Within the 1–2 AM hours
    /// around a DST change the ET wall clock is skipped or repeated; nothing
    /// is scheduled there, and such readings resolve with the offset in force
    /// just before the change.
    pub fn from_et(date: Date, hour: u8, minute: u8) -> Self {
        let local = Self::from_utc(date, hour, minute).utc_minutes;
        let as_est = local + 5 * 60;
        if us_offset_minutes(as_est) == -5 * 60 {
            return Self {
                utc_minutes: as_est,
            };
        }
        Self {
            utc_minutes: local + 4 * 60,
        }
    }

    /// Convert a Europe/Warsaw (CET/CEST) wall-clock reading to an instant —
    /// the timezone the baseline's Stooq-sourced `datetime` column is
    /// recorded in.
    pub fn from_warsaw(naive: NaiveDateTime) -> Self {
        let local = naive.local_minutes();
        let as_cest = local - 2 * 60;
        if eu_offset_minutes(as_cest) == 2 * 60 {
            return Self {
                utc_minutes: as_cest,
            };
        }
        Self {
            utc_minutes: local - 60,
        }
    }

    /// US-Eastern offset at this instant, in minutes (`-300` EST / `-240` EDT).
    pub fn et_offset_minutes(self) -> i64 {
        us_offset_minutes(self.utc_minutes)
    }

    /// The US-Eastern calendar date — the exchange's trading date.
    pub fn et_date(self) -> Date {
        let local = self.utc_minutes + self.et_offset_minutes();
        Date::from_days_since_epoch(local.div_euclid(MINUTES_PER_DAY))
    }

    /// The US-Eastern wall-clock `(hour, minute)`.
    pub fn et_hm(self) -> (u8, u8) {
        let local = (self.utc_minutes + self.et_offset_minutes()).rem_euclid(MINUTES_PER_DAY);
        ((local / 60) as u8, (local % 60) as u8)
    }

    pub fn add_minutes(self, minutes: i64) -> Self {
        Self {
            utc_minutes: self.utc_minutes + minutes,
        }
    }

    /// This instant truncated to the top of its UTC hour.
    pub fn floor_hour(self) -> Self {
        Self {
            utc_minutes: self.utc_minutes - self.utc_minutes.rem_euclid(60),
        }
    }

    /// The next top-of-hour tick. The simulation clock advances hour by
    /// hour around the full 24-hour day; this is the step.
    pub fn next_hour(self) -> Self {
        self.floor_hour().add_minutes(60)
    }

    /// If this instant is the end of a regular-session hourly bar, its slot in
    /// [`SESSION_BAR_END_HOURS`] — i.e. the exchange is open and a bar closes
    /// now. `None` overnight, on weekends and holidays, and for off-grid
    /// instants. Events and media are *not* gated by this; only bars are.
    pub fn market_slot(self) -> Option<usize> {
        if !TradingCalendar::is_session(self.et_date()) {
            return None;
        }
        let (h, m) = self.et_hm();
        session_slot(h, m)
    }

    /// Whether the Nasdaq regular session (09:30–16:00 ET) is open.
    pub fn is_market_open(self) -> bool {
        let date = self.et_date();
        TradingCalendar::is_session(date)
            && self >= Self::from_et(date, 9, 30)
            && self < Self::from_et(date, 16, 0)
    }
}

impl fmt::Display for SimTime {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let (h, m) = self.utc_hm();
        write!(f, "{}T{:02}:{:02}:00Z", self.utc_date(), h, m)
    }
}

impl Serialize for SimTime {
    fn serialize<S: Serializer>(&self, s: S) -> Result<S::Ok, S::Error> {
        s.collect_str(self)
    }
}

impl std::str::FromStr for SimTime {
    type Err = String;
    /// Parses exactly the form [`SimTime`] renders: `YYYY-MM-DDTHH:MM:00Z`.
    fn from_str(s: &str) -> Result<Self, String> {
        let bad = || format!("invalid timestamp {s:?}, expected YYYY-MM-DDTHH:MM:00Z");
        let b = s.as_bytes();
        if b.len() != 20 || b[10] != b'T' || b[13] != b':' || b[16] != b':' || b[19] != b'Z' {
            return Err(bad());
        }
        let date: Date = s[0..10].parse().map_err(|_| bad())?;
        let hour = parse_digits(&b[11..13]).ok_or_else(bad)?;
        let minute = parse_digits(&b[14..16]).ok_or_else(bad)?;
        if hour > 23 || minute > 59 || &b[17..19] != b"00" {
            return Err(bad());
        }
        Ok(Self::from_utc(date, hour as u8, minute as u8))
    }
}

impl TryFrom<String> for SimTime {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        s.parse()
    }
}

/// UTC minutes at `date` `hour`:00 UTC.
fn utc_at(date: Date, hour: i64) -> i64 {
    date.days_since_epoch() * MINUTES_PER_DAY + hour * 60
}

/// US Eastern offset at a UTC instant. DST (EDT, UTC−4) runs from the second
/// Sunday of March 02:00 EST (07:00 UTC) to the first Sunday of November
/// 02:00 EDT (06:00 UTC) — the rule in force since 2007.
fn us_offset_minutes(utc_minutes: i64) -> i64 {
    let year = Date::from_days_since_epoch(utc_minutes.div_euclid(MINUTES_PER_DAY)).year;
    let start = utc_at(Date::nth_weekday(year, 3, Weekday::Sun, 2), 7);
    let end = utc_at(Date::nth_weekday(year, 11, Weekday::Sun, 1), 6);
    if (start..end).contains(&utc_minutes) {
        -4 * 60
    } else {
        -5 * 60
    }
}

/// Central European offset at a UTC instant. Summer time (CEST, UTC+2) runs
/// from the last Sunday of March 01:00 UTC to the last Sunday of October
/// 01:00 UTC (EU rule since 1996).
fn eu_offset_minutes(utc_minutes: i64) -> i64 {
    let year = Date::from_days_since_epoch(utc_minutes.div_euclid(MINUTES_PER_DAY)).year;
    let start = utc_at(Date::last_weekday(year, 3, Weekday::Sun), 1);
    let end = utc_at(Date::last_weekday(year, 10, Weekday::Sun), 1);
    if (start..end).contains(&utc_minutes) {
        2 * 60
    } else {
        60
    }
}

/// Regular-session hourly bar slots, identified by the ET hour at which the
/// bar *ends*: 10:00 (the 09:30–10:00 opening half hour) through 16:00 (the
/// closing bar). Seven bars per full session.
pub const SESSION_BAR_END_HOURS: [u8; 7] = [10, 11, 12, 13, 14, 15, 16];

/// Index into [`SESSION_BAR_END_HOURS`] for a bar ending at `hour` ET on the
/// hour, or `None` for pre/after-market prints.
pub fn session_slot(hour: u8, minute: u8) -> Option<usize> {
    if minute != 0 {
        return None;
    }
    SESSION_BAR_END_HOURS.iter().position(|&h| h == hour)
}

/// A trading session counter. Day 0 is the baseline's final session (the
/// last real close); day 1 is the simulation's first round.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TradingDay(pub u64);

/// US equity-market session calendar (Nasdaq, which observes the NYSE
/// full-day holiday schedule): weekdays minus the holiday rules.
///
/// Implements the standing NYSE holiday schedule (New Year's Day, MLK Day,
/// Washington's Birthday, Good Friday, Memorial Day, Juneteenth,
/// Independence Day, Labor Day, Thanksgiving, Christmas, with Saturday →
/// Friday and Sunday → Monday observance). One-off closures (national days
/// of mourning, weather) are not predictable and are not modelled; early
/// closes are treated as full sessions.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TradingCalendar {
    day0: Date,
}

impl TradingCalendar {
    /// Anchor the calendar: `day0` is [`TradingDay(0)`](TradingDay).
    pub fn new(day0: Date) -> Self {
        Self { day0 }
    }

    pub fn day0(&self) -> Date {
        self.day0
    }

    pub fn is_session(date: Date) -> bool {
        !date.is_weekend() && !is_nyse_holiday(date)
    }

    /// The first session strictly after `date`.
    pub fn next_session(date: Date) -> Date {
        let mut d = date.add_days(1);
        while !Self::is_session(d) {
            d = d.add_days(1);
        }
        d
    }

    /// The calendar date of trading day `n` (counted in sessions after day 0).
    pub fn date_of(&self, n: TradingDay) -> Date {
        let mut d = self.day0;
        for _ in 0..n.0 {
            d = Self::next_session(d);
        }
        d
    }
}

/// NYSE full-day holiday rules.
pub fn is_nyse_holiday(date: Date) -> bool {
    let y = date.year;
    let observed = |d: Date| match d.weekday() {
        Weekday::Sat => d.add_days(-1),
        Weekday::Sun => d.add_days(1),
        _ => d,
    };
    let fixed = |m: u8, d: u8| {
        observed(Date {
            year: y,
            month: m,
            day: d,
        })
    };
    // New Year's Day: when Jan 1 is a Saturday, NYSE does NOT close on the
    // preceding Dec 31 (year-end close), so only the Sunday rule applies.
    let new_year = {
        let d = Date {
            year: y,
            month: 1,
            day: 1,
        };
        if d.weekday() == Weekday::Sun {
            d.add_days(1)
        } else {
            d
        }
    };
    let juneteenth = (y >= 2022).then(|| fixed(6, 19));
    let holidays = [
        Some(new_year),
        Some(Date::nth_weekday(y, 1, Weekday::Mon, 3)), // MLK Day
        Some(Date::nth_weekday(y, 2, Weekday::Mon, 3)), // Washington's Birthday
        Some(easter_sunday(y).add_days(-2)),            // Good Friday
        Some(Date::last_weekday(y, 5, Weekday::Mon)),   // Memorial Day
        juneteenth,                                     // Juneteenth (from 2022)
        Some(fixed(7, 4)),                              // Independence Day
        Some(Date::nth_weekday(y, 9, Weekday::Mon, 1)), // Labor Day
        Some(Date::nth_weekday(y, 11, Weekday::Thu, 4)), // Thanksgiving
        Some(fixed(12, 25)),                            // Christmas
    ];
    holidays.contains(&Some(date))
}

/// Gregorian Easter Sunday (anonymous Gregorian algorithm).
fn easter_sunday(year: i32) -> Date {
    let a = year % 19;
    let b = year / 100;
    let c = year % 100;
    let d = b / 4;
    let e = b % 4;
    let f = (b + 8) / 25;
    let g = (b - f + 1) / 3;
    let h = (19 * a + b - d - g + 15) % 30;
    let i = c / 4;
    let k = c % 4;
    let l = (32 + 2 * e + 2 * i - h - k) % 7;
    let m = (a + 11 * h + 22 * l) / 451;
    let month = (h + l - 7 * m + 114) / 31;
    let day = (h + l - 7 * m + 114) % 31 + 1;
    Date {
        year,
        month: month as u8,
        day: day as u8,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn d(s: &str) -> Date {
        s.parse().unwrap()
    }

    #[test]
    fn civil_roundtrip_and_weekday() {
        for days in -800_000..800_000i64 {
            if days % 997 != 0 {
                continue;
            }
            let date = Date::from_days_since_epoch(days);
            assert_eq!(date.days_since_epoch(), days);
        }
        assert_eq!(d("1970-01-01").days_since_epoch(), 0);
        assert_eq!(d("2026-12-09").weekday(), Weekday::Wed);
        assert_eq!(d("2024-02-29").add_days(1), d("2024-03-01"));
        assert!(Date::new(2026, 2, 29).is_none());
        assert!("2026-13-01".parse::<Date>().is_err());
    }

    #[test]
    fn baseline_datetime_parsing() {
        let n = NaiveDateTime::parse_baseline("2026-12-09 22:00:00").unwrap();
        assert_eq!(n.date(), d("2026-12-09"));
        assert_eq!(n.hm(), (22, 0));
        assert_eq!(n.to_string(), "2026-12-09 22:00:00");
        assert!(NaiveDateTime::parse_baseline("2026-12-09 22:00:01").is_none());
        assert!(NaiveDateTime::parse_baseline("2026-12-09T22:00:00").is_none());
        assert!(NaiveDateTime::parse_baseline("2026-12-09 24:00:00").is_none());
    }

    fn warsaw(s: &str) -> SimTime {
        SimTime::from_warsaw(NaiveDateTime::parse_baseline(s).unwrap())
    }

    fn et(t: SimTime) -> String {
        let (h, m) = t.et_hm();
        format!("{} {:02}:{:02}", t.et_date(), h, m)
    }

    /// The baseline's hour column only lines up with the 10:00–16:00 ET bar
    /// grid if it is Warsaw time; these cases cover the normal 6-hour gap and
    /// both 5-hour windows where US and EU DST disagree (all observed in
    /// `config/baseline/v1`).
    #[test]
    fn warsaw_bars_land_on_the_et_session_grid() {
        // Winter: CET (UTC+1) vs EST (UTC-5).
        assert_eq!(
            warsaw("2026-12-09 16:00:00").to_string(),
            "2026-12-09T15:00:00Z"
        );
        assert_eq!(et(warsaw("2026-12-09 16:00:00")), "2026-12-09 10:00");
        assert_eq!(et(warsaw("2026-12-09 22:00:00")), "2026-12-09 16:00");
        // US on EDT, EU still on CET (2nd Sun Mar -> last Sun Mar).
        assert_eq!(et(warsaw("2026-03-10 15:00:00")), "2026-03-10 10:00");
        assert_eq!(et(warsaw("2026-03-27 21:00:00")), "2026-03-27 16:00");
        // Summer: CEST (UTC+2) vs EDT (UTC-4).
        assert_eq!(et(warsaw("2026-03-30 16:00:00")), "2026-03-30 10:00");
        assert_eq!(et(warsaw("2026-07-01 22:00:00")), "2026-07-01 16:00");
        // EU back on CET, US still on EDT (last Sun Oct -> 1st Sun Nov).
        assert_eq!(et(warsaw("2026-10-27 15:00:00")), "2026-10-27 10:00");
        assert_eq!(et(warsaw("2026-11-02 16:00:00")), "2026-11-02 10:00");
    }

    #[test]
    fn utc_is_the_canonical_rendering() {
        let t = SimTime::from_utc(d("2026-12-10"), 3, 0);
        assert_eq!(t.to_string(), "2026-12-10T03:00:00Z");
        assert_eq!(
            serde_json::to_string(&t).unwrap(),
            "\"2026-12-10T03:00:00Z\""
        );
        // 15:00 ET in winter is 20:00 UTC; in summer 19:00 UTC.
        assert_eq!(
            SimTime::from_et(d("2026-12-10"), 15, 0).to_string(),
            "2026-12-10T20:00:00Z"
        );
        assert_eq!(
            SimTime::from_et(d("2026-07-10"), 15, 0).to_string(),
            "2026-07-10T19:00:00Z"
        );
        for date in ["2026-01-15", "2026-03-09", "2026-07-04", "2026-11-02"] {
            let t = SimTime::from_et(d(date), 9, 30);
            assert_eq!(t.et_date(), d(date));
            assert_eq!(t.et_hm(), (9, 30));
        }
    }

    /// The clock ticks every hour of every day; the market is open for only
    /// some of them, and bars close only on session slots.
    #[test]
    fn hourly_clock_covers_full_days_and_gates_only_bars() {
        // Friday 2026-12-11 00:00Z through Monday 2026-12-14 00:00Z.
        let mut t = SimTime::from_utc(d("2026-12-11"), 0, 0);
        let end = SimTime::from_utc(d("2026-12-14"), 0, 0);
        let (mut ticks, mut bar_ticks) = (0, 0);
        while t < end {
            ticks += 1;
            if t.market_slot().is_some() {
                bar_ticks += 1;
                assert!(t.et_date().weekday() == Weekday::Fri);
            }
            t = t.next_hour();
        }
        assert_eq!(ticks, 72, "every hour, weekend included");
        assert_eq!(bar_ticks, 7, "one session of hourly bars on the Friday");
        assert!(SimTime::from_et(d("2026-12-11"), 12, 0).is_market_open());
        assert!(!SimTime::from_et(d("2026-12-11"), 20, 0).is_market_open());
        assert!(!SimTime::from_et(d("2026-12-12"), 12, 0).is_market_open());
        assert_eq!(
            SimTime::from_utc(d("2026-12-11"), 5, 37)
                .next_hour()
                .utc_hm(),
            (6, 0)
        );
    }

    #[test]
    fn nyse_holidays_2026() {
        let expected = [
            "2026-01-01",
            "2026-01-19",
            "2026-02-16",
            "2026-04-03",
            "2026-05-25",
            "2026-06-19",
            "2026-07-03",
            "2026-09-07",
            "2026-11-26",
            "2026-12-25",
        ];
        let mut got = vec![];
        let mut day = d("2026-01-01");
        while day.year() == 2026 {
            if is_nyse_holiday(day) {
                got.push(day.to_string());
            }
            day = day.add_days(1);
        }
        assert_eq!(got, expected);
    }

    #[test]
    fn trading_days_count_sessions_from_day0() {
        let cal = TradingCalendar::new(d("2026-12-09"));
        assert_eq!(cal.date_of(TradingDay(0)), d("2026-12-09"));
        assert_eq!(cal.date_of(TradingDay(1)), d("2026-12-10"));
        assert_eq!(cal.date_of(TradingDay(3)), d("2026-12-14")); // skips weekend
        assert_eq!(
            TradingCalendar::next_session(d("2026-12-24")),
            d("2026-12-28")
        );
    }

    #[test]
    fn session_slots() {
        assert_eq!(session_slot(10, 0), Some(0));
        assert_eq!(session_slot(16, 0), Some(6));
        assert_eq!(session_slot(17, 0), None);
        assert_eq!(session_slot(10, 30), None);
    }
}
