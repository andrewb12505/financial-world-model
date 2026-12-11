//! Ticks: the clock advances an hour per tick; off-session the rest of the
//! state is carried forward unchanged, session hours take the scaffold market
//! step; and the tick chain is deterministic and verifiable.

mod common;

use common::*;
use engine::clock::{SESSION_BAR_END_HOURS, SimTime};
use engine::public::documents;
use engine::tick::{TickChain, link, to_hex};
use engine::world::World;

/// Chain head after 24 ticks of the standard fixture at seed 42 (day 0
/// close to day 1 close, so it covers a full scaffold session). Changes only
/// when the state, its encoding, or the tick step changes: review the diff,
/// then update.
const GOLDEN_CHAIN_SEED_42_24_TICKS: &str =
    "3f32f1e80261252eaf9f076b27ffccb4575d08460835b373c37b4c36ac4044ab";

fn world(seed: u64, dir: &std::path::Path) -> World {
    World::initialize(standard_baseline(dir), &config(seed, dir)).unwrap()
}

#[test]
fn off_session_ticks_copy_the_state_forward_one_hour() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(42, dir.path());
    let mut off_session = 0;
    // Three days: nights, a full session, a weekend start.
    for _ in 0..72 {
        let mut expected = w.state().clone();
        expected.now = expected.now.add_minutes(60);
        w.advance_tick();
        assert_eq!(w.state().now.utc_hm().1, 0, "ticks land on the hour");
        if w.state().now.market_slot().is_none() {
            assert_eq!(w.state(), &expected);
            off_session += 1;
        }
    }
    assert!(off_session > 50);
}

#[test]
fn a_session_copies_the_last_baseline_row_with_seeded_volume() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(42, dir.path());
    let day1 = date("2026-12-10");
    // Day 0 close (2026-12-09 16:00 ET) + 24 hours = day 1's close.
    for _ in 0..24 {
        w.advance_tick();
    }
    let close = SimTime::from_et(day1, 16, 0);
    assert_eq!(w.state().now, close);
    assert_eq!(w.state().round, 2, "the first simulated session closed");
    let baseline = w.baseline();
    let mut volumes = vec![];
    for (t, series) in w.state().market.tickers.iter().zip(baseline.series()) {
        let src = series.last_bar().unwrap();
        let ends: Vec<_> = t.session_bars.iter().map(|b| b.bar_end).collect();
        let expected: Vec<_> = SESSION_BAR_END_HOURS
            .iter()
            .map(|&h| SimTime::from_et(day1, h, 0))
            .collect();
        assert_eq!(ends, expected, "{}: one bar per session hour", t.symbol);
        for b in &t.session_bars {
            assert_eq!(
                (b.open, b.high, b.low, b.close),
                (src.open, src.high, src.low, src.close)
            );
            volumes.push(b.volume);
        }
        assert_eq!(t.current_price, src.close);
        assert_eq!((t.last_close, t.last_close_at), (src.close, close));
    }
    assert!(volumes.iter().any(|&v| v > 0));
    let distinct: std::collections::BTreeSet<_> = volumes.iter().collect();
    assert!(
        distinct.len() > volumes.len() / 2,
        "volumes are drawn, not copied"
    );

    // Same seed, same volumes; another seed draws others.
    let mut again = world(42, dir.path());
    let mut other = world(43, dir.path());
    for _ in 0..24 {
        again.advance_tick();
        other.advance_tick();
    }
    assert_eq!(again.state().market, w.state().market);
    assert_ne!(other.state().market.tickers, w.state().market.tickers);

    // The next session's first bar clears the previous session's bars.
    for _ in 0..18 {
        w.advance_tick();
    }
    assert_eq!(w.state().now, SimTime::from_et(date("2026-12-11"), 10, 0));
    assert!(
        w.state()
            .market
            .tickers
            .iter()
            .all(|t| t.session_bars.len() == 1)
    );
}

#[test]
fn the_clock_runs_through_nights_weekends_and_dst() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(42, dir.path());
    let start = w.state().now;
    // Well past a weekend; the UTC clock never skips or repeats an hour.
    for _ in 0..(24 * 9) {
        w.advance_tick();
    }
    assert_eq!(
        w.state().now.utc_minutes() - start.utc_minutes(),
        24 * 9 * 60
    );
}

#[test]
fn the_chain_links_every_tick() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(42, dir.path());
    let mut chain = TickChain::start(&w).unwrap();
    for _ in 0..5 {
        chain.step(&mut w).unwrap();
    }
    let records = chain.records();
    assert_eq!(records.len(), 6);
    assert_eq!(chain.head(), records[5]);
    assert_eq!(records[5].state_sha256, w.fingerprint().unwrap());
    assert_eq!(
        records[0].chain_sha256,
        link(None, &records[0].state_sha256)
    );
    for pair in records.windows(2) {
        let (prev, next) = (pair[0], pair[1]);
        assert_eq!(next.tick, prev.tick + 1);
        assert_eq!(next.at, prev.at.add_minutes(60));
        // Off-session, the clock alone moves the fingerprint.
        assert_ne!(next.state_sha256, prev.state_sha256);
        assert_eq!(
            next.chain_sha256,
            link(Some(&prev.chain_sha256), &next.state_sha256)
        );
    }
}

#[test]
fn same_seed_same_chain_and_golden_head() {
    let dir = tempfile::tempdir().unwrap();
    let run = |seed| {
        let mut w = world(seed, dir.path());
        let mut chain = TickChain::start(&w).unwrap();
        for _ in 0..24 {
            chain.step(&mut w).unwrap();
        }
        chain
    };
    let a = run(42);
    assert_eq!(a, run(42));
    assert_ne!(a.head().chain_sha256, run(43).head().chain_sha256);
    assert_eq!(a.head().chain_hex(), GOLDEN_CHAIN_SEED_42_24_TICKS);
    assert_eq!(a.head().chain_hex(), to_hex(&a.head().chain_sha256));
}

#[test]
fn documents_become_publishable_as_ticks_reach_them() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(42, dir.path());
    let newsroom = engine::newsroom::Newsroom::load(&templates_dir()).unwrap();
    newsroom.emit_starter_rounds(&mut w, 1);
    let total = w.state().media.len();
    assert!(total > 0);
    let mut seen = documents(&w, w.state().now).len();
    assert_eq!(seen, 0, "starter events lie in the future");
    for _ in 0..72 {
        w.advance_tick();
        let now = w.state().now;
        let due = documents(&w, now);
        assert!(due.len() >= seen);
        assert!(due.iter().all(|d| d.published_at <= now));
        seen = due.len();
    }
    assert_eq!(
        seen, total,
        "three days of ticks release every starter document"
    );
}
