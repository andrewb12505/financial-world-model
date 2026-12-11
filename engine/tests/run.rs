//! The run loop with the event scheduler: earnings on each company's own
//! schedule, random kinds at their configured rates, a deadline counted in
//! calendar days, a stop flag honoured between ticks, and released pages'
//! HTML dropped from memory.

mod common;

use common::*;
use engine::clock::{SimTime, TradingCalendar, TradingDay};
use engine::events::{EventKind, EventTarget, Tier};
use engine::newsroom::{Newsroom, QUARTER_SESSIONS};
use engine::run::{Run, StopReason, TickReport, deadline};
use engine::schedule::{self, NOTICE_HOUR, RANDOM_KINDS, earnings_habit, hour_weights};
use engine::world::World;
use std::collections::BTreeMap;
use std::sync::OnceLock;
use std::sync::atomic::{AtomicBool, Ordering};

/// Chain head after 30 days of the standard fixture at seed 42 with the
/// default event cadence. Changes only when the state, the tick step, the
/// scheduler or an event generator changes: review the diff, then update.
const GOLDEN_CHAIN_SEED_42_30_DAYS: &str =
    "0c4da0f45425e63dab4572d69cb52e4541cd48d4d230f40c2477ac4edae3448a";

fn newsroom() -> &'static Newsroom {
    static N: OnceLock<Newsroom> = OnceLock::new();
    N.get_or_init(|| Newsroom::load(&templates_dir()).unwrap())
}

fn world(seed: u64, dir: &std::path::Path, days: u32) -> World {
    let mut cfg = config(seed, dir);
    cfg.run.days = days;
    World::initialize(standard_baseline(dir), &cfg).unwrap()
}

/// What the tests keep of a tick report (skip reasons do not clone).
#[derive(Clone)]
struct Tick {
    at: SimTime,
    emitted: Vec<engine::run::Emitted>,
    skipped: usize,
}

fn keep(r: &TickReport) -> Tick {
    Tick {
        at: r.record.at,
        emitted: r.emitted.clone(),
        skipped: r.skipped.len(),
    }
}

/// Run to the deadline, keeping every tick.
fn run_all(seed: u64, dir: &std::path::Path, days: u32) -> (Run<'static>, Vec<Tick>) {
    let mut run = Run::start(world(seed, dir, days), newsroom(), None).unwrap();
    let mut ticks = vec![];
    let reason = run
        .run_until(&AtomicBool::new(false), |r| ticks.push(keep(r)))
        .unwrap();
    assert_eq!(reason, StopReason::Deadline);
    (run, ticks)
}

/// One shared 250-day run of the fixture at seed 42 (the expensive part).
fn long_run() -> &'static (Run<'static>, Vec<Tick>) {
    static Y: OnceLock<(Run<'static>, Vec<Tick>)> = OnceLock::new();
    Y.get_or_init(|| {
        let dir = tempfile::tempdir().unwrap();
        run_all(42, dir.path(), 250)
    })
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
fn every_company_reports_on_its_own_schedule_after_announcing_it() {
    let (run, ticks) = long_run();
    assert!(ticks.iter().all(|t| t.skipped == 0), "no due event skipped");
    let w = run.world();
    let s = w.state();
    let calendar = TradingCalendar::new(w.day0());
    let day0_close = SimTime::from_et(w.day0(), 16, 0);
    let public: Vec<_> = s
        .corps
        .iter()
        .filter(|c| c.next_earnings_day.is_some())
        .collect();
    assert!(!public.is_empty());
    for c in public {
        let habit = earnings_habit(w, c.corp_id);
        let ours = |kind| -> Vec<_> {
            s.events
                .iter()
                .filter(|e| e.kind == kind && e.target == EventTarget::Corp(c.corp_id))
                .collect()
        };
        let reports = ours(EventKind::EarningsReport);
        let notices = ours(EventKind::EarningsNotice);
        assert!(reports.len() >= 2, "{}: {} reports", c.name, reports.len());
        // Every report was announced; the next one may be too.
        assert!(
            (reports.len()..=reports.len() + 1).contains(&notices.len()),
            "{}: {} notices for {} reports",
            c.name,
            notices.len(),
            reports.len()
        );
        let mut sessions = vec![];
        for (i, r) in reports.iter().enumerate() {
            // At the company's own hour, on a session day.
            assert_eq!(
                r.occurred_at.et_hm(),
                (habit.report_hour(), 0),
                "{}",
                r.name
            );
            let date = r.occurred_at.et_date();
            assert!(TradingCalendar::is_session(date));
            let n = (0..400u64)
                .find(|&n| calendar.date_of(TradingDay(n)) == date)
                .unwrap();
            sessions.push(n);
            // Announced before it came out, `notice_lead` sessions ahead
            // (or at day 0's close for the backlog).
            let notice = notices[i];
            assert!(notice.occurred_at < r.occurred_at);
            let notice_date = notice.occurred_at.et_date();
            if notice.occurred_at == day0_close {
                assert!(n <= habit.notice_lead, "{}", notice.name);
            } else {
                assert_eq!(notice.occurred_at.et_hm(), (NOTICE_HOUR, 0));
                assert_eq!(
                    notice_date,
                    calendar.date_of(TradingDay(n - habit.notice_lead))
                );
            }
        }
        // Exactly one quarter of sessions apart.
        for pair in sessions.windows(2) {
            assert_eq!(pair[1] - pair[0], QUARTER_SESSIONS, "{}", c.name);
        }
        assert!(notices.iter().all(|n| n.tier == Tier::Routine));
    }
}

#[test]
fn the_backlog_announces_reports_due_within_their_notice_lead() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(42, dir.path(), 1);
    let expected = schedule::backlog(&w).len();
    let run = Run::start(w, newsroom(), None).unwrap();
    assert_eq!(run.totals().backlog, expected);
    let day0_close = SimTime::from_et(run.world().day0(), 16, 0);
    for e in &run.world().state().events {
        assert_eq!(e.kind, EventKind::EarningsNotice);
        assert_eq!(e.occurred_at, day0_close);
    }
    // Nothing left to announce from before day 0.
    assert!(schedule::backlog(run.world()).is_empty());
    assert_eq!(run.chain().head().tick, 0);
}

#[test]
fn random_kinds_fire_at_their_rates_and_hours() {
    let (run, ticks) = long_run();
    let w = run.world();
    let params = &w.config().events;
    let mut counts: BTreeMap<EventKind, usize> = BTreeMap::new();
    for t in ticks {
        for e in &t.emitted {
            *counts.entry(e.kind).or_default() += 1;
            if RANDOM_KINDS.contains(&e.kind) {
                let (h, _) = t.at.et_hm();
                assert!(
                    hour_weights(e.kind)[usize::from(h)] > 0.0,
                    "{:?} at {h}:00 ET",
                    e.kind
                );
            }
        }
    }
    // Expected count: the per-day rate over session days, scaled on others.
    let (mut session_days, mut off_days) = (0.0, 0.0);
    let mut d = w.day0();
    while d < w.state().now.et_date() {
        d = d.add_days(1);
        if TradingCalendar::is_session(d) {
            session_days += 1.0;
        } else {
            off_days += 1.0;
        }
    }
    for kind in RANDOM_KINDS {
        let r = params.rate(kind).unwrap();
        let expected = r.per_day * (session_days + r.off_day_factor * off_days);
        let got = counts.get(&kind).copied().unwrap_or(0) as f64;
        // Within four standard deviations of a Poisson count (and loose
        // for the rare kinds).
        let tolerance = (4.0 * expected.sqrt()).max(4.0);
        assert!(
            (got - expected).abs() <= tolerance,
            "{kind:?}: {got} vs {expected:.1}"
        );
    }
}

#[test]
fn ten_session_spans_are_rarely_quiet_for_any_company() {
    let (run, _) = long_run();
    let w = run.world();
    let s = w.state();
    let calendar = TradingCalendar::new(w.day0());
    let sessions: Vec<_> = (1..170u64)
        .map(|n| calendar.date_of(TradingDay(n)))
        .collect();
    // What a holder of one company would care about: its own results, its
    // sector's demand, contracts it wins, polls and tax law.
    for c in s.corps.iter().filter(|c| c.next_earnings_day.is_some()) {
        let relevant: Vec<_> = s
            .events
            .iter()
            .filter(|e| e.kind != EventKind::EarningsNotice)
            .filter(|e| match e.target {
                EventTarget::Corp(id) => id == c.corp_id,
                EventTarget::Sector(id) => id == c.sector_id,
                EventTarget::Market => true,
            })
            .map(|e| e.occurred_at.et_date())
            .collect();
        let total = sessions.windows(10).len();
        let quiet = sessions
            .windows(10)
            .filter(|win| !relevant.iter().any(|d| (win[0]..=win[9]).contains(d)))
            .count();
        assert!(
            (quiet as f64) < 0.05 * total as f64,
            "{}: {quiet} of {total} ten-session spans were quiet",
            c.name
        );
    }
}

#[test]
fn released_pages_drop_their_html_but_keep_their_hash() {
    let (run, _) = long_run();
    let w = run.world();
    let now = w.state().now;
    let mut released = 0;
    for m in &w.state().media {
        assert_eq!(m.html_sha256.len(), 64);
        if m.published_at <= now {
            assert!(m.html.is_none(), "released page still held");
            released += 1;
        }
    }
    assert!(released > 0);
    assert_eq!(run.totals().released, released);
    assert!(engine::public::documents(w, now).is_empty());
}

#[test]
fn releasing_html_leaves_the_fingerprint_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(42, dir.path(), 1);
    let at = w.state().now;
    newsroom().emit(&mut w, EventKind::PollRelease, at).unwrap();
    let before = w.fingerprint().unwrap();
    assert!(w.release_html(at) > 0);
    assert_eq!(w.fingerprint().unwrap(), before);
    // The cached log digests match a world fingerprinted only once.
    let mut fresh = world(42, dir.path(), 1);
    newsroom()
        .emit(&mut fresh, EventKind::PollRelease, at)
        .unwrap();
    assert_eq!(fresh.fingerprint().unwrap(), before);
}

#[test]
fn a_run_is_deterministic() {
    let dir = tempfile::tempdir().unwrap();
    let (a, _) = run_all(42, dir.path(), 30);
    let (b, _) = run_all(42, dir.path(), 30);
    assert_eq!(a.chain(), b.chain());
    let (c, _) = run_all(43, dir.path(), 30);
    assert_ne!(c.chain().head(), a.chain().head());
    assert_eq!(a.chain().head().chain_hex(), GOLDEN_CHAIN_SEED_42_30_DAYS);
}

#[test]
fn a_run_ends_exactly_at_the_deadline() {
    let dir = tempfile::tempdir().unwrap();
    let mut run = Run::start(world(42, dir.path(), 1), newsroom(), None).unwrap();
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
    let mut run = Run::start(world(42, dir.path(), 30), newsroom(), None).unwrap();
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
}
