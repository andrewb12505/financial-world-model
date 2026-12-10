//! Schema §3 — Corporate Lifecycle & Fundamentals (`CorpState`).
//!
//! Hidden state. Fields the schema marks *Public (Quarterly)*, *Public
//! (Lagged)* or *Public (Est.)* are **not** published from their live values:
//! the public sees only the disclosed snapshot ([`Filing`],
//! [`Disclosed`]) or the published estimate, as a real investor would.
//!
//! | schema field | here | visibility |
//! |---|---|---|
//! | `corp_id` | [`CorpState::corp_id`] | internal |
//! | `sector_id` | [`CorpState::sector_id`] | public |
//! | `listing_status` | [`ListingStatus`] | public |
//! | `market_share` | live value internal; [`CorpState::market_share_reported`] | public (lagged) |
//! | `public_sentiment` | [`CorpState::public_sentiment`] | internal |
//! | `party_alignment` | true value internal; [`CorpState::party_alignment_published`] | public (est.) |
//! | `quarterly_revenue` | live value internal; [`Filing`] | public (quarterly) |
//! | `operating_margin` | [`CorpState::operating_margin`] | internal |
//! | `cash_reserve` | live value internal; [`Filing`] | public (quarterly) |
//! | `spin_propensity` | [`CorpState::spin_propensity`] | internal |
//! | `next_earnings_tick` | [`CorpState::next_earnings_day`] | public |
//!
//! Added: `name` (private firms have no symbol, and filings/contracts need a
//! display name), `ticker_id` (the corp → listing link), `last_filing`, and
//! [`SectorState`] (the sector demand that `market_share` is a fraction of).
//! Baseline corporations have no reported name; their name is their symbol.

use crate::clock::{SimTime, TradingDay};
use crate::ids::{CorpId, SectorId, TickerId};
use serde::{Deserialize, Serialize};

/// Listing lifecycle (schema §3).
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum ListingStatus {
    /// Operating, not listed. Not shown on the exchange's listings.
    Private,
    /// Prospectus filed; listing pending.
    IpoPipeline,
    /// Listed and trading.
    Public,
    /// Listed, flagged distressed (going-concern risk).
    Distressed,
    /// Removed from the exchange. The corporation record is retained.
    Delisted,
}

impl ListingStatus {
    /// Whether an exchange would show this company in its listings.
    pub fn is_listed_publicly(self) -> bool {
        !matches!(self, ListingStatus::Private)
    }
}

/// A fiscal quarter label.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub struct FiscalQuarter {
    pub year: i32,
    /// 1–4.
    pub quarter: u8,
}

/// A quarterly disclosure: the values the public sees for the schema's
/// *Public (Quarterly)* fields, frozen as of `filed_at`.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Filing {
    pub period: FiscalQuarter,
    pub filed_at: SimTime,
    pub quarterly_revenue: f64,
    pub cash_reserve: f64,
}

/// A value as last disclosed, with the instant it was disclosed — how the
/// schema's *Public (Lagged)* fields reach the public.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Disclosed<T> {
    pub value: T,
    pub as_of: SimTime,
}

/// Per-corporation state (schema §3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CorpState {
    /// Stable id across the whole lifecycle. Internal.
    pub corp_id: CorpId,
    /// Display name. Public.
    pub name: String,
    /// The corporation's listing, if it has one (`None` while private).
    pub ticker_id: Option<TickerId>,
    /// Sector classification. Public.
    pub sector_id: SectorId,
    pub listing_status: ListingStatus,
    /// m_{i,t}: live fraction of sector demand captured, `[0, 1]`, shared
    /// across public and private rivals. Internal.
    pub market_share: f64,
    /// `market_share` as last reported. Public (lagged).
    pub market_share_reported: Disclosed<f64>,
    /// S_{i,t}: latent public favorability, `[-1, 1]`. Internal.
    pub public_sentiment: f64,
    /// A_i: true alignment, Party A (−1) … Party B (+1). Internal.
    pub party_alignment: f64,
    /// Perceived alignment as the public estimates it. Public (est.).
    pub party_alignment_published: f64,
    /// R_{i,t}: live quarterly revenue run-rate = sector demand × share.
    /// Internal (disclosed via [`Filing`]).
    pub quarterly_revenue: f64,
    /// γ_i: unit profitability before fixed overhead and fines. Internal.
    pub operating_margin: f64,
    /// B_{i,t}: live solvency buffer. Internal (disclosed via [`Filing`]).
    pub cash_reserve: f64,
    /// Tendency to emit overly optimistic PR; raises future scandal odds.
    /// Internal.
    pub spin_propensity: f64,
    /// Scheduled session of the next quarterly report. Public.
    pub next_earnings_day: TradingDay,
    /// Most recent quarterly filing, if any. Public.
    pub last_filing: Option<Filing>,
}

/// A sector: the demand pool its corporations compete for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SectorState {
    /// Public.
    pub sector_id: SectorId,
    /// Display name. Public.
    pub name: String,
    /// Total quarterly demand (USD) shared by the sector's corporations.
    /// Internal.
    pub quarterly_demand: f64,
}

/// The sector every baseline corporation starts in: the baseline carries no
/// industry classification, and inventing one per real ticker would be
/// fiction presented as data. Sector groupings (e.g. return-correlation
/// clustering) are a follow-up calibration.
pub const UNCLASSIFIED_SECTOR: SectorId = SectorId(0);
