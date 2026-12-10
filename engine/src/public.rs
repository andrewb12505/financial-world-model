//! The observation boundary: everything that may leave the engine while it
//! runs. This is what a person looking at a public exchange could see.
//!
//! # Rules
//!
//! - **Only types implementing [`Publishable`] may be published.** The trait
//!   is sealed: it can be implemented only in this module, so adding a
//!   publishable type is always a visible, reviewable change here.
//! - **Public types are separate structs, not re-exports of internal ones.**
//!   Adding a field to hidden state can never widen what is published.
//!   (Field-less enums such as [`ListingStatus`] are shared: they carry no
//!   hidden data.)
//! - **No internal identifiers.** Companies appear by symbol (or name if
//!   unlisted); publications by their own [`MediaId`]. `corp_id`,
//!   `ticker_id`, `event_id` never cross.
//! - **Disclosure timing.** Every projection takes `as_of` and drops anything
//!   published, filed, awarded or closed after it: at the 15:00 ET decision
//!   pause the 16:00 bar does not exist yet.
//! - **Disclosed, not live, values** for the schema's *Public (Quarterly /
//!   Lagged / Est. / Summary)* fields.
//! - Ingestion on the other side rejects unknown fields
//!   (`deny_unknown_fields`), so the contract is enforced in both directions.

use crate::baseline::BaselineSeries;
use crate::clock::{Date, SimTime};
use crate::corp::{FiscalQuarter, ListingStatus};
use crate::events::MediaChannel;
use crate::ids::{CorpId, MediaId, SectorId, Symbol};
use crate::politics::Party;
use crate::world::World;
use serde::{Deserialize, Serialize};

mod sealed {
    pub trait Sealed {}
}

/// Marker for data cleared to leave the engine. Sealed; see module docs.
pub trait Publishable: Serialize + sealed::Sealed {}

macro_rules! publishable {
    ($($t:ty),* $(,)?) => {
        $(impl sealed::Sealed for $t {} impl Publishable for $t {})*
    };
}

publishable!(
    ExchangeSnapshot,
    PublicQuote,
    PublicBar,
    PublicCompany,
    PublicFiling,
    PublicPolitics,
    PublicGovernment,
    PublicMediaItem,
);
impl<T: Publishable> sealed::Sealed for Vec<T> {}
impl<T: Publishable> Publishable for Vec<T> {}

/// One hourly bar as displayed. Historical baseline volume is provider-
/// adjusted and may be fractional; it is published unaltered, so volume is
/// `f64` (simulated volumes are whole shares).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicBar {
    pub symbol: Symbol,
    pub bar_end: SimTime,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
}

/// A listing's quote board entry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicQuote {
    pub symbol: Symbol,
    pub current_price: f64,
    pub last_close: f64,
    pub last_close_at: SimTime,
    /// Estimated β, as a data vendor would compute it from price history.
    pub market_beta_est: f64,
    pub is_tradable: bool,
    /// Today's bars that have closed by `as_of`.
    pub session_bars: Vec<PublicBar>,
}

/// A company's latest quarterly disclosure.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicFiling {
    pub period: FiscalQuarter,
    pub filed_at: SimTime,
    pub quarterly_revenue: f64,
    pub cash_reserve: f64,
}

/// A company as the exchange lists it.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicCompany {
    /// `None` for an IPO candidate that has no symbol yet.
    pub symbol: Option<Symbol>,
    pub name: String,
    pub sector_id: SectorId,
    pub sector_name: String,
    pub listing_status: ListingStatus,
    /// Last reported market share and when it was reported.
    pub market_share_reported: Option<f64>,
    pub market_share_as_of: Option<SimTime>,
    /// Perceived Party A (−1) … Party B (+1) alignment.
    pub party_alignment_est: f64,
    /// Session date of the next scheduled earnings report.
    pub next_earnings_date: Date,
    pub last_filing: Option<PublicFiling>,
}

/// Electoral information a citizen can see.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicPolitics {
    pub poll_lean_estimate: Option<f64>,
    pub poll_turnout_estimate: Option<f64>,
    pub poll_margin_of_error: Option<f64>,
    pub poll_published_at: Option<SimTime>,
    pub executive_party: Party,
    pub congress_seats_a: u16,
    pub congress_seats_b: u16,
}

/// An enacted per-sector credit or burden.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicSubsidy {
    pub sector_id: SectorId,
    pub sector_name: String,
    pub rate: f64,
}

/// An awarded government contract.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicContract {
    pub awardee_name: String,
    pub awardee_symbol: Option<Symbol>,
    pub sector_id: SectorId,
    pub dollar_value: f64,
    pub duration_days: u32,
    pub awarded_at: SimTime,
}

/// Enacted policy and government operations, as published.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicGovernment {
    pub corp_tax_rate: f64,
    pub sector_subsidies: Vec<PublicSubsidy>,
    /// Summary: staffing shortfall as a fraction of workload.
    pub staffing_deficit: f64,
    pub active_contracts: Vec<PublicContract>,
}

/// A publication as the news feed shows it: no provenance, no labels.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublicMediaItem {
    pub media_id: MediaId,
    pub channel: MediaChannel,
    pub headline: String,
    pub body: String,
    pub published_at: SimTime,
    /// Symbols (or names, if unlisted) of the companies covered.
    pub subjects: Vec<String>,
}

/// Everything the exchange shows at one instant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ExchangeSnapshot {
    pub as_of: SimTime,
    pub quotes: Vec<PublicQuote>,
    pub companies: Vec<PublicCompany>,
    pub politics: PublicPolitics,
    pub government: PublicGovernment,
    pub media: Vec<PublicMediaItem>,
}

/// Build the public snapshot of `world` as of `as_of`.
///
/// Anything stamped after `as_of` (bars, filings, polls, contracts, media,
/// reported shares, closes) is withheld, so e.g. a 15:00 ET snapshot cannot
/// see the 16:00 bar or an article whose reporting lag ends tonight. Live
/// values (current price, enacted policy) are the world's current ones:
/// `as_of` is meant to be the world's present (`state.now`) or a pause
/// within it, not a rewind into history.
pub fn snapshot(world: &World, as_of: SimTime) -> ExchangeSnapshot {
    let state = world.state();
    let sector_name = |id: SectorId| {
        state
            .sectors
            .iter()
            .find(|s| s.sector_id == id)
            .map(|s| s.name.clone())
            .unwrap_or_default()
    };
    let corp_label = |id: CorpId| -> (String, Option<Symbol>) {
        let Some(c) = state.corps.get(id.0 as usize) else {
            return (String::new(), None);
        };
        let symbol = c
            .ticker_id
            .filter(|_| c.listing_status != ListingStatus::Private)
            .and_then(|t| state.market.get(t))
            .map(|t| t.symbol.clone());
        (c.name.clone(), symbol)
    };

    let quotes = state
        .market
        .tickers
        .iter()
        .filter(|t| t.last_close_at <= as_of)
        .map(|t| PublicQuote {
            symbol: t.symbol.clone(),
            current_price: t.current_price,
            last_close: t.last_close,
            last_close_at: t.last_close_at,
            market_beta_est: t.market_beta_published,
            is_tradable: t.is_tradable,
            session_bars: t
                .session_bars
                .iter()
                .filter(|b| b.bar_end <= as_of)
                .map(|b| PublicBar {
                    symbol: t.symbol.clone(),
                    bar_end: b.bar_end,
                    open: b.open,
                    high: b.high,
                    low: b.low,
                    close: b.close,
                    volume: b.volume as f64,
                })
                .collect(),
        })
        .collect();

    let companies = state
        .corps
        .iter()
        .filter(|c| c.listing_status.is_listed_publicly())
        .map(|c| {
            let share = Some(c.market_share_reported).filter(|d| d.as_of <= as_of);
            PublicCompany {
                symbol: corp_label(c.corp_id).1,
                name: c.name.clone(),
                sector_id: c.sector_id,
                sector_name: sector_name(c.sector_id),
                listing_status: c.listing_status,
                market_share_reported: share.map(|d| d.value),
                market_share_as_of: share.map(|d| d.as_of),
                party_alignment_est: c.party_alignment_published,
                next_earnings_date: world.calendar().date_of(c.next_earnings_day),
                last_filing: c
                    .last_filing
                    .as_ref()
                    .filter(|f| f.filed_at <= as_of)
                    .map(|f| PublicFiling {
                        period: f.period,
                        filed_at: f.filed_at,
                        quarterly_revenue: f.quarterly_revenue,
                        cash_reserve: f.cash_reserve,
                    }),
            }
        })
        .collect();

    let poll = state
        .politics
        .latest_poll
        .filter(|p| p.published_at <= as_of);
    let politics = PublicPolitics {
        poll_lean_estimate: poll.map(|p| p.lean_estimate),
        poll_turnout_estimate: poll.map(|p| p.turnout_estimate),
        poll_margin_of_error: poll.map(|p| p.margin_of_error),
        poll_published_at: poll.map(|p| p.published_at),
        executive_party: state.politics.executive_party,
        congress_seats_a: state.politics.congress.party_a,
        congress_seats_b: state.politics.congress.party_b,
    };

    let gov = &state.gov;
    let government = PublicGovernment {
        corp_tax_rate: gov.corp_tax_rate,
        sector_subsidies: gov
            .sector_subsidies
            .iter()
            .map(|(&id, &rate)| PublicSubsidy {
                sector_id: id,
                sector_name: sector_name(id),
                rate,
            })
            .collect(),
        staffing_deficit: gov.staffing_deficit(),
        active_contracts: gov
            .active_contracts
            .iter()
            .filter(|c| c.awarded_at <= as_of)
            .map(|c| {
                let (awardee_name, awardee_symbol) = corp_label(c.corp_id);
                PublicContract {
                    awardee_name,
                    awardee_symbol,
                    sector_id: c.sector_id,
                    dollar_value: c.dollar_value,
                    duration_days: c.duration_days,
                    awarded_at: c.awarded_at,
                }
            })
            .collect(),
    };

    let media = state
        .media
        .iter()
        .filter(|m| m.published_at <= as_of)
        .map(|m| PublicMediaItem {
            media_id: m.media_id,
            channel: m.channel,
            headline: m.headline.clone(),
            body: m.body.clone(),
            published_at: m.published_at,
            subjects: m
                .subjects
                .iter()
                .map(|&c| {
                    let (name, sym) = corp_label(c);
                    sym.map_or(name, |s| s.to_string())
                })
                .collect(),
        })
        .collect();

    ExchangeSnapshot {
        as_of,
        quotes,
        companies,
        politics,
        government,
        media,
    }
}

/// A baseline series' hourly history as displayed, up to `as_of`. Values are
/// the parsed source values, unaltered.
pub fn baseline_history(series: &BaselineSeries, as_of: SimTime) -> Vec<PublicBar> {
    series
        .bars()
        .map(|b| (b.bar_end(), b))
        .take_while(|(end, _)| *end <= as_of)
        .map(|(bar_end, b)| PublicBar {
            symbol: series.symbol().clone(),
            bar_end,
            open: b.open,
            high: b.high,
            low: b.low,
            close: b.close,
            volume: b.volume,
        })
        .collect()
}

/// Serialize a publishable value to JSON: the engine's single outbound
/// encoding. Accepting only [`Publishable`] is what makes it impossible to
/// hand hidden state to the outbound path.
pub fn to_json<T: Publishable>(value: &T) -> Result<String, serde_json::Error> {
    serde_json::to_string(value)
}
