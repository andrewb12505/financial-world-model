//! The world: all hidden simulation state, and its initialization from the
//! baseline.
//!
//! [`World::initialize`] builds the state the simulation's **first round**
//! starts from:
//!
//! - every baseline ticker becomes a listed, tradable [`CorpState`] +
//!   [`TickerState`] pair (`corp_id == ticker_id ==` index in symbol order),
//!   priced at its final real close (day 0);
//! - the clock stands at the day-0 close (16:00 ET on the baseline's last
//!   session); round 1 is the next session. The clock is hourly and covers
//!   all 24 hours, so events may occur overnight before round 1 opens;
//! - latent traits, fundamentals and the political/government starting
//!   point are drawn from addressed RNG sub-streams.
//!
//! Corporations are never removed from the state: leaving the market is a
//! [`ListingStatus`] transition (`Distressed` → `Delisted`), which keeps
//! ids dense and stable for the whole run. (The insolvency mechanic that
//! drives that transition is not implemented yet.)
//!
//! Nothing here is published. [`crate::public`] projects what a person at the
//! exchange may see.

use crate::baseline::Baseline;
use crate::calibration::{self, CalibrationQuality, MarketCalibration};
use crate::clock::{Date, SimTime, TradingCalendar, TradingDay};
use crate::config::WorldConfig;
use crate::corp::{CorpState, Filing, FiscalQuarter, ListingStatus, SectorState};
use crate::events::{EventRecord, MediaChannel, MediaItem};
use crate::ids::{CorpId, SectorId, TickerId};
use crate::market::{BARS_PER_SESSION, MarketState, TickerState, scaffold_session_bar};
use crate::politics::{CongressSeats, GovState, Party, PoliticsState, Poll};
use crate::rng::{SeedTree, SimRng, StreamDomain};
use crate::sectors::{SectorAssignment, SectorMethod, assign_sectors};
use rand::RngExt;
use rand_distr::{Beta, Distribution, Normal};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

#[derive(Debug, thiserror::Error)]
pub enum WorldError {
    #[error("the baseline contains no bars")]
    EmptyBaseline,
    #[error("invalid distribution parameters for {what}: {detail}")]
    Distribution { what: &'static str, detail: String },
    #[error("state encoding failed: {0}")]
    Encode(#[from] rmp_serde::encode::Error),
}

/// All hidden simulation state. Serializable for fingerprints and the
/// post-run archive; **never** published (see [`crate::public`]).
#[derive(Clone, Debug, PartialEq, Serialize)]
pub struct WorldState {
    /// Current round (trading session); 1 is the first simulated session.
    pub round: u64,
    /// Current simulation instant (UTC, hourly clock).
    pub now: SimTime,
    pub market: MarketState,
    pub sectors: Vec<SectorState>,
    /// `corps[i].corp_id == CorpId(i)`.
    pub corps: Vec<CorpState>,
    pub politics: PoliticsState,
    pub gov: GovState,
    pub events: Vec<EventRecord>,
    pub media: Vec<MediaItem>,
    pub next_event_id: u64,
    pub next_media_id: u64,
    pub next_contract_id: u64,
}

/// A simulation world.
#[derive(Clone, Debug)]
pub struct World {
    seeds: SeedTree,
    baseline: Arc<Baseline>,
    calendar: TradingCalendar,
    sector_report: SectorReport,
    config: WorldConfig,
    state: WorldState,
    /// Index of the first page whose HTML may still be held: every earlier
    /// page has been released ([`World::release_html`]). Pages are appended
    /// in event order and wait at most a reporting lag, so the held pages
    /// are a short tail. Bookkeeping only, not state.
    first_held: usize,
    /// Every page URL so far, for unique paths. Bookkeeping only.
    media_urls: BTreeSet<String>,
    /// Indices into `media` of each outlet's articles, in push order, for
    /// page clutter and variant choice. Bookkeeping only.
    outlet_media: BTreeMap<String, Vec<usize>>,
    /// Running digests of `events` and `media` for [`World::fingerprint`].
    /// Bookkeeping only.
    log_digests: DigestCache,
}

/// The two log digests behind a lock, so [`World::fingerprint`] can extend
/// them through `&self` and `World` stays `Sync`.
#[derive(Debug)]
struct DigestCache(Mutex<(LogDigest, LogDigest)>);

impl DigestCache {
    fn new() -> Self {
        Self(Mutex::new((
            LogDigest::new(b"fwm/events/v1"),
            LogDigest::new(b"fwm/media/v1"),
        )))
    }
}

impl Clone for DigestCache {
    fn clone(&self) -> Self {
        // A poisoned lock still holds a consistent digest pair: each
        // extend step updates count and hash together.
        let inner = self.0.lock().unwrap_or_else(|e| e.into_inner()).clone();
        Self(Mutex::new(inner))
    }
}

/// A running digest of an append-only list: `d_0 = SHA-256(domain)`, then
/// `d_n = SHA-256(d_{n−1} || encode(item_n))`. Extending it hashes only the
/// items added since the last call.
#[derive(Clone, Debug)]
pub struct LogDigest {
    count: usize,
    hash: [u8; 32],
}

impl LogDigest {
    fn new(domain: &[u8]) -> Self {
        Self {
            count: 0,
            hash: Sha256::digest(domain).into(),
        }
    }

    /// Absorb `items[count..]` and return `(count, digest)`. The list must
    /// only ever have grown since the last call.
    fn extend<T: Serialize>(&mut self, items: &[T]) -> Result<(usize, [u8; 32]), WorldError> {
        for item in items.get(self.count..).unwrap_or(&[]) {
            let mut h = Sha256::new();
            h.update(self.hash);
            h.update(rmp_serde::to_vec(item)?);
            self.hash = h.finalize().into();
            self.count += 1;
        }
        Ok((self.count, self.hash))
    }
}

/// Diagnostics from sector assignment (not simulation state).
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct SectorReport {
    /// Corporations grouped by co-movement.
    pub clustered: usize,
    /// Corporations with too little history, given a seeded random sector.
    pub random: usize,
    pub iterations: u32,
    /// Mean similarity to own sector centroid.
    pub cohesion: f64,
    /// Mean similarity to the closest other sector centroid.
    pub separation: f64,
}

fn dist_err(what: &'static str) -> impl Fn(rand_distr::NormalError) -> WorldError {
    move |e| WorldError::Distribution {
        what,
        detail: e.to_string(),
    }
}

fn normal(mean: f64, sd: f64, what: &'static str) -> Result<Normal<f64>, WorldError> {
    Normal::new(mean, sd).map_err(dist_err(what))
}

impl World {
    /// Build round 1 from the baseline and config.
    pub fn initialize(baseline: Arc<Baseline>, cfg: &WorldConfig) -> Result<Self, WorldError> {
        let day0 = baseline
            .last_session_date()
            .ok_or(WorldError::EmptyBaseline)?;
        let seeds = SeedTree::new(cfg.seed);
        let calendar = TradingCalendar::new(day0);
        let day0_close = SimTime::from_et(day0, 16, 0);
        let calib = calibration::calibrate(&baseline, &cfg.calibration);

        let assignment = assign_sectors(&calib, &cfg.sectors, &seeds);
        let clustered = assignment
            .method
            .iter()
            .filter(|m| **m == SectorMethod::Clustered)
            .count();
        let sector_report = SectorReport {
            clustered,
            random: assignment.method.len() - clustered,
            iterations: assignment.iterations,
            cohesion: assignment.cohesion,
            separation: assignment.separation,
        };

        let market = init_market(&baseline, &calib);
        let (sectors, corps) = init_corps(&seeds, cfg, &market, &assignment, day0, day0_close)?;
        let politics = init_politics(&seeds, cfg, day0_close)?;
        let gov = init_gov(&seeds, cfg)?;

        Ok(Self {
            seeds,
            baseline,
            calendar,
            sector_report,
            config: cfg.clone(),
            first_held: 0,
            media_urls: BTreeSet::new(),
            outlet_media: BTreeMap::new(),
            log_digests: DigestCache::new(),
            state: WorldState {
                round: 1,
                now: day0_close,
                market,
                sectors,
                corps,
                politics,
                gov,
                events: vec![],
                media: vec![],
                next_event_id: 0,
                next_media_id: 0,
                next_contract_id: 0,
            },
        })
    }

    pub fn state(&self) -> &WorldState {
        &self.state
    }

    /// Advance one tick: the clock moves to the next top of the hour.
    ///
    /// On a regular-session hour (a bar closes now, see
    /// [`SimTime::market_slot`]) the market takes its **scaffold** step
    /// ([`crate::market::scaffold_session_bar`]): flat prices copied from the
    /// last baseline row, seeded volumes. The closing bar ends the session,
    /// so `round` moves to the next one. Overnight, on weekends and holidays
    /// the state carries over unchanged apart from the clock.
    ///
    /// Events are not generated here; the run loop ([`crate::run`]) emits
    /// them after the clock moves. Use [`crate::tick::TickChain::step`] to
    /// also record the tick.
    pub fn advance_tick(&mut self) {
        let now = self.state.now.next_hour();
        self.state.now = now;
        if let Some(slot) = now.market_slot() {
            // Session hours since day 0: completed sessions × bars + slot.
            let hour = (self.state.round - 1) * BARS_PER_SESSION as u64 + slot as u64;
            let entity = u32::try_from(hour).unwrap_or(u32::MAX);
            let mut rng = self.seeds.stream(StreamDomain::MarketScaffold, entity);
            scaffold_session_bar(&mut self.state.market, &self.baseline, now, slot, &mut rng);
            if slot + 1 == BARS_PER_SESSION {
                self.state.round += 1;
            }
        }
    }

    /// Drop the HTML of every page published at or before `as_of`, keeping
    /// its hash, title and URL. Called once those pages have been released
    /// (pushed to the exchange), so a long run does not hold every page it
    /// ever rendered. The fingerprint is unchanged: it covers the hash, not
    /// the HTML. Returns how many pages were dropped.
    pub fn release_html(&mut self, as_of: SimTime) -> usize {
        let media = &mut self.state.media;
        let mut n = 0;
        for m in media.iter_mut().skip(self.first_held) {
            if m.published_at <= as_of && m.html.take().is_some() {
                n += 1;
            }
        }
        while media.get(self.first_held).is_some_and(|m| m.html.is_none()) {
            self.first_held += 1;
        }
        n
    }

    /// The pages whose HTML may still be held (see [`World::release_html`]):
    /// every page before them has been released.
    pub fn held_media(&self) -> &[MediaItem] {
        self.state.media.get(self.first_held..).unwrap_or(&[])
    }

    /// Append a page, keeping the URL and outlet indexes in step. The
    /// newsroom adds every page through here.
    pub fn push_media(&mut self, item: MediaItem) {
        let i = self.state.media.len();
        self.media_urls.insert(item.url.clone());
        if item.channel == MediaChannel::WireJournalism {
            self.outlet_media
                .entry(item.outlet.clone())
                .or_default()
                .push(i);
        }
        self.state.media.push(item);
    }

    /// Whether a page already has `url`.
    pub fn has_url(&self, url: &str) -> bool {
        self.media_urls.contains(url)
    }

    /// An outlet's articles (site slug, e.g. `market_courier`), in the order
    /// they were added.
    pub fn outlet_articles(&self, outlet: &str) -> impl Iterator<Item = &MediaItem> {
        self.outlet_media
            .get(outlet)
            .into_iter()
            .flatten()
            .filter_map(|&i| self.state.media.get(i))
    }

    /// Mutable access for simulation steps (and tests). Hidden state stays
    /// inside the engine either way; publication goes only through
    /// [`crate::public`].
    pub fn state_mut(&mut self) -> &mut WorldState {
        &mut self.state
    }

    pub fn baseline(&self) -> &Baseline {
        &self.baseline
    }

    pub fn calendar(&self) -> &TradingCalendar {
        &self.calendar
    }

    pub fn seeds(&self) -> &SeedTree {
        &self.seeds
    }

    pub fn sector_report(&self) -> &SectorReport {
        &self.sector_report
    }

    /// The configuration the world was initialized with.
    pub fn config(&self) -> &WorldConfig {
        &self.config
    }

    /// Day 0: the baseline's final session.
    pub fn day0(&self) -> Date {
        self.calendar.day0()
    }

    /// SHA-256 over the canonical MessagePack encoding of the master seed,
    /// day 0 and the full hidden state. Two worlds with equal fingerprints
    /// are bit-identical; this is what the determinism tests compare.
    ///
    /// The two append-only logs, `events` and `media`, enter as running
    /// digests ([`LogDigest`]): each item is hashed once, when first seen,
    /// into a chain over every item so far. That commits to exactly the same
    /// content as encoding the lists whole, but the cost per tick no longer
    /// grows with the run. (A page's HTML is never encoded; its hash is.)
    pub fn fingerprint(&self) -> Result<[u8; 32], WorldError> {
        // Exhaustive on purpose: a new state field must be added here.
        let WorldState {
            round,
            now,
            market,
            sectors,
            corps,
            politics,
            gov,
            events,
            media,
            next_event_id,
            next_media_id,
            next_contract_id,
        } = &self.state;
        let mut logs = self.log_digests.0.lock().unwrap_or_else(|e| e.into_inner());
        let events = logs.0.extend(events)?;
        let media = logs.1.extend(media)?;
        let view = (
            (self.seeds.seed(), self.day0()),
            (round, now, market, sectors, corps, politics, gov),
            (events, media),
            (next_event_id, next_media_id, next_contract_id),
        );
        Ok(Sha256::digest(rmp_serde::to_vec(&view)?).into())
    }

    /// [`World::fingerprint`] as lowercase hex.
    pub fn fingerprint_hex(&self) -> Result<String, WorldError> {
        Ok(self
            .fingerprint()?
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect())
    }
}

fn init_market(baseline: &Baseline, calib: &MarketCalibration) -> MarketState {
    let tickers = baseline
        .series()
        .iter()
        .zip(&calib.tickers)
        .enumerate()
        .map(|(i, (series, c))| {
            // A series with no regular-session bar at all falls back to its
            // final print.
            let (close, close_at) = if c.day0_close.is_finite() {
                (c.day0_close, c.day0_close_at)
            } else {
                series
                    .last_bar()
                    .map(|b| (b.close, b.bar_end()))
                    .unwrap_or((0.0, SimTime::from_utc_minutes(0)))
            };
            let per_hour = BARS_PER_SESSION as f64;
            TickerState {
                ticker_id: TickerId(i as u32),
                corp_id: CorpId(i as u32),
                symbol: series.symbol().clone(),
                last_close: close,
                last_close_at: close_at,
                current_price: close,
                session_bars: vec![],
                base_daily_drift: c.base_daily_drift,
                base_daily_vol: c.base_daily_vol,
                base_daily_volume: c.base_daily_volume,
                calibration: c.quality,
                effective_drift: c.base_daily_drift / per_hour,
                effective_vol: c.base_daily_vol / per_hour.sqrt(),
                market_beta: c.market_beta,
                is_tradable: true,
            }
        })
        .collect();
    MarketState {
        tickers,
        intraday: calib.intraday.clone(),
    }
}

/// The last fiscal quarter completed before `date`.
fn last_completed_quarter(date: Date) -> FiscalQuarter {
    let q = (date.month() - 1) / 3; // 0-based current quarter
    if q == 0 {
        FiscalQuarter {
            year: date.year() - 1,
            quarter: 4,
        }
    } else {
        FiscalQuarter {
            year: date.year(),
            quarter: q,
        }
    }
}

/// Implied value of a public listing: average dollar volume ÷ daily
/// turnover (≈ market cap). Zero if it did not trade in the window.
fn implied_net_worth(t: &TickerState, turnover: f64) -> f64 {
    let v = t.base_daily_volume * t.last_close / turnover;
    if v.is_finite() && v > 0.0 { v } else { 0.0 }
}

/// Size and sector of one corporation before fundamentals are derived.
struct Draft {
    corp_id: CorpId,
    name: String,
    ticker_id: Option<TickerId>,
    sector_id: SectorId,
    net_worth: f64,
    rng: SimRng,
}

fn init_corps(
    seeds: &SeedTree,
    cfg: &WorldConfig,
    market: &MarketState,
    assignment: &SectorAssignment,
    day0: Date,
    day0_close: SimTime,
) -> Result<(Vec<SectorState>, Vec<CorpState>), WorldError> {
    let c = &cfg.corporate;
    let p = &cfg.private;
    let sentiment = normal(0.0, c.sentiment_sd, "corporate.sentiment_sd")?;
    let alignment = normal(0.0, c.alignment_sd, "corporate.alignment_sd")?;
    let margin = normal(
        c.operating_margin_mean,
        c.operating_margin_sd,
        "corporate.operating_margin",
    )?;
    let spin = Beta::new(c.spin_alpha, c.spin_beta).map_err(|e| WorldError::Distribution {
        what: "corporate.spin",
        detail: e.to_string(),
    })?;
    let size_noise = normal(0.0, p.size_noise_sd, "private.size_noise_sd")?;
    let k = assignment.names.len();

    // Public firms: sector from clustering, size implied by traded value.
    let mut drafts: Vec<Draft> = market
        .tickers
        .iter()
        .zip(&assignment.sector_of)
        .map(|(t, &sector_id)| Draft {
            corp_id: t.corp_id,
            name: t.symbol.to_string(),
            ticker_id: Some(t.ticker_id),
            sector_id,
            net_worth: implied_net_worth(t, c.public_daily_turnover),
            rng: seeds.stream(StreamDomain::Corporate, t.corp_id.0),
        })
        .collect();

    // The public market is the ground truth for feasible private firms:
    // per sector, the public members' net worths and their range.
    let mut peers: Vec<Vec<f64>> = vec![vec![]; k];
    for d in &drafts {
        if d.net_worth > 0.0 {
            peers[usize::from(d.sector_id.0)].push(d.net_worth);
        }
    }
    let all_peers: Vec<f64> = peers.iter().flatten().copied().collect();
    let sector_weights: Vec<f64> = peers.iter().map(|v| v.len() as f64).collect();

    // Private firms: sector in proportion to public membership, size from a
    // random same-sector public peer, clamped to the sector's public range.
    let mut used_names: std::collections::BTreeSet<String> =
        drafts.iter().map(|d| d.name.clone()).collect();
    let first_private = drafts.len() as u32;
    for idx in 0..p.count {
        let mut rng = seeds.stream(StreamDomain::PrivateCorporate, idx);
        let j = crate::private::weighted_index(&mut rng, &sector_weights);
        let pool = if peers[j].is_empty() {
            &all_peers
        } else {
            &peers[j]
        };
        let net_worth = if pool.is_empty() {
            0.0
        } else {
            let peer = pool[rng.random_range(0..pool.len())];
            let (lo, hi) = pool.iter().fold((f64::INFINITY, 0.0f64), |(lo, hi), &v| {
                (lo.min(v), hi.max(v))
            });
            (peer * p.size_scale * size_noise.sample(&mut rng).exp()).clamp(lo, hi)
        };
        // Names come from their own stream, so a collision redraw never
        // shifts a firm's traits.
        let mut name_rng = seeds.stream(StreamDomain::PrivateName, idx);
        let mut name = crate::private::generate_name(&mut name_rng);
        while !used_names.insert(name.clone()) {
            name = crate::private::generate_name(&mut name_rng);
        }
        drafts.push(Draft {
            corp_id: CorpId(first_private + idx),
            name,
            ticker_id: None,
            sector_id: SectorId(j as u16),
            net_worth,
            rng,
        });
    }

    // Demand splits across sectors by combined (public + private) net worth,
    // evenly if nothing has value; share is net worth within the sector.
    let mut sector_nw = vec![0.0f64; k];
    let mut sector_members = vec![0usize; k];
    for d in &drafts {
        sector_nw[usize::from(d.sector_id.0)] += d.net_worth;
        sector_members[usize::from(d.sector_id.0)] += 1;
    }
    let total_nw: f64 = sector_nw.iter().sum();
    let sectors: Vec<SectorState> = assignment
        .names
        .iter()
        .enumerate()
        .map(|(j, name)| SectorState {
            sector_id: SectorId(j as u16),
            name: name.clone(),
            quarterly_demand: if total_nw > 0.0 {
                c.total_quarterly_demand * sector_nw[j] / total_nw
            } else {
                c.total_quarterly_demand / k as f64
            },
        })
        .collect();
    let period = last_completed_quarter(day0);
    let calendar = TradingCalendar::new(day0);

    let corps = drafts
        .into_iter()
        .map(|mut d| {
            let j = usize::from(d.sector_id.0);
            let rng = &mut d.rng;
            // Fixed draw order per corporation: append new draws at the end.
            let public_sentiment = sentiment.sample(rng).clamp(-1.0, 1.0);
            let party_alignment = alignment.sample(rng).clamp(-1.0, 1.0);
            let operating_margin = margin.sample(rng).clamp(-0.5, 0.6);
            let spin_propensity = spin.sample(rng);
            let cash_quarters = rng.random_range(c.cash_quarters_min..c.cash_quarters_max);
            let earnings_draw = rng.random_range(1..=c.earnings_spread_sessions);

            let is_public = d.ticker_id.is_some();
            let market_share = if sector_nw[j] > 0.0 {
                d.net_worth / sector_nw[j]
            } else {
                1.0 / sector_members[j].max(1) as f64
            };
            let quarterly_revenue = sectors[j].quarterly_demand * market_share;
            let cash_reserve = quarterly_revenue * cash_quarters;
            CorpState {
                corp_id: d.corp_id,
                name: d.name,
                ticker_id: d.ticker_id,
                sector_id: d.sector_id,
                listing_status: if is_public {
                    ListingStatus::Public
                } else {
                    ListingStatus::Private
                },
                net_worth: d.net_worth,
                market_share,
                public_sentiment,
                party_alignment,
                quarterly_revenue,
                operating_margin,
                cash_reserve,
                spin_propensity,
                next_earnings_day: is_public.then_some(TradingDay(earnings_draw)),
                earnings_announced: false,
                last_filing: is_public.then(|| {
                    let income = crate::corp::income(
                        quarterly_revenue,
                        operating_margin,
                        cfg.government.corp_tax_rate,
                    );
                    // The quarter before the one the first report covers,
                    // so consecutive reports are three months apart.
                    let first_report = calendar.date_of(TradingDay(earnings_draw));
                    let covered = crate::corp::period_end_before(first_report);
                    Filing {
                        period,
                        period_end: covered.add_months(-3).end_of_month(),
                        filed_at: day0_close,
                        quarterly_revenue,
                        operating_income: income.operating_income,
                        income_tax: income.income_tax,
                        net_income: income.net_income,
                        cash_reserve,
                    }
                }),
            }
        })
        .collect();
    Ok((sectors, corps))
}

fn init_politics(
    seeds: &SeedTree,
    cfg: &WorldConfig,
    day0_close: SimTime,
) -> Result<PoliticsState, WorldError> {
    let p = &cfg.politics;
    let mut rng = seeds.stream(StreamDomain::Politics, 0);
    let voter_lean = normal(0.0, p.lean_sd, "politics.lean_sd")?
        .sample(&mut rng)
        .clamp(-1.0, 1.0);
    let voter_turnout = normal(p.turnout_mean, p.turnout_sd, "politics.turnout")?
        .sample(&mut rng)
        .clamp(0.5, 1.0);
    // The sitting president's party: more likely the one the electorate
    // leans toward.
    let p_b = (0.5 + voter_lean / 2.0).clamp(0.0, 1.0);
    let executive_party = if rng.random_bool(p_b) {
        Party::PartyB
    } else {
        Party::PartyA
    };
    let seat_noise = normal(0.0, p.seat_noise_sd, "politics.seat_noise_sd")?.sample(&mut rng);
    let share_b = (0.5 + voter_lean * p.seat_sensitivity + seat_noise).clamp(0.0, 1.0);
    let total = p.congress_seats;
    let party_b = ((f64::from(total) * share_b).round() as u16).min(total);
    let poll_noise = normal(0.0, p.poll_noise_sd, "politics.poll_noise_sd")?;
    let latest_poll = Some(Poll {
        lean_estimate: (voter_lean + poll_noise.sample(&mut rng)).clamp(-1.0, 1.0),
        turnout_estimate: (voter_turnout + poll_noise.sample(&mut rng)).clamp(0.0, 1.0),
        margin_of_error: p.poll_margin_of_error,
        published_at: day0_close,
    });
    Ok(PoliticsState {
        voter_lean,
        voter_turnout,
        latest_poll,
        executive_party,
        congress: CongressSeats {
            party_a: total - party_b,
            party_b,
        },
    })
}

fn init_gov(seeds: &SeedTree, cfg: &WorldConfig) -> Result<GovState, WorldError> {
    let g = &cfg.government;
    let mut rng = seeds.stream(StreamDomain::Government, 0);
    let ratio = normal(
        g.workload_ratio_mean,
        g.workload_ratio_sd,
        "government.workload",
    )?
    .sample(&mut rng)
    .max(0.0);
    let workload = (f64::from(g.headcount) * ratio).round();
    Ok(GovState {
        corp_tax_rate: g.corp_tax_rate,
        sector_subsidies: BTreeMap::new(),
        gov_headcount: g.headcount,
        gov_workload: if workload >= f64::from(u32::MAX) {
            u32::MAX
        } else {
            workload as u32
        },
        active_contracts: vec![],
    })
}

/// Count of tickers by calibration outcome, for run summaries.
pub fn calibration_summary(state: &WorldState) -> (usize, usize) {
    state
        .market
        .tickers
        .iter()
        .fold((0, 0), |(c, f), t| match t.calibration {
            CalibrationQuality::Calibrated { .. } => (c + 1, f),
            CalibrationQuality::Fallback { .. } => (c, f + 1),
        })
}
