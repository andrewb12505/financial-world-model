//! The run loop: tick after tick until the deadline or a stop signal.
//!
//! A run starts from an initialized world at day 0's close, records it as
//! tick 0 and releases whatever is due. Each tick then, in order:
//!
//! 1. advances the clock one hour ([`World::advance_tick`]; on session hours
//!    this includes the scaffold market step);
//! 2. emits every event the scheduler has due at the new time
//!    ([`crate::schedule::due`]: earnings on each company's schedule, the
//!    other kinds at random by their configured rates);
//! 3. records the tick in the [`TickChain`]: the fingerprint covers steps 1
//!    and 2;
//! 4. releases the documents that are now due: pushed to the exchange when
//!    publishing is on, otherwise only counted. Released pages' HTML is then
//!    dropped from memory ([`World::release_html`]); their hashes stay.
//!
//! # Ending a run
//!
//! The deadline is counted in **calendar days** (`[run] days`): the run
//! ends at the 16:00 ET close that many days after day 0 ([`deadline`]).
//! The clock ticks on the UTC hour and 16:00 ET is always one, in winter and
//! summer alike, so the last tick lands exactly on the deadline.
//!
//! A stop flag (set by the binary's SIGINT/SIGTERM handler) ends the run
//! earlier. It is checked **between** ticks, so a run never stops halfway
//! through one: the chain head always describes a whole tick.
//!

use crate::clock::{Date, SimTime};
use crate::events::{EventKind, Tier};
use crate::ids::EventId;
use crate::newsroom::{Newsroom, NewsroomError};
use crate::publish::{PublishError, Publisher};
use crate::schedule;
use crate::tick::{TickChain, TickRecord};
use crate::world::{World, WorldError};
use std::fmt;
use std::sync::atomic::{AtomicBool, Ordering};

#[derive(Debug, thiserror::Error)]
pub enum RunError {
    #[error(transparent)]
    World(#[from] WorldError),
    #[error("publishing to the exchange: {0}")]
    Publish(#[from] PublishError),
}

/// The 16:00 ET close `days` calendar days after `day0`.
pub fn deadline(day0: Date, days: u32) -> SimTime {
    SimTime::from_et(day0.add_days(i64::from(days)), 16, 0)
}

/// Why a run ended.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum StopReason {
    /// The clock reached the deadline.
    Deadline,
    /// The stop flag was set (a stop signal).
    Stopped,
}

impl fmt::Display for StopReason {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Self::Deadline => "deadline",
            Self::Stopped => "stopped",
        })
    }
}

/// What one tick did, for the tick's log line.
#[derive(Debug)]
pub struct TickReport {
    pub record: TickRecord,
    /// The world's `round` after the tick.
    pub round: u64,
    /// The session bar slot that closed at this tick, if any.
    pub session_slot: Option<usize>,
    /// Events emitted at this tick, in [`crate::schedule::due`] order.
    pub emitted: Vec<Emitted>,
    /// Due events the current state did not allow, with the reason.
    pub skipped: Vec<(EventKind, NewsroomError)>,
    /// Documents created at this tick (primary sources due now, coverage
    /// later).
    pub documents: usize,
    /// Documents that became due at this tick and were released.
    pub released: usize,
}

/// One emitted event, as the tick report shows it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Emitted {
    pub kind: EventKind,
    pub id: EventId,
    pub tier: Tier,
    /// The event's log name (`earnings_report ABC 2026Q4`).
    pub name: String,
}

/// Totals over a run so far.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub struct RunTotals {
    /// Earnings notices published at the start ([`schedule::backlog`]).
    pub backlog: usize,
    /// Events emitted by ticks (the backlog not included).
    pub events: usize,
    pub skipped: usize,
    pub released: usize,
}

/// A run in progress. (No `Debug`: the publisher holds the signing
/// secrets and is never printed.)
pub struct Run<'a> {
    world: World,
    newsroom: &'a Newsroom,
    publisher: Option<Publisher>,
    chain: TickChain,
    deadline: SimTime,
    totals: RunTotals,
}

impl<'a> Run<'a> {
    /// Publish the earnings-notice backlog ([`schedule::backlog`]) at day
    /// 0's close, record the world as tick 0 and release what is already
    /// due. The deadline comes from the world's config.
    pub fn start(
        mut world: World,
        newsroom: &'a Newsroom,
        publisher: Option<Publisher>,
    ) -> Result<Self, RunError> {
        let now = world.state().now;
        let mut backlog = 0;
        for due in schedule::backlog(&world) {
            if newsroom
                .emit_for(&mut world, due.kind, now, due.subject)
                .is_ok()
            {
                backlog += 1;
            }
        }
        let chain = TickChain::start(&world)?;
        let deadline = deadline(world.day0(), world.config().run.days);
        let mut run = Self {
            world,
            newsroom,
            publisher,
            chain,
            deadline,
            totals: RunTotals {
                backlog,
                ..RunTotals::default()
            },
        };
        run.totals.released = run.release()?;
        Ok(run)
    }

    /// Advance one tick (see the module docs for the order of steps).
    pub fn tick(&mut self) -> Result<TickReport, RunError> {
        let newsroom = self.newsroom;
        let before = self.world.state().media.len();
        let (record, (ids, skipped)) = self.chain.step_with(&mut self.world, |w| {
            let now = w.state().now;
            let (mut ids, mut skipped) = (vec![], vec![]);
            for due in schedule::due(w) {
                match newsroom.emit_for(w, due.kind, now, due.subject) {
                    Ok(id) => ids.push(id),
                    Err(e) => skipped.push((due.kind, e)),
                }
            }
            Ok::<_, WorldError>((ids, skipped))
        })?;
        let events = &self.world.state().events;
        let emitted: Vec<Emitted> = ids
            .into_iter()
            .filter_map(|id| events.get(usize::try_from(id.0).ok()?))
            .map(|e| Emitted {
                kind: e.kind,
                id: e.event_id,
                tier: e.tier,
                name: e.name.clone(),
            })
            .collect();
        let documents = self.world.state().media.len() - before;
        let released = self.release()?;
        self.totals.events += emitted.len();
        self.totals.skipped += skipped.len();
        self.totals.released += released;
        Ok(TickReport {
            record,
            round: self.world.state().round,
            session_slot: record.at.market_slot(),
            emitted,
            skipped,
            documents,
            released,
        })
    }

    /// Tick until the deadline, or until `stop` is set (checked before
    /// every tick). `on_tick` sees every tick's report, e.g. to log it.
    pub fn run_until(
        &mut self,
        stop: &AtomicBool,
        mut on_tick: impl FnMut(&TickReport),
    ) -> Result<StopReason, RunError> {
        loop {
            if self.world.state().now >= self.deadline {
                return Ok(StopReason::Deadline);
            }
            if stop.load(Ordering::SeqCst) {
                return Ok(StopReason::Stopped);
            }
            let report = self.tick()?;
            on_tick(&report);
        }
    }

    /// Release documents due by the world's present, then drop their HTML.
    /// Returns how many became due since the last release.
    fn release(&mut self) -> Result<usize, RunError> {
        let now = self.world.state().now;
        let sent = match self.publisher.as_mut() {
            Some(p) => Some(p.publish(&self.world, now)?),
            None => None,
        };
        let dropped = self.world.release_html(now);
        Ok(sent.unwrap_or(dropped))
    }

    pub fn world(&self) -> &World {
        &self.world
    }

    pub fn chain(&self) -> &TickChain {
        &self.chain
    }

    /// When the run ends unless stopped first.
    pub fn deadline(&self) -> SimTime {
        self.deadline
    }

    pub fn totals(&self) -> RunTotals {
        self.totals
    }

    /// Batches the exchange has acknowledged, when publishing is on.
    pub fn batches(&self) -> Option<u64> {
        self.publisher.as_ref().map(Publisher::acknowledged)
    }
}
