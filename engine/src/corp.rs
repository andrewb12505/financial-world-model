//! Schema §3 — Corporate Lifecycle & Fundamentals (`CorpState`).
//!
//! **All of this is hidden state.** No corporate field is published as a
//! structured value. What the public learns, it learns by reading documents
//! the engine renders from templates (earnings reports, IPO prospectuses,
//! news), see [`crate::render`] and [`crate::public`]. The only exception is
//! a listing's market data (price, bars, tradability), which is in
//! [`crate::market`].
//!
//! | schema field | here | how the public learns of it |
//! |---|---|---|
//! | `corp_id` | [`CorpState::corp_id`] | never (internal id) |
//! | `sector_id` | [`CorpState::sector_id`] | company profile and news pages |
//! | `listing_status` | [`ListingStatus`] | tradability on the quote board; filings and news |
//! | `market_share` | [`CorpState::market_share`] | only as written about in documents |
//! | *(added)* `net_worth` | [`CorpState::net_worth`] | never; drives market share |
//! | `public_sentiment` | [`CorpState::public_sentiment`] | never; inferred from coverage |
//! | `party_alignment` | [`CorpState::party_alignment`] | never; companies don't announce it |
//! | `quarterly_revenue` | [`CorpState::quarterly_revenue`] | earnings report documents ([`Filing`]) |
//! | `operating_margin` | [`CorpState::operating_margin`] | derivable from a filing's operating income ÷ revenue |
//! | `cash_reserve` | [`CorpState::cash_reserve`] | earnings report documents ([`Filing`]) |
//! | *(added)* net income | [`Filing::net_income`] | earnings report documents |
//! | *(added)* operating income, income tax, period end | [`Filing`] | Form 10-Q and press release |
//! | `spin_propensity` | [`CorpState::spin_propensity`] | never; inferred from track record |
//! | `next_earnings_tick` | [`CorpState::next_earnings_day`] | scheduling announcements |
//!
//! Private corporations ([`crate::private`]) live in the same table with
//! `listing_status: Private`, no ticker, no filings and no earnings date.
//! Their share of sector demand is demand no public number accounts for.
//!
//! Added: `net_worth` (the common size measure that sets market share for
//! public and private firms alike), `name` (private firms have no symbol;
//! documents need a name),
//! `ticker_id` (corp → listing link), `last_filing`, and [`SectorState`]
//! (the demand pool `market_share` is a fraction of). Baseline corporations
//! have no reported name; their name is their symbol.

use crate::clock::{Date, SimTime, TradingDay};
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

impl FiscalQuarter {
    /// The quarter after this one.
    pub fn next(self) -> Self {
        if self.quarter >= 4 {
            Self {
                year: self.year + 1,
                quarter: 1,
            }
        } else {
            Self {
                year: self.year,
                quarter: self.quarter + 1,
            }
        }
    }
}

/// A quarterly disclosure: the figures as stated in the corporation's
/// latest earnings report, frozen at `filed_at`. Internal record; it feeds
/// the report's template and lets the evaluator know exactly what was
/// disclosed. It is never published as data.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Filing {
    /// Fiscal label. Fiscal years need not match calendar years: the
    /// period's actual last day is [`Filing::period_end`].
    pub period: FiscalQuarter,
    /// Last day of the fiscal quarter reported; always before `filed_at`.
    pub period_end: Date,
    pub filed_at: SimTime,
    pub quarterly_revenue: f64,
    /// `revenue × operating margin`.
    pub operating_income: f64,
    /// Corporate tax on positive operating income; zero on a loss.
    pub income_tax: f64,
    /// `operating_income − income_tax`; the quarter's change in cash.
    pub net_income: f64,
    pub cash_reserve: f64,
}

/// A quarter's income statement, as reported.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Income {
    pub operating_income: f64,
    pub income_tax: f64,
    pub net_income: f64,
}

/// A quarter's income: `revenue × margin`, taxed at `tax_rate` when
/// positive (losses are untaxed).
pub fn income(revenue: f64, operating_margin: f64, tax_rate: f64) -> Income {
    let operating_income = revenue * operating_margin;
    let income_tax = if operating_income > 0.0 {
        operating_income * tax_rate
    } else {
        0.0
    };
    Income {
        operating_income,
        income_tax,
        net_income: operating_income - income_tax,
    }
}

/// Minimum days between a quarter's end and its report: closing the books
/// takes a few weeks.
pub const REPORTING_LAG_DAYS: i64 = 20;

/// The last fiscal quarter-end a report filed on `report` can cover: the
/// end of the month before `report − REPORTING_LAG_DAYS`. Reports therefore
/// come 20–51 days after the quarter closes.
pub fn period_end_before(report: Date) -> Date {
    report
        .add_days(-REPORTING_LAG_DAYS)
        .add_months(-1)
        .end_of_month()
}

/// The quarter-end three months after `period_end`.
pub fn next_period_end(period_end: Date) -> Date {
    period_end.add_months(3).end_of_month()
}

/// Per-corporation state (schema §3).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct CorpState {
    /// Stable id across the whole lifecycle. Internal.
    pub corp_id: CorpId,
    /// Display name (used in documents).
    pub name: String,
    /// The corporation's listing, if it has one (`None` while private).
    pub ticker_id: Option<TickerId>,
    /// Sector classification (see [`crate::sectors`]).
    pub sector_id: SectorId,
    pub listing_status: ListingStatus,
    /// Firm value (USD). Public firms: implied from traded dollar volume.
    /// Private firms: drawn within their sector's public range. Market share
    /// is proportional to it within the sector.
    pub net_worth: f64,
    /// m_{i,t}: fraction of sector demand captured, `[0, 1]`, shared across
    /// public and private rivals.
    pub market_share: f64,
    /// S_{i,t}: latent public favorability, `[-1, 1]`. Internal.
    pub public_sentiment: f64,
    /// A_i: alignment, Party A (−1) … Party B (+1). Drives boycotts and
    /// contract odds; never disclosed.
    pub party_alignment: f64,
    /// R_{i,t}: quarterly revenue run-rate = sector demand × share
    /// (disclosed in earnings reports).
    pub quarterly_revenue: f64,
    /// γ_i: unit profitability before fixed overhead and fines. Internal.
    pub operating_margin: f64,
    /// B_{i,t}: solvency buffer (disclosed in earnings reports).
    pub cash_reserve: f64,
    /// Tendency to emit overly optimistic PR; raises future scandal odds.
    /// Internal.
    pub spin_propensity: f64,
    /// Scheduled session of the next quarterly report (`None` for private
    /// firms, which never report).
    pub next_earnings_day: Option<TradingDay>,
    /// Whether the date of the next report has been announced (an
    /// [`crate::events::EventKind::EarningsNotice`]). Reset by each report.
    pub earnings_announced: bool,
    /// Most recent quarterly filing, if any (always `None` for private
    /// firms).
    pub last_filing: Option<Filing>,
}

/// A sector: the demand pool its corporations compete for.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct SectorState {
    pub sector_id: SectorId,
    /// Display name (a seeded draw; see [`crate::sectors`]).
    pub name: String,
    /// Total quarterly demand (USD) shared by the sector's corporations.
    pub quarterly_demand: f64,
}
