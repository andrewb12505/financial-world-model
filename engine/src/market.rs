//! Schema §2 — Market & Pricing Layer (`TickerState`, `HourlyBar`).
//!
//! Hidden state. The quote-board subset (symbol, prices, bars, tradability)
//! is the one thing the engine publishes as structured data, through
//! [`crate::public::market_snapshot`]; everything else here is internal.
//!
//! | schema field | here | published |
//! |---|---|---|
//! | `ticker_id` | [`TickerState::ticker_id`] | no (internal id) |
//! | `symbol` | [`TickerState::symbol`] | yes |
//! | `last_close / current_price` | split: [`TickerState::last_close`] (official 16:00 ET close) and [`TickerState::current_price`] (latest bar close) | yes |
//! | `open, high, low, close`, `volume` | [`HourlyBar`] | yes, once the bar has closed |
//! | `base_daily_drift`, `base_daily_vol` | calibrated from the baseline | no |
//! | `effective_drift`, `effective_vol` | per-hour, see field docs | no |
//! | `market_beta` | [`TickerState::market_beta`] | no: any β a website shows, the exchange computes from public prices |
//! | `is_tradable` | [`TickerState::is_tradable`] | yes |
//!
//! Added where the schema needed it: `corp_id` (the ticker → corporation
//! link), `base_daily_volume` (liquidity baseline for volume synthesis and
//! slippage), `last_close_at`, calibration provenance, and the market-wide
//! [`IntradayProfile`] that the schema's "intraday weights" and "U-shaped
//! volume curve" refer to.

use crate::baseline::Baseline;
use crate::calibration::CalibrationQuality;
use crate::clock::{SESSION_BAR_END_HOURS, SimTime};
use crate::ids::{CorpId, Symbol, TickerId};
use crate::rng::SimRng;
use rand_distr::{Distribution, StandardNormal};
use serde::{Deserialize, Serialize};

/// Bars per full regular session.
pub const BARS_PER_SESSION: usize = SESSION_BAR_END_HOURS.len();

/// One simulated hourly bar (schema §2). Public once `bar_end` has passed.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct HourlyBar {
    pub ticker_id: TickerId,
    /// Instant the bar closed (10:00–16:00 ET session grid, stored in UTC).
    pub bar_end: SimTime,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    /// Simulated share volume (whole shares).
    pub volume: u64,
}

/// Per-ticker market state (schema §2).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct TickerState {
    /// Dense index into [`MarketState::tickers`]. Internal.
    pub ticker_id: TickerId,
    /// The corporation this listing belongs to. Internal.
    pub corp_id: CorpId,
    /// Exchange symbol. Public.
    pub symbol: Symbol,
    /// Most recent official daily close (16:00 ET). Public.
    pub last_close: f64,
    /// When `last_close` printed. Public.
    pub last_close_at: SimTime,
    /// Close of the most recent hourly bar (equals `last_close` outside the
    /// session). Public.
    pub current_price: f64,
    /// Bars closed so far in the current session; cleared at the next open.
    pub session_bars: Vec<HourlyBar>,
    /// μ_base: winsorized log drift per session, from the baseline. Internal.
    pub base_daily_drift: f64,
    /// σ_base: winsorized log-return volatility per session. Internal.
    pub base_daily_vol: f64,
    /// Average shares traded per session in the calibration window. Internal.
    pub base_daily_volume: f64,
    /// How the base parameters were obtained. Internal.
    pub calibration: CalibrationQuality,
    /// μ_{i,t}: active log drift **per regular-session hour** (one bar),
    /// combining OU-decayed baseline, revenue growth, valuation pull and
    /// shocks. Initialized to `base_daily_drift / 7`. Internal.
    pub effective_drift: f64,
    /// σ_{i,t}: active volatility **per regular-session hour** before the
    /// intraday weight for the slot is applied. Initialized to
    /// `base_daily_vol / √7`. Internal.
    pub effective_vol: f64,
    /// β_i: sensitivity to the market factor. Internal.
    pub market_beta: f64,
    /// `true` for active listings; `false` once halted, delisted or bankrupt.
    /// Public.
    pub is_tradable: bool,
}

/// Market-wide intraday shape, calibrated from the baseline. Indexed by
/// session slot (bar ending 10:00 … 16:00 ET).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct IntradayProfile {
    /// Mean fraction of a session's volume traded in each slot (sums to 1):
    /// the U-shaped volume curve.
    pub volume_weights: [f64; BARS_PER_SESSION],
    /// Relative return variance per slot (mean 1). Multiply an hourly
    /// variance by the slot's weight to get that slot's variance.
    pub variance_weights: [f64; BARS_PER_SESSION],
    /// Ticker-sessions the profile was estimated from (0 for the flat
    /// fallback).
    pub sample_sessions: u64,
}

impl IntradayProfile {
    /// Uniform profile, used when no full sessions are available.
    pub fn flat() -> Self {
        Self {
            volume_weights: [1.0 / BARS_PER_SESSION as f64; BARS_PER_SESSION],
            variance_weights: [1.0; BARS_PER_SESSION],
            sample_sessions: 0,
        }
    }
}

/// All listings. `tickers[i].ticker_id == TickerId(i)`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct MarketState {
    pub tickers: Vec<TickerState>,
    pub intraday: IntradayProfile,
}

impl MarketState {
    pub fn get(&self, id: TickerId) -> Option<&TickerState> {
        self.tickers.get(id.0 as usize)
    }

    /// Look up by symbol (linear; the public layer builds its own index).
    pub fn by_symbol(&self, symbol: &Symbol) -> Option<&TickerState> {
        self.tickers.iter().find(|t| &t.symbol == symbol)
    }
}

/// Log-normal σ of the scaffold volume noise.
pub const SCAFFOLD_VOLUME_SIGMA: f64 = 0.3;

/// **Scaffolding** for one regular-session hour, until real price dynamics
/// exist: every tradable listing gets a bar ending at `bar_end` (session
/// `slot`) that copies the open, high, low and close of its **last baseline
/// row**, so prices stay flat at day 0's last print.
///
/// Volume is not copied (one hour's print repeated all session would look
/// fake). It is a seeded draw: the listing's calibrated daily volume × the
/// slot's U-shaped weight × log-normal noise with mean 1 and σ
/// [`SCAFFOLD_VOLUME_SIGMA`]. `rng` is that session hour's stream: one draw per
/// listing, in `ticker_id` order, made even for a listing that gets no bar,
/// so the draws never shift.
///
/// The first slot clears the previous session's bars. The closing slot
/// (16:00 ET) also prints the official close (`last_close`, `last_close_at`).
/// Listings without a baseline row get no bars.
pub fn scaffold_session_bar(
    market: &mut MarketState,
    baseline: &Baseline,
    bar_end: SimTime,
    slot: usize,
    rng: &mut SimRng,
) {
    let weight = market
        .intraday
        .volume_weights
        .get(slot)
        .copied()
        .unwrap_or(0.0);
    let sigma = SCAFFOLD_VOLUME_SIGMA;
    let closing = slot + 1 == BARS_PER_SESSION;
    for (t, series) in market.tickers.iter_mut().zip(baseline.series()) {
        let z: f64 = StandardNormal.sample(rng);
        if slot == 0 {
            t.session_bars.clear();
        }
        let Some(src) = series.last_bar() else {
            continue;
        };
        if !t.is_tradable {
            continue;
        }
        let mean = t.base_daily_volume * weight;
        let volume = if mean.is_finite() && mean > 0.0 {
            // Saturating float → int cast; mean is finite and positive.
            (mean * (sigma * z - sigma * sigma / 2.0).exp()).round() as u64
        } else {
            0
        };
        t.session_bars.push(HourlyBar {
            ticker_id: t.ticker_id,
            bar_end,
            open: src.open,
            high: src.high,
            low: src.low,
            close: src.close,
            volume,
        });
        t.current_price = src.close;
        if closing {
            t.last_close = src.close;
            t.last_close_at = bar_end;
        }
    }
}
