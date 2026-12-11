//! The scheduler's parts: hour profiles, the Poisson draw, the session
//! mapping, config validation, earnings tiers and the earnings notice page.

mod common;

use common::*;
use engine::clock::{SimTime, TradingCalendar, TradingDay};
use engine::events::{EventKind, MediaChannel, Tier};
use engine::newsroom::Newsroom;
use engine::rng::{MasterSeed, SeedTree, StreamDomain};
use engine::schedule::{
    EventParams, RANDOM_KINDS, earnings_habit, hour_weights, notice_day, poisson, session_today,
};
use engine::world::World;

fn world(dir: &std::path::Path) -> World {
    World::initialize(standard_baseline(dir), &config(42, dir)).unwrap()
}

#[test]
fn hour_profiles_sum_to_one_and_scheduled_kinds_have_none() {
    for kind in EventKind::ALL {
        let total: f64 = hour_weights(kind).iter().sum();
        if RANDOM_KINDS.contains(&kind) {
            assert!((total - 1.0).abs() < 1e-12, "{kind:?}: {total}");
        } else {
            assert_eq!(total, 0.0, "{kind:?} is scheduled, not random");
        }
    }
}

#[test]
fn the_poisson_draw_has_the_right_mean() {
    let seeds = SeedTree::new(MasterSeed(7));
    for lambda in [0.01, 0.1, 0.5, 2.0] {
        let n = 20_000u32;
        let sum: u64 = (0..n)
            .map(|i| {
                u64::from(poisson(
                    &mut seeds.stream(StreamDomain::EventSchedule, i),
                    lambda,
                ))
            })
            .sum();
        let mean = sum as f64 / f64::from(n);
        // Standard error of the mean is sqrt(lambda / n).
        let se = (lambda / f64::from(n)).sqrt();
        assert!((mean - lambda).abs() < 5.0 * se, "λ={lambda}: mean {mean}");
    }
}

#[test]
fn notices_go_out_lead_sessions_ahead_or_in_the_backlog() {
    assert_eq!(notice_day(TradingDay(40), 15), TradingDay(25));
    assert_eq!(notice_day(TradingDay(15), 15), TradingDay(0), "backlog");
    assert_eq!(notice_day(TradingDay(3), 15), TradingDay(0), "backlog");
}

#[test]
fn today_maps_to_the_session_under_way() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(dir.path());
    let day1 = date("2026-12-10");
    // Day 0's close itself is after the close of session 0.
    assert_eq!(session_today(&w), Some(TradingDay(0)));
    let mut seen = vec![];
    while w.state().now < SimTime::from_et(date("2026-12-14"), 18, 0) {
        w.advance_tick();
        let (h, _) = w.state().now.et_hm();
        seen.push((w.state().now.et_date(), h, session_today(&w)));
    }
    let at = |d: &str, h: u8| {
        seen.iter()
            .find(|(date_, hour, _)| *date_ == date(d) && *hour == h)
            .unwrap()
            .2
    };
    assert_eq!(at("2026-12-10", 7), Some(TradingDay(1)));
    assert_eq!(at("2026-12-10", 17), Some(TradingDay(1)), "after the close");
    assert_eq!(at("2026-12-11", 7), Some(TradingDay(2)));
    assert_eq!(at("2026-12-12", 12), None, "Saturday");
    assert_eq!(at("2026-12-14", 7), Some(TradingDay(3)), "Monday");
    assert_eq!(TradingCalendar::new(w.day0()).date_of(TradingDay(1)), day1);
}

#[test]
fn config_validation_rejects_bad_cadence() {
    let ok = EventParams::default();
    assert!(ok.validate().is_ok());
    let mut p = ok.clone();
    p.poll_release.off_day_factor = 1.5;
    assert!(p.validate().is_err());
    let mut p = ok.clone();
    p.contract_award.per_day = f64::NAN;
    assert!(p.validate().is_err());
    let mut p = ok.clone();
    p.earnings.notice_sessions_min = 0;
    assert!(p.validate().is_err());
    let mut p = ok.clone();
    p.earnings.notice_sessions_max = 63;
    assert!(
        p.validate().is_err(),
        "a notice lead must stay inside a quarter"
    );
    let mut p = ok;
    p.earnings.major_fraction = 0.5;
    p.earnings.notable_fraction = 0.1;
    assert!(p.validate().is_err());
}

#[test]
fn a_notice_states_the_scheduled_date_and_timing() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(dir.path());
    let n = Newsroom::load(&templates_dir()).unwrap();
    let corp = w
        .state()
        .corps
        .iter()
        .find(|c| c.next_earnings_day.is_some())
        .unwrap()
        .clone();
    let due = corp.next_earnings_day.unwrap();
    let date = w.calendar().date_of(due);
    let habit = earnings_habit(&w, corp.corp_id);
    let at = w.state().now;
    let id = n
        .emit_for(&mut w, EventKind::EarningsNotice, at, Some(corp.corp_id))
        .unwrap();
    let s = w.state();
    let e = &s.events[id.0 as usize];
    assert_eq!(e.tier, Tier::Routine);
    assert!(s.corps[corp.corp_id.0 as usize].earnings_announced);
    // One page: the company's own press release, no journalism.
    let pages: Vec<_> = s.media.iter().filter(|m| m.event_id == id).collect();
    assert_eq!(pages.len(), 1);
    let page = pages[0];
    assert_eq!(page.channel, MediaChannel::CorporatePR);
    assert!(page.url.starts_with("https://investors."), "{}", page.url);
    let text = page.page();
    let when = format!("{}, {}", date.weekday().name(), date.long());
    assert!(text.contains(&when), "{when} missing");
    let timing = if habit.premarket {
        "before the market opens"
    } else {
        "after the market closes"
    };
    assert!(text.contains(timing), "{timing} missing");
    assert!(page.title.contains("to Report"), "{}", page.title);
}

#[test]
fn the_largest_companies_draw_the_most_coverage() {
    let dir = tempfile::tempdir().unwrap();
    let mut w = world(dir.path());
    let n = Newsroom::load(&templates_dir()).unwrap();
    // Every listed company reports once; the largest is Major.
    let mut by_size: Vec<_> = w
        .state()
        .corps
        .iter()
        .filter(|c| c.next_earnings_day.is_some())
        .map(|c| (c.net_worth, c.corp_id))
        .collect();
    by_size.sort_by(|a, b| b.0.total_cmp(&a.0));
    let at = w.state().now;
    let mut tiers = vec![];
    for (_, corp) in &by_size {
        let id = n
            .emit_for(&mut w, EventKind::EarningsReport, at, Some(*corp))
            .unwrap();
        tiers.push(w.state().events[id.0 as usize].tier);
    }
    assert_eq!(tiers[0], Tier::Major, "{tiers:?}");
    assert!(tiers.windows(2).all(|p| p[0] >= p[1]), "{tiers:?}");
    // Routine results publish their primary sources only.
    for e in &w.state().events {
        let news = w
            .state()
            .media
            .iter()
            .filter(|m| m.event_id == e.event_id && m.channel == MediaChannel::WireJournalism)
            .count();
        let (lo, hi) = e.tier.outlets();
        assert!((lo..=hi).contains(&news), "{:?}: {news}", e.tier);
    }
}
