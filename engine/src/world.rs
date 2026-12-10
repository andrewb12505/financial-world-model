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
use crate::events::{EventRecord, MediaItem};
use crate::ids::{CorpId, SectorId, TickerId};
use crate::market::{BARS_PER_SESSION, MarketState, TickerState};
use crate::politics::{CongressSeats, GovState, Party, PoliticsState, Poll};
use crate::rng::{SeedTree, SimRng, StreamDomain};
use crate::sectors::{SectorAssignment, SectorMethod, assign_sectors};
use rand::RngExt;
use rand_distr::{Beta, Distribution, Normal};
use serde::Serialize;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::sync::Arc;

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
    state: WorldState,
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

    /// Day 0: the baseline's final session.
    pub fn day0(&self) -> Date {
        self.calendar.day0()
    }

    /// SHA-256 over the canonical MessagePack encoding of the master seed,
    /// day 0 and the full hidden state. Two worlds with equal fingerprints
    /// are bit-identical; this is what the determinism tests compare.
    pub fn fingerprint(&self) -> Result<[u8; 32], WorldError> {
        let bytes = rmp_serde::to_vec(&(self.seeds.seed(), self.day0(), &self.state))?;
        Ok(Sha256::digest(&bytes).into())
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

fn init_corps(
    seeds: &SeedTree,
    cfg: &WorldConfig,
    market: &MarketState,
    assignment: &SectorAssignment,
    day0: Date,
    day0_close: SimTime,
) -> Result<(Vec<SectorState>, Vec<CorpState>), WorldError> {
    let c = &cfg.corporate;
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

    // Size signal: average dollar volume, the only one the baseline carries.
    let dollar_volume: Vec<f64> = market
        .tickers
        .iter()
        .map(|t| {
            let v = t.base_daily_volume * t.last_close;
            if v.is_finite() && v > 0.0 { v } else { 0.0 }
        })
        .collect();
    let k = assignment.names.len();
    let mut sector_dv = vec![0.0f64; k];
    let mut sector_members = vec![0usize; k];
    for (sector, dv) in assignment.sector_of.iter().zip(&dollar_volume) {
        sector_dv[usize::from(sector.0)] += dv;
        sector_members[usize::from(sector.0)] += 1;
    }
    let total_dv: f64 = sector_dv.iter().sum();

    // Demand splits across sectors by combined dollar volume (evenly if no
    // ticker traded); market share is within the sector.
    let sectors: Vec<SectorState> = assignment
        .names
        .iter()
        .enumerate()
        .map(|(j, name)| SectorState {
            sector_id: SectorId(j as u16),
            name: name.clone(),
            quarterly_demand: if total_dv > 0.0 {
                c.total_quarterly_demand * sector_dv[j] / total_dv
            } else {
                c.total_quarterly_demand / k as f64
            },
        })
        .collect();
    let period = last_completed_quarter(day0);

    let corps = market
        .tickers
        .iter()
        .zip(&dollar_volume)
        .zip(&assignment.sector_of)
        .map(|((t, &dv), &sector_id)| {
            let j = usize::from(sector_id.0);
            let mut rng: SimRng = seeds.stream(StreamDomain::Corporate, t.corp_id.0);
            // Fixed draw order per corporation: changing it re-rolls every
            // corporation, so append new draws at the end.
            let public_sentiment = sentiment.sample(&mut rng).clamp(-1.0, 1.0);
            let party_alignment = alignment.sample(&mut rng).clamp(-1.0, 1.0);
            let operating_margin = margin.sample(&mut rng).clamp(-0.5, 0.6);
            let spin_propensity = spin.sample(&mut rng);
            let cash_quarters = rng.random_range(c.cash_quarters_min..c.cash_quarters_max);
            let next_earnings_day = TradingDay(rng.random_range(1..=c.earnings_spread_sessions));

            let market_share = if sector_dv[j] > 0.0 {
                dv / sector_dv[j]
            } else {
                1.0 / sector_members[j].max(1) as f64
            };
            let quarterly_revenue = sectors[j].quarterly_demand * market_share;
            let cash_reserve = quarterly_revenue * cash_quarters;
            Ok(CorpState {
                corp_id: t.corp_id,
                name: t.symbol.to_string(),
                ticker_id: Some(t.ticker_id),
                sector_id,
                listing_status: ListingStatus::Public,
                market_share,
                public_sentiment,
                party_alignment,
                quarterly_revenue,
                operating_margin,
                cash_reserve,
                spin_propensity,
                next_earnings_day,
                last_filing: Some(Filing {
                    period,
                    filed_at: day0_close,
                    quarterly_revenue,
                    cash_reserve,
                }),
            })
        })
        .collect::<Result<Vec<_>, WorldError>>()?;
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
