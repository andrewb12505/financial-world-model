//! Journalistic formatting: how coverage generalizes the figures a source
//! document states exactly.
//!
//! A reporter writes "about $11 billion" or "rose about 5%", not
//! "$11.05 billion, up 5.1%". These helpers do the same, and every
//! generalization stays honest:
//!
//! - Amounts keep two significant figures, so the stated figure is within
//!   5% of the truth. The hedge word is chosen by where the truth lies:
//!   "more than" only when the truth exceeds the figure by over 1%,
//!   "nearly" only when it falls short by over 1%, otherwise "about".
//! - Changes are stated to the nearest whole percent, with a verb set by a
//!   fixed size band (see [`change`]), so the same move always reads the
//!   same way: the wording carries magnitude, never judgement.

use super::format;
use serde::Serialize;

/// Relative gap beyond which a hedge leans ("more than" / "nearly").
const LEAN: f64 = 0.01;

/// Round `x` (> 0) to two significant figures.
fn two_sig(x: f64) -> f64 {
    if x <= 0.0 {
        return 0.0;
    }
    let mag = 10f64.powi(x.log10().floor() as i32 - 1);
    (x / mag).round() * mag
}

fn hedge(truth: f64, shown: f64) -> &'static str {
    if shown <= 0.0 {
        return "about";
    }
    let rel = (truth - shown) / shown;
    if rel > LEAN {
        "more than"
    } else if rel < -LEAN {
        "nearly"
    } else {
        "about"
    }
}

/// `x` (already two significant figures) without trailing `.0`.
fn trim(x: f64) -> String {
    let s = format!("{x:.1}");
    s.strip_suffix(".0").map(str::to_owned).unwrap_or(s)
}

/// A generalized dollar amount, unsigned: `about $11 billion`,
/// `nearly $1.1 billion`, `more than $450 million`, `about $380,000`.
pub fn usd(value: f64) -> String {
    let a = value.abs();
    let shown = two_sig(a);
    let text = [(1e12, "trillion"), (1e9, "billion"), (1e6, "million")]
        .iter()
        .find(|(scale, _)| shown >= *scale)
        .map(|(scale, unit)| format!("${} {unit}", trim(shown / scale)))
        .unwrap_or_else(|| format!("${}", format::count(shown.round() as u64)));
    format!("{} {text}", hedge(a, shown))
}

/// A generalized count: `roughly 17,000`; exact below 100.
pub fn count(n: u64) -> String {
    if n < 100 {
        return format::count(n);
    }
    let shown = two_sig(n as f64);
    let h = match hedge(n as f64, shown) {
        "about" => "roughly",
        other => other,
    };
    format!("{h} {}", format::count(shown.round() as u64))
}

/// A whole-number percentage: `0.512` → `"51%"`.
pub fn whole_percent(fraction: f64) -> String {
    format!("{}%", (fraction * 100.0).round() as i64)
}

/// A move, described the way a reporter would.
#[derive(Clone, Debug, PartialEq, Eq, Serialize)]
pub struct Move {
    /// `"up"`, `"down"` or `"flat"`.
    pub direction: &'static str,
    /// Past-tense verb: `"rose"`, `"edged down"`, `"was little changed"`.
    pub verb: &'static str,
    /// `"about 5%"`, `"less than 1%"`; empty when flat.
    pub amount: String,
    /// `"rose about 5%"`, or `"was little changed"`.
    pub phrase: String,
    /// Headline verb, present tense: `"rises"`, `"edges down"`, `"holds steady"`.
    pub headline_verb: &'static str,
    /// Headline amount without its hedge: `"5%"`; empty when flat.
    pub pct: String,
}

/// Describe a relative change (`fraction` = new / old − 1).
///
/// | size | up | down |
/// |---|---|---|
/// | under 0.5% | was little changed | was little changed |
/// | 0.5% – 3% | edged up | edged down |
/// | 3% – 10% | rose | fell |
/// | 10% and over | jumped | slid |
pub fn change(fraction: f64) -> Move {
    let a = fraction.abs();
    if a < 0.005 {
        return Move {
            direction: "flat",
            verb: "was little changed",
            amount: String::new(),
            phrase: "was little changed".into(),
            headline_verb: "holds steady",
            pct: String::new(),
        };
    }
    let up = fraction > 0.0;
    let (verb, headline_verb) = match (a, up) {
        (a, true) if a < 0.03 => ("edged up", "edges up"),
        (a, false) if a < 0.03 => ("edged down", "edges down"),
        (a, true) if a < 0.10 => ("rose", "rises"),
        (a, false) if a < 0.10 => ("fell", "falls"),
        (_, true) => ("jumped", "jumps"),
        (_, false) => ("slid", "slides"),
    };
    let pct = (a * 100.0).round() as i64;
    let amount = if pct == 0 {
        "less than 1%".to_owned()
    } else {
        format!("about {pct}%")
    };
    Move {
        direction: if up { "up" } else { "down" },
        verb,
        phrase: format!("{verb} {amount}"),
        amount,
        headline_verb,
        pct: format!("{}%", pct.max(1)),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn amounts_keep_two_figures_and_hedge_honestly() {
        assert_eq!(usd(11.05e9), "about $11 billion");
        assert_eq!(usd(10.6e9), "nearly $11 billion");
        assert_eq!(usd(1.13e9), "more than $1.1 billion");
        assert_eq!(usd(456.7e6), "about $460 million");
        assert_eq!(usd(999.7e6), "about $1 billion");
        assert_eq!(usd(-3.004e6), "about $3 million");
        assert_eq!(usd(3.04e6), "more than $3 million");
        assert_eq!(usd(381_200.0), "about $380,000");
        assert_eq!(count(16_913), "roughly 17,000");
        assert_eq!(count(1_230), "more than 1,200");
        assert_eq!(count(42), "42");
    }

    #[test]
    fn changes_use_fixed_bands() {
        assert_eq!(change(0.051).phrase, "rose about 5%");
        assert_eq!(change(-0.004).phrase, "was little changed");
        assert_eq!(change(-0.006).phrase, "edged down about 1%");
        assert_eq!(change(0.012).headline_verb, "edges up");
        assert_eq!(change(-0.15).phrase, "slid about 15%");
        assert_eq!(change(0.10).verb, "jumped");
        assert_eq!(change(0.051).pct, "5%");
        assert_eq!(change(0.001).pct, "");
        assert_eq!(whole_percent(0.512), "51%");
    }
}
