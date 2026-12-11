//! Ticks: the clock advances an hour per tick, the rest of the state is
//! carried forward unchanged, and the tick chain is deterministic and
//! verifiable.

mod common;

use common::*;
use engine::public::documents;
use engine::tick::{TickChain, link, to_hex};
use engine::world::World;

/// Chain head after 24 ticks of the standard fixture at seed 42. Changes
/// only when the state, its encoding, or the tick step changes: review the
/// diff, then update.
const GOLDEN_CHAIN_SEED_42_24_TICKS: &str =
    "6c2a0aba0ae875107a059f65be368f7ba5eda7b6ec17cab4eedc65bd1572b894";

fn world(seed: u64, dir: &std::path::Path) -> World {
    World::initialize(standard_baseline(dir), &config(seed, dir)).unwrap()
}

#[test]
fn a_tick_copies_the_state_forward_one_hour() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(42, dir.path());
    for _ in 0..30 {
        let mut expected = w.state().clone();
        expected.now = expected.now.add_minutes(60);
        w.advance_tick();
        assert_eq!(w.state(), &expected);
        assert_eq!(w.state().now.utc_hm().1, 0, "ticks land on the hour");
    }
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
        // The clock alone moves the fingerprint of a copied-forward state.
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
