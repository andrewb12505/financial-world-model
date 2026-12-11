//! The observation boundary: everything that may leave the engine while it
//! runs.
//!
//! There are exactly **two outbound channels**, mirroring what a person can
//! see on the public internet:
//!
//! 1. **Market data** ([`MarketSnapshot`], [`PublicBar`]): what an exchange
//!    quote board shows: symbol, the listing's sector, prices, hourly OHLCV
//!    bars, whether the listing trades. This is the only structured data the
//!    engine sends the exchange. Private corporations have no listing and
//!    never appear here.
//! 2. **Documents** ([`PublishedDocument`]): Tera-rendered HTML pages
//!    (earnings reports, filings, news, social posts, government notices; see
//!    [`crate::render`]). Fundamentals, politics, sectors and events reach the
//!    agent **only** as text inside these pages, which the harness parses and
//!    the agent must interpret.
//!
//! Nothing derived is published: no estimates, scores, sentiment, alignment,
//! betas or market shares. Where a real website shows an analytic (a β, a
//! moving average), the exchange computes it from the public price data
//! itself; the engine never "implants" it.
//!
//! # Enforcement
//!
//! - Only types implementing the sealed [`Publishable`] trait can be
//!   serialized for output ([`to_json`]); adding one is a reviewable change
//!   to this module.
//! - Public types are separate structs, never re-exports of hidden state,
//!   and carry no internal ids (`corp_id`, `ticker_id`, `event_id`).
//! - Every projection takes `as_of` and withholds anything stamped later.
//! - The receiving side rejects unknown fields (`deny_unknown_fields`).
//! - Documents leave in signed [`DocumentBatch`]es pushed by
//!   [`crate::publish`]; the engine opens no inbound port.

use crate::baseline::BaselineSeries;
use crate::clock::SimTime;
use crate::events::MediaChannel;
use crate::ids::{MediaId, Symbol};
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
    MarketSnapshot,
    Quote,
    PublicBar,
    PublishedDocument,
    DocumentBatch
);
impl<T: Publishable> sealed::Sealed for Vec<T> {}
impl<T: Publishable> Publishable for Vec<T> {}

/// One hourly bar. Baseline volume is provider-adjusted and may be
/// fractional; it is published unaltered, so volume is `f64` (simulated
/// volumes are whole shares).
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

/// A listing's quote-board entry.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Quote {
    pub symbol: Symbol,
    /// The listed company's sector, as finance sites show it next to the
    /// ticker.
    pub sector: String,
    pub current_price: f64,
    pub last_close: f64,
    pub last_close_at: SimTime,
    /// `false` once trading is halted or the listing is removed.
    pub is_tradable: bool,
    /// Today's bars that have closed by `as_of`.
    pub session_bars: Vec<PublicBar>,
}

/// The quote board at one instant.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct MarketSnapshot {
    pub as_of: SimTime,
    pub quotes: Vec<Quote>,
}

/// A rendered page as published: where it lives, when, and its HTML. No
/// provenance, labels or subjects; any of that the agent wants, it has to
/// read out of the page.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct PublishedDocument {
    pub document_id: MediaId,
    /// The page's URL: its authoring site's host plus a path unique there.
    /// The exchange serves the page at exactly this URL.
    pub url: String,
    pub channel: MediaChannel,
    pub published_at: SimTime,
    pub html: String,
    /// Lowercase hex SHA-256 of `html`'s UTF-8 bytes, for integrity checks
    /// and the run's hash manifest (docs/technical.md §4.2, §4.3).
    pub html_sha256: String,
}

/// One push of newly visible documents to the exchange
/// ([`crate::publish`]). `sequence` starts at 1 and rises by one per
/// delivered batch; a batch that failed is re-sent unchanged under the same
/// sequence, so the receiver can treat a repeat as a duplicate.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct DocumentBatch {
    pub sequence: u64,
    /// Every document in the batch was published at or before this time.
    pub as_of: SimTime,
    pub documents: Vec<PublishedDocument>,
}

/// The quote board as of `as_of` (meant to be the world's present or a pause
/// within it, e.g. the 15:00 ET decision point, at which the 16:00 bar
/// does not exist yet).
pub fn market_snapshot(world: &World, as_of: SimTime) -> MarketSnapshot {
    let state = world.state();
    let sector_name = |t: &crate::market::TickerState| {
        state
            .corps
            .get(t.corp_id.0 as usize)
            .and_then(|c| state.sectors.get(usize::from(c.sector_id.0)))
            .map(|s| s.name.clone())
            .unwrap_or_default()
    };
    let quotes = state
        .market
        .tickers
        .iter()
        .filter(|t| t.last_close_at <= as_of)
        .map(|t| Quote {
            symbol: t.symbol.clone(),
            sector: sector_name(t),
            current_price: t.current_price,
            last_close: t.last_close,
            last_close_at: t.last_close_at,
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
    MarketSnapshot { as_of, quotes }
}

/// Documents published at or before `as_of` whose HTML the engine still
/// holds, in publication order. Once a page has been released
/// ([`World::release_html`]) the exchange has it and it is no longer
/// listed here.
pub fn documents(world: &World, as_of: SimTime) -> Vec<PublishedDocument> {
    let mut docs: Vec<PublishedDocument> = world
        .held_media()
        .iter()
        .filter(|m| m.published_at <= as_of)
        .filter_map(|m| {
            Some(PublishedDocument {
                document_id: m.media_id,
                url: m.url.clone(),
                channel: m.channel,
                published_at: m.published_at,
                html: m.html.clone()?,
                html_sha256: m.html_sha256.clone(),
            })
        })
        .collect();
    docs.sort_by_key(|d| (d.published_at, d.document_id));
    docs
}

/// A baseline series' hourly history up to `as_of`. Values are the parsed
/// source values, unaltered.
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

/// Lowercase hex SHA-256 of `bytes`.
pub fn sha256_hex(bytes: &[u8]) -> String {
    use sha2::{Digest, Sha256};
    Sha256::digest(bytes)
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect()
}

/// Serialize a publishable value to JSON: the engine's single outbound
/// encoding. Accepting only [`Publishable`] is what makes it impossible to
/// hand hidden state to the outbound path.
pub fn to_json<T: Publishable>(value: &T) -> Result<String, serde_json::Error> {
    serde_json::to_string(value)
}
