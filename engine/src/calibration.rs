//! Calibration: derive the market layer's baseline parameters from the
//! [`Baseline`] history (schema §2: `base_daily_drift`, `base_daily_vol`,
//! `market_beta`, intraday weights).
//!
//! Read-only over the baseline: every output is a new value; nothing is
//! winsorized or filtered in place.
//!
//! # Method
//!
//! 1. **Daily closes.** A session's official close is the close of its last
//!    *regular-session* bar (ending 10:00–16:00 ET). After-hours prints stay in
//!    the baseline but do not set the close.
//! 2. **Returns over gaps.** Illiquid tickers skip sessions. Each pair of
//!    consecutive observed closes gives a log return `r` spanning `k ≥ 1`
//!    sessions of the window's global session list.
//! 3. **Winsorization.** Per ticker, the per-session-scaled returns `r/√k` are
//!    clamped to their `[winsor_lower, winsor_upper]` quantiles (nearest-rank),
//!    which removes isolated event spikes without discarding observations.
//! 4. **Drift and volatility.** `μ = Σr'/Σk` (log drift per session);
//!    `σ² = Σ((r' − μk)² / k) / (n − 1)` (per-session variance).
//! 5. **Beta.** The market factor is the equal-weighted mean of winsorized
//!    one-session returns on each date; `β = cov(r, m) / var(m)` over the
//!    ticker's one-session returns.
//! 6. **Fallbacks.** A ticker with fewer than `min_returns` returns gets the
//!    cross-sectional median drift/vol and β = 1, flagged
//!    [`CalibrationQuality::Fallback`].
//!
//! Summation order is fixed (symbol order, then date order), so results are
//! bit-identical run to run.

use crate::baseline::{Baseline, BaselineSeries};
use crate::clock::{Date, SESSION_BAR_END_HOURS, SimTime, session_slot};
use crate::market::IntradayProfile;
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// Calibration settings. Defaults follow the schema text ("calibrated from
/// 2026 history").
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CalibrationParams {
    /// First ET session date included.
    pub window_start: Date,
    /// Last ET session date included.
    pub window_end: Date,
    /// Lower winsorization quantile, in `[0, 0.5)`.
    pub winsor_lower: f64,
    /// Upper winsorization quantile, in `(0.5, 1]`.
    pub winsor_upper: f64,
    /// Minimum close-to-close returns for a ticker's own estimate.
    pub min_returns: u32,
}

const WINDOW_START: Date = Date::ymd(2026, 1, 1);
const WINDOW_END: Date = Date::ymd(2026, 12, 31);

impl Default for CalibrationParams {
    fn default() -> Self {
        Self {
            window_start: WINDOW_START,
            window_end: WINDOW_END,
            winsor_lower: 0.01,
            winsor_upper: 0.99,
            min_returns: 20,
        }
    }
}

impl CalibrationParams {
    pub fn validate(&self) -> Result<(), String> {
        if self.window_start > self.window_end {
            return Err("calibration window_start is after window_end".into());
        }
        if !(0.0..0.5).contains(&self.winsor_lower) || !(0.5..=1.0).contains(&self.winsor_upper) {
            return Err("winsor quantiles must satisfy 0 <= lower < 0.5 < upper <= 1".into());
        }
        if self.min_returns < 2 {
            return Err("min_returns must be at least 2".into());
        }
        Ok(())
    }
}

/// How a ticker's parameters were obtained.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum CalibrationQuality {
    /// Estimated from the ticker's own returns (`returns` observations).
    Calibrated { returns: u32 },
    /// Too little history in the window; cross-sectional medians used.
    Fallback { returns: u32 },
}

/// Calibrated parameters for one baseline series (same index as
/// [`Baseline::series`]).
#[derive(Clone, Debug, PartialEq)]
pub struct TickerCalibration {
    pub base_daily_drift: f64,
    pub base_daily_vol: f64,
    /// Average shares per session across the window (sessions with no
    /// trading count as zero).
    pub base_daily_volume: f64,
    pub market_beta: f64,
    pub quality: CalibrationQuality,
    /// The ticker's final official close over its whole history: the day-0
    /// price the simulation starts from.
    pub day0_close: f64,
    /// When that close printed.
    pub day0_close_at: SimTime,
}

/// Calibration output for the whole baseline.
#[derive(Clone, Debug, PartialEq)]
pub struct MarketCalibration {
    pub tickers: Vec<TickerCalibration>,
    pub intraday: IntradayProfile,
    /// Sessions in the calibration window.
    pub window_sessions: u32,
    /// Per series (same index as [`Baseline::series`]): winsorized
    /// one-session log returns as `(session index, return)`, ascending.
    /// Input to sector clustering.
    pub daily_returns: Vec<Vec<(u32, f64)>>,
    /// Equal-weighted market factor per window session (`None` if no
    /// calibrated ticker returned on that session).
    pub market_factor: Vec<Option<f64>>,
}

/// A series' regular-session daily closes (ET date, close, bar end) and
/// per-date total volume.
struct Daily {
    closes: Vec<(Date, f64, SimTime)>,
    volume: BTreeMap<Date, f64>,
}

fn daily(series: &BaselineSeries) -> Daily {
    let mut closes: Vec<(Date, f64, SimTime)> = vec![];
    let mut volume: BTreeMap<Date, f64> = BTreeMap::new();
    for bar in series.bars() {
        let end = bar.bar_end();
        let date = end.et_date();
        *volume.entry(date).or_insert(0.0) += bar.volume;
        let (h, m) = end.et_hm();
        if session_slot(h, m).is_none() {
            continue;
        }
        match closes.last_mut() {
            Some(last) if last.0 == date => *last = (date, bar.close, end),
            _ => closes.push((date, bar.close, end)),
        }
    }
    Daily { closes, volume }
}

/// Nearest-rank quantile of an ascending slice.
fn quantile(sorted: &[f64], q: f64) -> f64 {
    if sorted.is_empty() {
        return 0.0;
    }
    let rank = (q * (sorted.len() - 1) as f64).round() as usize;
    sorted[rank.min(sorted.len() - 1)]
}

fn median(mut v: Vec<f64>) -> Option<f64> {
    if v.is_empty() {
        return None;
    }
    v.sort_by(f64::total_cmp);
    let n = v.len();
    Some(if n % 2 == 1 {
        v[n / 2]
    } else {
        (v[n / 2 - 1] + v[n / 2]) / 2.0
    })
}

/// One close-to-close observation: session index it ends on, span in
/// sessions, winsorized log return.
struct Ret {
    end: usize,
    k: u32,
    r: f64,
}

/// Run the calibration.
pub fn calibrate(baseline: &Baseline, params: &CalibrationParams) -> MarketCalibration {
    let in_window = |d: Date| d >= params.window_start && d <= params.window_end;
    let dailies: Vec<Daily> = baseline.series().iter().map(daily).collect();

    // Global session list for the window: every ET date any ticker closed on.
    let mut sessions: Vec<Date> = dailies
        .iter()
        .flat_map(|d| d.closes.iter().map(|c| c.0))
        .filter(|&d| in_window(d))
        .collect();
    sessions.sort();
    sessions.dedup();
    let index: BTreeMap<Date, usize> = sessions.iter().enumerate().map(|(i, &d)| (d, i)).collect();

    // Per-ticker winsorized returns.
    let returns: Vec<Vec<Ret>> = dailies
        .iter()
        .map(|d| {
            let pts: Vec<(usize, f64)> = d
                .closes
                .iter()
                .filter_map(|&(date, c, _)| index.get(&date).map(|&i| (i, c)))
                .collect();
            let mut raw: Vec<Ret> = pts
                .windows(2)
                .filter(|w| w[0].1 > 0.0 && w[1].1 > 0.0)
                .map(|w| Ret {
                    end: w[1].0,
                    k: (w[1].0 - w[0].0) as u32,
                    r: (w[1].1 / w[0].1).ln(),
                })
                .collect();
            let mut z: Vec<f64> = raw.iter().map(|x| x.r / f64::from(x.k).sqrt()).collect();
            z.sort_by(f64::total_cmp);
            let (lo, hi) = (
                quantile(&z, params.winsor_lower),
                quantile(&z, params.winsor_upper),
            );
            for x in &mut raw {
                let s = f64::from(x.k).sqrt();
                x.r = (x.r / s).clamp(lo, hi) * s;
            }
            raw
        })
        .collect();

    // Market factor: equal-weighted mean of one-session returns per date.
    let mut m_sum = vec![0.0f64; sessions.len()];
    let mut m_n = vec![0u32; sessions.len()];
    for rets in returns
        .iter()
        .filter(|r| r.len() >= params.min_returns as usize)
    {
        for x in rets.iter().filter(|x| x.k == 1) {
            m_sum[x.end] += x.r;
            m_n[x.end] += 1;
        }
    }
    let market: Vec<Option<f64>> = m_sum
        .iter()
        .zip(&m_n)
        .map(|(&s, &n)| (n > 0).then(|| s / f64::from(n)))
        .collect();

    let window_sessions = sessions.len() as u32;
    let mut out: Vec<TickerCalibration> = dailies
        .iter()
        .zip(&returns)
        .map(|(d, rets)| {
            let n = rets.len() as u32;
            let (day0_close, day0_close_at) = d
                .closes
                .last()
                .map(|&(_, c, t)| (c, t))
                .unwrap_or((f64::NAN, SimTime::from_utc_minutes(0)));
            let window_volume: f64 = d
                .volume
                .iter()
                .filter(|(date, _)| in_window(**date))
                .map(|(_, v)| v)
                .sum();
            let base_daily_volume = if window_sessions > 0 {
                window_volume / f64::from(window_sessions)
            } else {
                0.0
            };
            if n < params.min_returns {
                return TickerCalibration {
                    base_daily_drift: f64::NAN,
                    base_daily_vol: f64::NAN,
                    base_daily_volume,
                    market_beta: 1.0,
                    quality: CalibrationQuality::Fallback { returns: n },
                    day0_close,
                    day0_close_at,
                };
            }
            let sum_k: f64 = rets.iter().map(|x| f64::from(x.k)).sum();
            let mu = rets.iter().map(|x| x.r).sum::<f64>() / sum_k;
            let var = rets
                .iter()
                .map(|x| (x.r - mu * f64::from(x.k)).powi(2) / f64::from(x.k))
                .sum::<f64>()
                / f64::from(n - 1);
            TickerCalibration {
                base_daily_drift: mu,
                base_daily_vol: var.sqrt(),
                base_daily_volume,
                market_beta: beta(rets, &market, params.min_returns).unwrap_or(1.0),
                quality: CalibrationQuality::Calibrated { returns: n },
                day0_close,
                day0_close_at,
            }
        })
        .collect();

    // Fallbacks take the cross-sectional medians of calibrated tickers.
    let calibrated = |f: fn(&TickerCalibration) -> f64| {
        median(
            out.iter()
                .filter(|t| matches!(t.quality, CalibrationQuality::Calibrated { .. }))
                .map(f)
                .collect(),
        )
    };
    let med_drift = calibrated(|t| t.base_daily_drift).unwrap_or(0.0);
    let med_vol = calibrated(|t| t.base_daily_vol).unwrap_or(0.02);
    for t in out
        .iter_mut()
        .filter(|t| matches!(t.quality, CalibrationQuality::Fallback { .. }))
    {
        t.base_daily_drift = med_drift;
        t.base_daily_vol = med_vol;
    }

    let daily_returns = returns
        .iter()
        .map(|rets| {
            rets.iter()
                .filter(|x| x.k == 1)
                .map(|x| (x.end as u32, x.r))
                .collect()
        })
        .collect();
    MarketCalibration {
        tickers: out,
        intraday: intraday_profile(baseline, params),
        window_sessions,
        daily_returns,
        market_factor: market,
    }
}

fn beta(rets: &[Ret], market: &[Option<f64>], min: u32) -> Option<f64> {
    let pairs: Vec<(f64, f64)> = rets
        .iter()
        .filter(|x| x.k == 1)
        .filter_map(|x| market[x.end].map(|m| (x.r, m)))
        .collect();
    if pairs.len() < min as usize {
        return None;
    }
    let n = pairs.len() as f64;
    let (mr, mm) = pairs
        .iter()
        .fold((0.0, 0.0), |(a, b), &(r, m)| (a + r, b + m));
    let (mr, mm) = (mr / n, mm / n);
    let (cov, var) = pairs.iter().fold((0.0, 0.0), |(c, v), &(r, m)| {
        (c + (r - mr) * (m - mm), v + (m - mm).powi(2))
    });
    (var > 0.0).then(|| cov / var)
}

/// Intraday shape over full seven-bar sessions in the window: each slot's
/// mean share of the session's volume, and each slot's relative variance
/// from the Parkinson range estimator `ln(high/low)²`, normalized to mean 1.
fn intraday_profile(baseline: &Baseline, params: &CalibrationParams) -> IntradayProfile {
    const SLOTS: usize = SESSION_BAR_END_HOURS.len();
    let mut vol_share = [0.0f64; SLOTS];
    let mut range_sq = [0.0f64; SLOTS];
    let mut days = 0u64;
    for series in baseline.series() {
        let mut cur: Option<Date> = None;
        let mut slots: [Option<(f64, f64)>; SLOTS] = [None; SLOTS];
        let mut flush = |slots: &[Option<(f64, f64)>; SLOTS]| {
            if slots.iter().all(Option::is_some) {
                let total: f64 = slots.iter().flatten().map(|s| s.0).sum();
                if total > 0.0 {
                    for (i, s) in slots.iter().flatten().enumerate() {
                        vol_share[i] += s.0 / total;
                        range_sq[i] += s.1;
                    }
                    days += 1;
                }
            }
        };
        for bar in series.bars() {
            let end = bar.bar_end();
            let date = end.et_date();
            if date < params.window_start || date > params.window_end {
                continue;
            }
            let (h, m) = end.et_hm();
            let Some(slot) = session_slot(h, m) else {
                continue;
            };
            if cur != Some(date) {
                flush(&slots);
                slots = [None; SLOTS];
                cur = Some(date);
            }
            let range = if bar.low > 0.0 {
                (bar.high / bar.low).ln().powi(2)
            } else {
                0.0
            };
            slots[slot] = Some((bar.volume, range));
        }
        flush(&slots);
    }
    if days == 0 {
        return IntradayProfile::flat();
    }
    let volume_weights = vol_share.map(|v| v / days as f64);
    let mean_range = range_sq.iter().sum::<f64>() / SLOTS as f64;
    let variance_weights = if mean_range > 0.0 {
        range_sq.map(|r| r / mean_range)
    } else {
        [1.0; SLOTS]
    };
    IntradayProfile {
        volume_weights,
        variance_weights,
        sample_sessions: days,
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn quantile_and_median() {
        let v = [1.0, 2.0, 3.0, 4.0, 5.0];
        assert_eq!(quantile(&v, 0.0), 1.0);
        assert_eq!(quantile(&v, 1.0), 5.0);
        assert_eq!(quantile(&v, 0.5), 3.0);
        assert_eq!(median(vec![3.0, 1.0, 2.0, 4.0]), Some(2.5));
        assert_eq!(median(vec![]), None);
    }

    #[test]
    fn params_validation() {
        assert!(CalibrationParams::default().validate().is_ok());
        let bad = CalibrationParams {
            winsor_lower: 0.6,
            ..Default::default()
        };
        assert!(bad.validate().is_err());
    }
}
