//! Exact display formatting, for documents that state figures precisely:
//! filings, press releases, official notices and data releases. Every such
//! figure goes through here, so a page's rounding is uniform and testable.
//! Journalism generalizes instead, through [`super::approx`].

use crate::clock::{Date, MONTH_NAMES, SimTime};
use serde::Serialize;

/// One instant in the forms pages print it.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Dateline {
    /// RFC 3339, for `<time datetime=…>`.
    pub iso: String,
    /// UTC date: `December 10, 2026`.
    pub date: String,
    /// `21:00 UTC`.
    pub time: String,
    /// US-Eastern date: `December 10, 2026`.
    pub et_date: String,
    /// `Dec. 10, 2026`.
    pub et_short: String,
    /// `4:05 p.m. ET`.
    pub et_time: String,
    /// US-Eastern weekday: `Thursday`.
    pub et_weekday: &'static str,
    /// `2026/12/10`, for URL paths.
    pub path: String,
}

/// AP-style month abbreviations.
const MONTH_ABBR: [&str; 12] = [
    "Jan.", "Feb.", "March", "April", "May", "June", "July", "Aug.", "Sept.", "Oct.", "Nov.",
    "Dec.",
];

pub fn dateline(at: SimTime) -> Dateline {
    let d = at.utc_date();
    let (h, m) = at.utc_hm();
    let e = at.et_date();
    let (eh, em) = at.et_hm();
    let (h12, meridiem) = match eh {
        0 => (12, "a.m."),
        1..=11 => (eh, "a.m."),
        12 => (12, "p.m."),
        _ => (eh - 12, "p.m."),
    };
    Dateline {
        iso: at.to_string(),
        date: d.long(),
        time: format!("{h:02}:{m:02} UTC"),
        et_date: e.long(),
        et_short: format!(
            "{} {}, {}",
            MONTH_ABBR[usize::from(e.month()) - 1],
            e.day(),
            e.year()
        ),
        et_time: format!("{h12}:{em:02} {meridiem} ET"),
        et_weekday: e.weekday().name(),
        path: format!("{:04}/{:02}/{:02}", e.year(), e.month(), e.day()),
    }
}

/// `December 10, 2026`.
pub fn long_date(d: Date) -> String {
    d.long()
}

/// `December 2026`.
pub fn month_year(d: Date) -> String {
    format!("{} {}", MONTH_NAMES[usize::from(d.month()) - 1], d.year())
}

/// A relative change: its rounded size and direction.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Change {
    /// `"up"`, `"down"` or `"unchanged"` (rounds to 0.0%).
    pub direction: &'static str,
    /// Size as a percentage, e.g. `"4.2%"`.
    pub percent: String,
}

/// `fraction` = new / old − 1.
pub fn change(fraction: f64) -> Change {
    let text = percent(fraction.abs());
    let direction = if text == percent(0.0) {
        "unchanged"
    } else if fraction > 0.0 {
        "up"
    } else {
        "down"
    };
    Change {
        direction,
        percent: text,
    }
}

/// `0.215` → `"21.5%"`.
pub fn percent(fraction: f64) -> String {
    format!("{:.1}%", fraction * 100.0)
}

/// Size of a difference of fractions in percentage points, unsigned:
/// `-0.015` → `"1.5"`.
pub fn points(fraction: f64) -> String {
    format!("{:.1}", fraction.abs() * 100.0)
}

/// Tenths as a decimal: `512` → `"51.2"`.
pub fn tenths(t: i64) -> String {
    let sign = if t < 0 { "-" } else { "" };
    format!("{sign}{}.{}", t.abs() / 10, t.abs() % 10)
}

/// `1204` → `"1,204"`.
pub fn count(n: u64) -> String {
    let digits = n.to_string();
    let mut out = String::with_capacity(digits.len() + digits.len() / 3);
    for (i, ch) in digits.chars().enumerate() {
        if i > 0 && (digits.len() - i).is_multiple_of(3) {
            out.push(',');
        }
        out.push(ch);
    }
    out
}

/// Dollars, unsigned: `$1.23 billion`, `$456.70 million`, `$12,345`.
/// The unit is chosen after rounding, so 999,999,999 is `$1.00 billion`.
pub fn usd(value: f64) -> String {
    let a = value.abs();
    for (scale, unit) in [(1e12, "trillion"), (1e9, "billion"), (1e6, "million")] {
        let hundredths = (a / scale * 100.0).round();
        if hundredths >= 100.0 {
            return format!("${:.2} {unit}", hundredths / 100.0);
        }
    }
    format!("${}", count(a.round() as u64))
}

/// Whole dollars, unsigned, as contract notices state them: `$7,612,500,000`.
pub fn dollars(value: f64) -> String {
    format!("${}", count(value.abs().round() as u64))
}

/// The unit a company's statement tables are presented in.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Unit {
    /// Millions, one decimal: `11,053.2`.
    Millions,
    /// Whole thousands: `456,700`.
    Thousands,
}

impl Unit {
    /// Millions once quarterly revenue reaches $1 billion.
    pub fn for_revenue(revenue: f64) -> Self {
        if revenue.abs() >= 1e9 {
            Unit::Millions
        } else {
            Unit::Thousands
        }
    }

    /// Dollars per table step.
    pub fn step(self) -> f64 {
        match self {
            Unit::Millions => 1e5,
            Unit::Thousands => 1e3,
        }
    }

    /// The table caption.
    pub fn label(self) -> &'static str {
        match self {
            Unit::Millions => "In millions of U.S. dollars",
            Unit::Thousands => "In thousands of U.S. dollars",
        }
    }

    /// Dollars to whole table steps.
    pub fn steps(self, dollars: f64) -> i64 {
        (dollars / self.step()).round() as i64
    }

    /// Whole table steps as printed; negatives in parentheses.
    pub fn show(self, steps: i64) -> String {
        let a = steps.unsigned_abs();
        let body = match self {
            Unit::Millions => format!("{}.{}", count(a / 10), a % 10),
            Unit::Thousands => count(a),
        };
        if steps < 0 { format!("({body})") } else { body }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn money_and_counts() {
        assert_eq!(usd(1_234_567_890.0), "$1.23 billion");
        assert_eq!(usd(999_999_999.0), "$1.00 billion");
        assert_eq!(usd(456_700_000.0), "$456.70 million");
        assert_eq!(usd(2.5e12), "$2.50 trillion");
        assert_eq!(usd(12_345.4), "$12,345");
        assert_eq!(usd(-3e6), "$3.00 million");
        assert_eq!(dollars(7_612_500_000.4), "$7,612,500,000");
        assert_eq!(count(1_204), "1,204");
        assert_eq!(count(999), "999");
        assert_eq!(count(1_000_000), "1,000,000");
    }

    #[test]
    fn statement_units() {
        let m = Unit::for_revenue(11.05e9);
        assert_eq!(m, Unit::Millions);
        assert_eq!(m.steps(11_053_249_000.0), 110_532);
        assert_eq!(m.show(110_532), "11,053.2");
        assert_eq!(m.show(-12_345), "(1,234.5)");
        assert_eq!(m.show(7), "0.7");
        let k = Unit::for_revenue(456.7e6);
        assert_eq!(k.show(k.steps(456_700_400.0)), "456,700");
        assert_eq!(k.show(-1_234), "(1,234)");
    }

    #[test]
    fn rates_and_changes() {
        assert_eq!(percent(0.215), "21.5%");
        assert_eq!(points(-0.015), "1.5");
        assert_eq!(tenths(512), "51.2");
        assert_eq!(tenths(-7), "-0.7");
        assert_eq!(change(0.042).direction, "up");
        assert_eq!(change(-0.042).percent, "4.2%");
        assert_eq!(change(0.0004).direction, "unchanged");
        assert_eq!(change(-0.0004).percent, "0.0%");
    }

    #[test]
    fn datelines() {
        // 21:00 UTC in December is 4:00 p.m. EST.
        let at = SimTime::from_utc(Date::new(2026, 12, 10).unwrap(), 21, 0);
        let d = dateline(at);
        assert_eq!(d.iso, "2026-12-10T21:00:00Z");
        assert_eq!(d.date, "December 10, 2026");
        assert_eq!(d.time, "21:00 UTC");
        assert_eq!(d.et_time, "4:00 p.m. ET");
        assert_eq!(d.et_short, "Dec. 10, 2026");
        assert_eq!(d.et_weekday, "Thursday");
        assert_eq!(d.path, "2026/12/10");
        // 03:30 UTC is still the previous evening in New York.
        let late = dateline(SimTime::from_utc(Date::new(2026, 12, 11).unwrap(), 3, 30));
        assert_eq!(late.et_date, "December 10, 2026");
        assert_eq!(late.et_time, "10:30 p.m. ET");
        assert_eq!(
            month_year(Date::new(2026, 11, 30).unwrap()),
            "November 2026"
        );
    }
}
