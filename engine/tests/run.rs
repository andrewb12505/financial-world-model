//! The run loop: scaffold events every tick, a deadline counted in calendar
//! days, and a stop flag honoured between ticks.

mod common;

use common::*;
use engine::clock::SimTime;
use engine::events::EventKind;
use engine::newsroom::Newsroom;
use engine::run::{Run, StopReason, deadline};
use engine::world::World;
use std::sync::atomic::{AtomicBool, Ordering};

/// Chain head after the 10-tick, 1-event-per-tick scaffold run of the
/// standard fixture at seed 42. Changes only when the state, the tick step
/// or the scaffold events change: review the diff, then update.
const GOLDEN_CHAIN_SEED_42_10_TICKS_1_EVENT: &str =
    "432540067f8f300e91f866f57d08f4d4b556e8ab47c919ba8985d6e631816173";

fn newsroom() -> Newsroom {
    Newsroom::load(&templates_dir()).unwrap()
}

fn world(seed: u64, dir: &std::path::Path, events_per_tick: u32, days: u32) -> World {
    let mut cfg = config(seed, dir);
    cfg.scaffold.events_per_tick = events_per_tick;
    cfg.run.days = days;
    World::initialize(standard_baseline(dir), &cfg).unwrap()
}

#[test]
fn the_deadline_is_the_close_whole_calendar_days_after_day_0() {
    let day0 = date("2026-12-09");
    // A year from the 2026-12-09 close is the 2027-12-09 close (EST: 21:00 UTC).
    assert_eq!(
        deadline(day0, 365),
        SimTime::from_et(date("2027-12-09"), 16, 0)
    );
    assert_eq!(
        deadline(day0, 365),
        SimTime::from_utc(date("2027-12-09"), 21, 0)
    );
    // In summer the close is 20:00 UTC (EDT), still a whole UTC hour.
    assert_eq!(
        deadline(day0, 200),
        SimTime::from_utc(date("2027-06-27"), 20, 0)
    );
    // Ten years, leap days included.
    assert_eq!(
        deadline(day0, 3653),
        SimTime::from_et(date("2036-12-09"), 16, 0)
    );
}

#[test]
fn ten_ticks_emit_one_scaffold_event_each() {
    let dir = tempfile::tempdir().unwrap();
    let newsroom = newsroom();
    let go = |seed| {
        let mut run = Run::start(world(seed, dir.path(), 1, 1), &newsroom, None).unwrap();
        let reports: Vec<_> = (0..10).map(|_| run.tick().unwrap()).collect();
        (run, reports)
    };
    let (run, reports) = go(42);

    for (i, r) in reports.iter().enumerate() {
        assert_eq!(r.record.tick, i as u64 + 1);
        assert_eq!(
            r.emitted.len() + r.skipped.len(),
            1,
            "tick {}: exactly one scaffold event",
            r.record.tick
        );
        let kind = r
            .emitted
            .first()
            .map(|e| e.0)
            .or(r.skipped.first().map(|s| s.0));
        assert_eq!(kind, Some(EventKind::ALL[i % EventKind::ALL.len()]));
        for (_, id) in &r.emitted {
            let event = &run.world().state().events[id.0 as usize];
            assert_eq!(event.occurred_at, r.record.at, "emitted at its tick's time");
        }
    }
    let totals = run.totals();
    assert_eq!(totals.events + totals.skipped, 10);
    assert_eq!(totals.events, run.world().state().events.len());
    assert!(totals.events > 0);

    // Released = due by now; the rest (coverage) lands on later ticks.
    let now = run.world().state().now;
    let due = run
        .world()
        .state()
        .media
        .iter()
        .filter(|m| m.published_at <= now)
        .count();
    assert_eq!(totals.released, due);
    assert_eq!(
        reports.iter().map(|r| r.released).sum::<usize>(),
        totals.released
    );

    // Deterministic: same seed, same chain; another seed differs.
    let (again, _) = go(42);
    assert_eq!(again.chain(), run.chain());
    assert_ne!(go(43).0.chain().head(), run.chain().head());
    assert_eq!(
        run.chain().head().chain_hex(),
        GOLDEN_CHAIN_SEED_42_10_TICKS_1_EVENT
    );
}

#[test]
fn a_run_ends_exactly_at_the_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let newsroom = newsroom();
    let mut run = Run::start(world(42, dir.path(), 0, 1), &newsroom, None).unwrap();
    let mut ticks = 0;
    let reason = run
        .run_until(&AtomicBool::new(false), |_| ticks += 1)
        .unwrap();
    assert_eq!(reason, StopReason::Deadline);
    assert_eq!(ticks, 24, "one day = 24 hourly ticks");
    assert_eq!(run.world().state().now, run.deadline());
    assert_eq!(run.chain().head().tick, 24);
    // Already at the deadline: nothing more happens.
    assert_eq!(
        run.run_until(&AtomicBool::new(false), |_| panic!("no tick"))
            .unwrap(),
        StopReason::Deadline
    );
}

#[test]
fn a_stop_ends_the_run_between_ticks() {
    let dir = tempfile::tempdir().unwrap();
    let newsroom = newsroom();

    let mut run = Run::start(world(42, dir.path(), 1, 30), &newsroom, None).unwrap();
    let stopped = AtomicBool::new(true);
    assert_eq!(
        run.run_until(&stopped, |_| panic!("no tick")).unwrap(),
        StopReason::Stopped
    );
    assert_eq!(run.chain().head().tick, 0);

    // A stop raised during tick 3 takes effect once tick 3 is complete.
    let stop = AtomicBool::new(false);
    let reason = run
        .run_until(&stop, |r| {
            if r.record.tick == 3 {
                stop.store(true, Ordering::SeqCst);
            }
        })
        .unwrap();
    assert_eq!(reason, StopReason::Stopped);
    let head = run.chain().head();
    assert_eq!(head.tick, 3);
    assert_eq!(head.state_sha256, run.world().fingerprint().unwrap());
    assert_eq!(run.totals().events + run.totals().skipped, 3);
}
