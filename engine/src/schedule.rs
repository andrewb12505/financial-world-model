//! The event scheduler: which events happen at each tick.
//!
//! Every event kind has a **trigger** that decides when it fires:
//!
//! | trigger | kinds | rule |
//! |---|---|---|
//! | scheduled, per company | [`EventKind::EarningsReport`], [`EventKind::EarningsNotice`] | each public company reports every [`QUARTER_SESSIONS`] sessions, at its own hour; it announces the date a few weeks ahead |
//! | random | tax change, contract award, poll release, sector demand shift | a Poisson process: an expected count per session day, spread over the day by an hour-of-day profile, scaled on non-session days |
//! | calendar window | *(designed, not built)* | election seasons, holiday seasons: a parsable start, end and key day; a random kind's rate is raised (or allowed at all) only inside its window |
//!
//! The **tier** ([`Tier`](crate::events::Tier)) is separate from the trigger: it decides how much
//! journalism an event draws, not whether it happens. Every public company
//! files on schedule; only the large ones are covered by the press.
//!
//! The math (rates, profiles, the quiet-window probability) is written out
//! in `docs/simulation-math.md`; keep that document in step with this
//! module.
//!
//! # Determinism
//!
//! The scheduler is a pure function of the world state and the seed:
//!
//! - a company's reporting habit (before the open or after the close, and
//!   how far ahead it announces) comes from stream `(EarningsHabit,
//!   corp_id)` and never changes;
//! - each random kind at each tick draws from its own stream
//!   `(EventSchedule, hour × 16 + kind)`, so changing one kind's rate never
//!   moves another kind's draws.
//!
//! [`due`] lists the events of the current tick in a fixed order: earnings
//! notices, then earnings reports (both in `corp_id` order), then random
//! kinds in [`RANDOM_KINDS`] order.

use crate::clock::{SimTime, TradingCalendar, TradingDay};
use crate::corp::ListingStatus;
use crate::events::EventKind;
use crate::ids::CorpId;
use crate::newsroom::QUARTER_SESSIONS;
use crate::rng::{SimRng, StreamDomain};
use crate::world::World;
use rand::RngExt;
use serde::{Deserialize, Serialize};

/// ET hour at which a company that reports before the open publishes.
pub const PREMARKET_HOUR: u8 = 7;
/// ET hour at which a company that reports after the close publishes (the
/// first tick after the 16:00 close).
pub const AFTER_CLOSE_HOUR: u8 = 17;
/// ET hour at which earnings-date notices go out.
pub const NOTICE_HOUR: u8 = 8;

/// The unscheduled kinds, in the order [`due`] draws them.
pub const RANDOM_KINDS: [EventKind; 4] = [
    EventKind::CorporateTaxChange,
    EventKind::ContractAward,
    EventKind::PollRelease,
    EventKind::SectorDemandShift,
];

/// Event cadence (`[events]` in `world.toml`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct EventParams {
    pub earnings: EarningsParams,
    pub corporate_tax_change: RateParams,
    pub contract_award: RateParams,
    pub poll_release: RateParams,
    pub sector_demand_shift: RateParams,
}

/// The earnings schedule.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct EarningsParams {
    /// Share of companies that report before the open
    /// ([`PREMARKET_HOUR`]); the rest report after the close
    /// ([`AFTER_CLOSE_HOUR`]). Each company keeps its habit.
    pub premarket_share: f64,
    /// A company announces its report date this many sessions ahead,
    /// drawn once per company in `[min, max]`.
    pub notice_sessions_min: u64,
    pub notice_sessions_max: u64,
    /// Results of the largest companies (this share of public companies,
    /// by size) are [`Tier::Major`](crate::events::Tier::Major).
    pub major_fraction: f64,
    /// Results of the next largest, up to this share, are
    /// [`Tier::Notable`](crate::events::Tier::Notable); the rest are
    /// routine (primary sources only).
    pub notable_fraction: f64,
}

/// The rate of a random kind.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct RateParams {
    /// Expected events per session day (weekday, not a market holiday).
    pub per_day: f64,
    /// Rate multiplier on days the market is closed (weekends, holidays).
    pub off_day_factor: f64,
}

impl RateParams {
    const fn new(per_day: f64, off_day_factor: f64) -> Self {
        Self {
            per_day,
            off_day_factor,
        }
    }
}

impl Default for EarningsParams {
    fn default() -> Self {
        Self {
            premarket_share: 0.5,
            notice_sessions_min: 10,
            notice_sessions_max: 20,
            major_fraction: 0.02,
            notable_fraction: 0.15,
        }
    }
}

impl Default for EventParams {
    fn default() -> Self {
        Self {
            earnings: EarningsParams::default(),
            corporate_tax_change: RateParams::new(0.012, 0.0),
            contract_award: RateParams::new(1.0, 0.0),
            poll_release: RateParams::new(0.4, 0.3),
            sector_demand_shift: RateParams::new(0.6, 0.0),
        }
    }
}

impl EventParams {
    /// The rate of a random kind; `None` for scheduled kinds.
    pub fn rate(&self, kind: EventKind) -> Option<&RateParams> {
        match kind {
            EventKind::CorporateTaxChange => Some(&self.corporate_tax_change),
            EventKind::ContractAward => Some(&self.contract_award),
            EventKind::PollRelease => Some(&self.poll_release),
            EventKind::SectorDemandShift => Some(&self.sector_demand_shift),
            EventKind::EarningsReport | EventKind::EarningsNotice => None,
        }
    }

    pub fn validate(&self) -> Result<(), String> {
        let e = &self.earnings;
        let share = |v: f64| (0.0..=1.0).contains(&v);
        if !share(e.premarket_share) {
            return Err("events.earnings.premarket_share must be in [0, 1]".into());
        }
        if !(1..=e.notice_sessions_max).contains(&e.notice_sessions_min)
            || e.notice_sessions_max >= QUARTER_SESSIONS
        {
            return Err(format!(
                "events.earnings.notice_sessions_min must be >= 1 and <= notice_sessions_max, \
                 and notice_sessions_max < {QUARTER_SESSIONS}"
            ));
        }
        if !(share(e.major_fraction)
            && share(e.notable_fraction)
            && e.major_fraction <= e.notable_fraction)
        {
            return Err(
                "events.earnings: need 0 <= major_fraction <= notable_fraction <= 1".into(),
            );
        }
        for kind in RANDOM_KINDS {
            let r = self.rate(kind).ok_or("random kind without a rate")?;
            // At most a few events of one kind per hour: the Poisson draw
            // below is exact but meant for small rates.
            if !(r.per_day.is_finite() && (0.0..=24.0).contains(&r.per_day)) {
                return Err(format!("events.{}.per_day must be in [0, 24]", kind.stem()));
            }
            if !(r.off_day_factor.is_finite() && (0.0..=1.0).contains(&r.off_day_factor)) {
                return Err(format!(
                    "events.{}.off_day_factor must be in [0, 1]",
                    kind.stem()
                ));
            }
        }
        Ok(())
    }
}

/// How a random kind's daily rate is spread over the ET day: a weight per
/// hour, summing to 1. Scheduled kinds have none (all zero).
pub fn hour_weights(kind: EventKind) -> [f64; 24] {
    let mut w = [0.0; 24];
    let mut set = |hours: &[(usize, f64)]| {
        for &(h, x) in hours {
            w[h] = x;
        }
    };
    match kind {
        // Floor votes: late morning into the evening.
        EventKind::CorporateTaxChange => set(&[
            (11, 1.0),
            (12, 1.0),
            (13, 1.0),
            (14, 1.0),
            (15, 1.0),
            (16, 1.0),
            (17, 1.0),
            (18, 1.0),
        ]),
        // Award announcements: business hours.
        EventKind::ContractAward => set(&[
            (9, 1.0),
            (10, 1.0),
            (11, 1.0),
            (12, 1.0),
            (13, 1.0),
            (14, 1.0),
            (15, 1.0),
            (16, 1.0),
            (17, 1.0),
        ]),
        // Polls: mostly morning releases, some early evening.
        EventKind::PollRelease => set(&[
            (6, 2.0),
            (7, 2.0),
            (8, 2.0),
            (9, 2.0),
            (10, 2.0),
            (11, 2.0),
            (17, 1.0),
            (18, 1.0),
            (19, 1.0),
        ]),
        // Statistical releases at fixed morning times.
        EventKind::SectorDemandShift => set(&[(8, 1.0), (10, 1.0)]),
        EventKind::EarningsReport | EventKind::EarningsNotice => {}
    }
    let total: f64 = w.iter().sum();
    if total > 0.0 {
        for x in &mut w {
            *x /= total;
        }
    }
    w
}

/// A company's fixed reporting habit.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct EarningsHabit {
    /// Reports before the open ([`PREMARKET_HOUR`]) rather than after the
    /// close ([`AFTER_CLOSE_HOUR`]).
    pub premarket: bool,
    /// Announces its report date this many sessions ahead.
    pub notice_lead: u64,
}

impl EarningsHabit {
    /// The ET hour the company's results come out.
    pub fn report_hour(self) -> u8 {
        if self.premarket {
            PREMARKET_HOUR
        } else {
            AFTER_CLOSE_HOUR
        }
    }
}

/// `corp`'s reporting habit, drawn from its own stream (stable for the run).
pub fn earnings_habit(world: &World, corp: CorpId) -> EarningsHabit {
    let p = &world.config().events.earnings;
    let mut rng = world.seeds().stream(StreamDomain::EarningsHabit, corp.0);
    let premarket = rng.random::<f64>() < p.premarket_share;
    let notice_lead = rng.random_range(p.notice_sessions_min..=p.notice_sessions_max);
    EarningsHabit {
        premarket,
        notice_lead,
    }
}

/// The session on which a report due on `due` is announced: `due − lead`.
/// `TradingDay(0)` means the notice predates the run (the report is due
/// within `lead` sessions of day 0); those go out together when the run
/// starts ([`backlog`]).
pub fn notice_day(due: TradingDay, lead: u64) -> TradingDay {
    TradingDay(due.0.saturating_sub(lead))
}

/// Notices whose date falls on or before day 0: reports due so soon that
/// the real announcement would already be out when the run begins. The run
/// publishes them at day 0's close, before the first tick, so they are
/// readable from the agent's first turn and the daily cadence is steady
/// from session 1. Corp order.
pub fn backlog(world: &World) -> Vec<Due> {
    world
        .state()
        .corps
        .iter()
        .filter(|c| c.listing_status == ListingStatus::Public && !c.earnings_announced)
        .filter_map(|c| Some((c, c.next_earnings_day?)))
        .filter(|(c, due)| notice_day(*due, earnings_habit(world, c.corp_id).notice_lead).0 == 0)
        .map(|(c, _)| Due {
            kind: EventKind::EarningsNotice,
            subject: Some(c.corp_id),
        })
        .collect()
}

/// The trading session under way today (ET), or `None` on a day the market
/// is closed. Session `n` is [`TradingDay`]`(n)`: day 0 is the baseline's
/// last session, the first simulated session is 1.
pub fn session_today(world: &World) -> Option<TradingDay> {
    let now = world.state().now;
    if !TradingCalendar::is_session(now.et_date()) {
        return None;
    }
    // `round` is the session in progress until its 16:00 close, then the
    // next one.
    let round = world.state().round;
    let (hour, _) = now.et_hm();
    Some(TradingDay(if hour >= 16 { round - 1 } else { round }))
}

/// Whole hours from day 0's close to the world's present: the tick index.
pub fn hours_since_day0(world: &World) -> u64 {
    let day0_close = SimTime::from_et(world.day0(), 16, 0);
    let minutes = world.state().now.utc_minutes() - day0_close.utc_minutes();
    u64::try_from(minutes / 60).unwrap_or(0)
}

/// An event the scheduler wants at the current tick.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Due {
    pub kind: EventKind,
    /// The company, for scheduled company events.
    pub subject: Option<CorpId>,
}

/// The expected count of random `kind` events in the tick ending now.
pub fn hourly_rate(world: &World, kind: EventKind) -> f64 {
    let Some(r) = world.config().events.rate(kind) else {
        return 0.0;
    };
    let now = world.state().now;
    let day = if TradingCalendar::is_session(now.et_date()) {
        1.0
    } else {
        r.off_day_factor
    };
    let (hour, _) = now.et_hm();
    r.per_day * day * hour_weights(kind)[usize::from(hour)]
}

/// Every event due at the world's present, in [`due`]'s fixed order (see
/// the module docs).
pub fn due(world: &World) -> Vec<Due> {
    let mut out = vec![];
    let state = world.state();
    let (hour, minute) = state.now.et_hm();
    if minute != 0 {
        return out;
    }
    if let Some(today) = session_today(world) {
        let public = || {
            state
                .corps
                .iter()
                .filter(|c| c.listing_status == ListingStatus::Public)
                .filter_map(|c| Some((c, c.next_earnings_day?)))
        };
        if hour == NOTICE_HOUR {
            for (c, due) in public() {
                let habit = earnings_habit(world, c.corp_id);
                let window = notice_day(due, habit.notice_lead).0.max(1)..=due.0;
                if !c.earnings_announced && window.contains(&today.0) {
                    out.push(Due {
                        kind: EventKind::EarningsNotice,
                        subject: Some(c.corp_id),
                    });
                }
            }
        }
        if hour == PREMARKET_HOUR || hour == AFTER_CLOSE_HOUR {
            for (c, due) in public() {
                if due == today && earnings_habit(world, c.corp_id).report_hour() == hour {
                    out.push(Due {
                        kind: EventKind::EarningsReport,
                        subject: Some(c.corp_id),
                    });
                }
            }
        }
    }
    let tick = hours_since_day0(world);
    for (slot, kind) in RANDOM_KINDS.into_iter().enumerate() {
        let lambda = hourly_rate(world, kind);
        if lambda <= 0.0 {
            continue;
        }
        let entity = u32::try_from(tick * 16 + slot as u64).unwrap_or(u32::MAX);
        let mut rng = world.seeds().stream(StreamDomain::EventSchedule, entity);
        for _ in 0..poisson(&mut rng, lambda) {
            out.push(Due {
                kind,
                subject: None,
            });
        }
    }
    out
}

/// A Poisson(`lambda`) draw by multiplying uniforms (Knuth), exact and fast
/// for the small rates used here. Capped at 64 as a guard.
pub fn poisson(rng: &mut SimRng, lambda: f64) -> u32 {
    let limit = (-lambda).exp();
    let mut product: f64 = rng.random();
    let mut k = 0;
    while product > limit && k < 64 {
        product *= rng.random::<f64>();
        k += 1;
    }
    k
}
