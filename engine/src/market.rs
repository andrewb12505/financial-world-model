//! Schema §2 — Market & Pricing Layer (`TickerState`, `HourlyBar`).
//!
//! Hidden state. What the public may see of it is defined in
//! [`crate::public`]; nothing here is published directly.
//!
//! | schema field | here | visibility |
//! |---|---|---|
//! | `ticker_id` | [`TickerState::ticker_id`] | internal |
//! | `symbol` | [`TickerState::symbol`] | public |
//! | `last_close / current_price` | split: [`TickerState::last_close`] (official 16:00 ET close) and [`TickerState::current_price`] (latest bar close) | public |
//! | `open, high, low, close`, `volume` | [`HourlyBar`] | public once the bar has closed |
//! | `base_daily_drift`, `base_daily_vol` | calibrated from the baseline | internal |
//! | `effective_drift`, `effective_vol` | per-hour, see field docs | internal |
//! | `market_beta` | true value internal; [`TickerState::market_beta_published`] is the public estimate | public (est.) |
//! | `is_tradable` | [`TickerState::is_tradable`] | public |
//!
//! Added where the schema needed it: `corp_id` (the ticker → corporation
//! link), `base_daily_volume` (liquidity baseline for volume synthesis and
//! slippage), `last_close_at`, calibration provenance, and the market-wide
//! [`IntradayProfile`] that the schema's "intraday weights" and "U-shaped
//! volume curve" refer to.

use crate::calibration::CalibrationQuality;
use crate::clock::{SESSION_BAR_END_HOURS, SimTime};
use crate::ids::{CorpId, Symbol, TickerId};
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
    /// β_i: true sensitivity to the market factor. Internal.
    pub market_beta: f64,
    /// The β estimate the exchange displays (computed from public price
    /// history). Public (est.).
    pub market_beta_published: f64,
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
