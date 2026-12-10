//! Golden determinism suite: same seed + same config + same baseline gives a
//! bit-identical world, and seeds only move the values they should.

mod common;

use common::*;
use engine::baseline::Baseline;
use engine::calibration::CalibrationQuality;
use engine::corp::ListingStatus;
use engine::world::World;
use std::sync::Arc;

#[test]
fn same_seed_same_world() {
    let dir = tempfile::tempdir().unwrap();
    let b = standard_baseline(dir.path());
    let a = World::initialize(b.clone(), &config(42, dir.path())).unwrap();
    // A separately loaded baseline, too: nothing may depend on allocation or
    // load order.
    let b2 = Arc::new(Baseline::load_dir(dir.path()).unwrap());
    let c = World::initialize(b2, &config(42, dir.path())).unwrap();
    assert_eq!(a.state(), c.state());
    assert_eq!(a.fingerprint().unwrap(), c.fingerprint().unwrap());
}

#[test]
fn different_seed_moves_only_drawn_values() {
    let dir = tempfile::tempdir().unwrap();
    let b = standard_baseline(dir.path());
    let a = World::initialize(b.clone(), &config(1, dir.path())).unwrap();
    let c = World::initialize(b, &config(2, dir.path())).unwrap();
    assert_ne!(a.fingerprint().unwrap(), c.fingerprint().unwrap());
    // Baseline-derived market state is seed-independent...
    assert_eq!(a.state().market, c.state().market);
    // ...latent draws are not.
    assert_ne!(
        a.state().corps[0].public_sentiment,
        c.state().corps[0].public_sentiment
    );
}

/// A corporation's draws come from its own addressed sub-stream: removing an
/// unrelated ticker (CCC, in its own file) leaves AAA's and BBB's traits
/// bit-identical.
#[test]
fn corporations_draw_independently() {
    let dir = tempfile::tempdir().unwrap();
    let paths = standard_fixture(dir.path());
    let full = Arc::new(Baseline::load_files(&paths).unwrap());
    let partial = Arc::new(Baseline::load_files(&paths[..1]).unwrap());
    let cfg = config(7, dir.path());
    let a = World::initialize(full, &cfg).unwrap();
    let c = World::initialize(partial, &cfg).unwrap();
    for i in 0..2 {
        let (x, y) = (&a.state().corps[i], &c.state().corps[i]);
        assert_eq!(x.public_sentiment.to_bits(), y.public_sentiment.to_bits());
        assert_eq!(x.party_alignment.to_bits(), y.party_alignment.to_bits());
        assert_eq!(x.operating_margin.to_bits(), y.operating_margin.to_bits());
        assert_eq!(x.spin_propensity.to_bits(), y.spin_propensity.to_bits());
        assert_eq!(x.next_earnings_day, y.next_earnings_day);
    }
}

#[test]
fn every_baseline_ticker_enters_round_one_listed() {
    let dir = tempfile::tempdir().unwrap();
    let b = standard_baseline(dir.path());
    let w = World::initialize(b.clone(), &config(3, dir.path())).unwrap();
    let s = w.state();
    assert_eq!(s.round, 1);
    assert_eq!(s.now.to_string(), "2026-12-09T21:00:00Z"); // 16:00 ET day-0 close
    assert_eq!(s.corps.len(), b.series().len());
    for (i, (corp, series)) in s.corps.iter().zip(b.series()).enumerate() {
        let t = &s.market.tickers[i];
        assert_eq!(corp.corp_id.0 as usize, i);
        assert_eq!(corp.ticker_id, Some(t.ticker_id));
        assert_eq!(&t.symbol, series.symbol());
        assert_eq!(corp.listing_status, ListingStatus::Public);
        assert!(t.is_tradable);
        // Day-0 price is the final real close, bit for bit.
        let last = series.last_bar().unwrap();
        assert_eq!(t.last_close.to_bits(), last.close.to_bits());
        assert_eq!(t.current_price.to_bits(), last.close.to_bits());
        assert_eq!(t.last_close_at, last.bar_end());
    }
    // Market shares sum to 1 within each sector; demand sums to the total.
    for sector in &s.sectors {
        let shares: f64 = s
            .corps
            .iter()
            .filter(|c| c.sector_id == sector.sector_id)
            .map(|c| c.market_share)
            .sum();
        assert!(
            shares == 0.0 || (shares - 1.0).abs() < 1e-12,
            "{}",
            sector.name
        );
    }
    let demand: f64 = s.sectors.iter().map(|x| x.quarterly_demand).sum();
    assert!((demand - 6.0e12).abs() < 1.0);
    // CCC is too sparse to calibrate on its own.
    assert!(matches!(
        s.market.tickers[2].calibration,
        CalibrationQuality::Fallback { .. }
    ));
    assert!(matches!(
        s.market.tickers[0].calibration,
        CalibrationQuality::Calibrated { .. }
    ));
}

/// The pinned reference fingerprint of the standard fixture at seed 42.
/// A change here means every world built from a seed has changed: update it
/// only for a deliberate, reviewed change to initialization or the RNG.
/// Sectors: the configured count, distinct seeded names, every corporation
/// in a valid sector; the names (not the clustering) change with the seed.
#[test]
fn sectors_are_assigned_and_named_from_the_seed() {
    let dir = tempfile::tempdir().unwrap();
    let b = standard_baseline(dir.path());
    let a = World::initialize(b.clone(), &config(5, dir.path())).unwrap();
    let s = a.state();
    assert_eq!(s.sectors.len(), 2);
    assert_ne!(s.sectors[0].name, s.sectors[1].name);
    assert!(
        s.corps
            .iter()
            .all(|c| usize::from(c.sector_id.0) < s.sectors.len())
    );
    // AAA and BBB cluster; CCC is too sparse and draws at random.
    assert_eq!(a.sector_report().clustered, 2);
    assert_eq!(a.sector_report().random, 1);
    let names = |w: &World| {
        w.state()
            .sectors
            .iter()
            .map(|x| x.name.clone())
            .collect::<Vec<_>>()
    };
    let other = (6..40)
        .map(|seed| World::initialize(b.clone(), &config(seed, dir.path())).unwrap())
        .any(|w| names(&w) != names(&a));
    assert!(other, "sector names never vary with the seed");
}

/// Private corporations: hidden, unlisted, non-reporting, competing for the
/// same sector demand, and sized within the public market's observed range.
#[test]
fn private_corporations_are_grounded_and_hidden() {
    let dir = tempfile::tempdir().unwrap();
    let b = standard_baseline(dir.path());
    let w = World::initialize(b.clone(), &config_with_private(9, dir.path(), 40)).unwrap();
    let s = w.state();
    let n_public = b.series().len();
    assert_eq!(s.corps.len(), n_public + 40);

    let mut names = std::collections::BTreeSet::new();
    for (i, c) in s.corps.iter().enumerate() {
        assert_eq!(c.corp_id.0 as usize, i);
        assert!(names.insert(c.name.clone()), "duplicate name {}", c.name);
        if i < n_public {
            assert_eq!(c.listing_status, ListingStatus::Public);
            assert!(c.next_earnings_day.is_some() && c.last_filing.is_some());
            continue;
        }
        assert_eq!(c.listing_status, ListingStatus::Private);
        assert!(c.ticker_id.is_none() && c.last_filing.is_none() && c.next_earnings_day.is_none());
        assert!((-1.0..=1.0).contains(&c.public_sentiment));
        // Bounded by the public market of its sector.
        let peers: Vec<f64> = s.corps[..n_public]
            .iter()
            .filter(|p| p.sector_id == c.sector_id && p.net_worth > 0.0)
            .map(|p| p.net_worth)
            .collect();
        let lo = peers.iter().copied().fold(f64::INFINITY, f64::min);
        let hi = peers.iter().copied().fold(0.0, f64::max);
        assert!(
            c.net_worth >= lo && c.net_worth <= hi,
            "{} {} not in [{lo}, {hi}]",
            c.name,
            c.net_worth
        );
        assert!(c.market_share > 0.0 && c.quarterly_revenue > 0.0);
    }

    // Public and private compete for one demand pool per sector.
    for sector in &s.sectors {
        let members: Vec<_> = s
            .corps
            .iter()
            .filter(|c| c.sector_id == sector.sector_id)
            .collect();
        let shares: f64 = members.iter().map(|c| c.market_share).sum();
        assert!((shares - 1.0).abs() < 1e-12, "{}", sector.name);
        let revenue: f64 = members.iter().map(|c| c.quarterly_revenue).sum();
        assert!((revenue - sector.quarterly_demand).abs() <= 1e-6 * sector.quarterly_demand);
    }

    // Private firms take share that public firms would otherwise hold.
    let without = World::initialize(b, &config(9, dir.path())).unwrap();
    let public_revenue = |w: &World| -> f64 {
        w.state()
            .corps
            .iter()
            .filter(|c| c.ticker_id.is_some())
            .map(|c| c.quarterly_revenue)
            .sum()
    };
    assert!(public_revenue(&w) < public_revenue(&without));
}

/// A private firm's traits come from its own sub-stream: adding more private
/// firms does not change the earlier ones.
#[test]
fn private_corporations_draw_independently() {
    let dir = tempfile::tempdir().unwrap();
    let b = standard_baseline(dir.path());
    let few = World::initialize(b.clone(), &config_with_private(4, dir.path(), 5)).unwrap();
    let many = World::initialize(b, &config_with_private(4, dir.path(), 30)).unwrap();
    let n = few.state().market.tickers.len();
    for i in n..n + 5 {
        let (x, y) = (&few.state().corps[i], &many.state().corps[i]);
        assert_eq!(x.sector_id, y.sector_id);
        assert_eq!(x.net_worth.to_bits(), y.net_worth.to_bits());
        assert_eq!(x.public_sentiment.to_bits(), y.public_sentiment.to_bits());
        assert_eq!(x.party_alignment.to_bits(), y.party_alignment.to_bits());
        assert_eq!(x.name, y.name);
    }
}

#[test]
fn golden_fingerprint() {
    let dir = tempfile::tempdir().unwrap();
    let b = standard_baseline(dir.path());
    let w = World::initialize(b, &config(42, dir.path())).unwrap();
    assert_eq!(w.fingerprint_hex().unwrap(), GOLDEN_SEED_42);
}

const GOLDEN_SEED_42: &str = "b79d725a02489f77c5ad7e834f53fa5fe758ab5b971022cf6fbf1a83d69cec25";

/// One of each starter event, on the hour, from day-0 close.
fn with_starter_events(seed: u64, dir: &std::path::Path) -> World {
    use engine::events::EventKind;
    let mut w =
        World::initialize(standard_baseline(dir), &config_with_private(seed, dir, 8)).unwrap();
    let gov = &mut w.state_mut().gov;
    gov.gov_workload = gov.gov_headcount + 10_000;
    let n = engine::newsroom::Newsroom::load(&templates_dir()).unwrap();
    let t0 = w.state().now;
    for (i, kind) in EventKind::ALL.into_iter().enumerate() {
        n.emit(&mut w, kind, t0.add_minutes(60 * (i as i64 + 1)))
            .unwrap();
    }
    w
}

/// Same seed, same stories, byte for byte; another seed, other stories.
#[test]
fn starter_events_are_deterministic() {
    let (d1, d2) = (tempfile::tempdir().unwrap(), tempfile::tempdir().unwrap());
    let a = with_starter_events(42, d1.path());
    let b = with_starter_events(42, d2.path());
    assert_eq!(a.state().events, b.state().events);
    assert_eq!(a.state().media, b.state().media);
    let c = with_starter_events(43, d1.path());
    let differ = a
        .state()
        .media
        .iter()
        .zip(&c.state().media)
        .filter(|(x, y)| x.html != y.html)
        .count();
    let n = a.state().media.len().min(c.state().media.len());
    assert!(
        differ * 2 >= n,
        "only {differ} of {n} pages differ across seeds"
    );
}

/// Covers the rendered pages, so it moves with any template edit as well
/// as with the event logic: re-pin deliberately.
#[test]
fn golden_events_fingerprint() {
    let dir = tempfile::tempdir().unwrap();
    let w = with_starter_events(42, dir.path());
    assert_eq!(w.fingerprint_hex().unwrap(), GOLDEN_EVENTS_SEED_42);
}

const GOLDEN_EVENTS_SEED_42: &str =
    "f12b403d242f4585427abd6889371a5499a660cab3e4f5727ecfe33bfcfe8f79";
