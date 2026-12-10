//! Baseline ingest: schema validation, `.US` stripping, and "parsed, never
//! altered" fidelity.

mod common;

use common::*;
use engine::baseline::{Baseline, BaselineError};
use engine::ids::Symbol;

#[test]
fn symbols_are_stripped_sorted_and_round_trip() {
    let dir = tempfile::tempdir().unwrap();
    let b = standard_baseline(dir.path());
    let symbols: Vec<&str> = b.series().iter().map(|s| s.symbol().as_str()).collect();
    assert_eq!(symbols, ["AAA", "BBB", "CCC"]);
    assert_eq!(b.series()[0].source_ticker(), "AAA.US");
    assert!(b.get(&Symbol::new("BBB").unwrap()).is_some());
    assert_eq!(b.last_session_date(), Some(date("2026-12-09")));
}

/// Every parsed value reproduces its source text exactly: parsing is the
/// only transformation.
#[test]
fn parsed_values_match_the_source_exactly() {
    let dir = tempfile::tempdir().unwrap();
    let rows = ticker_rows(
        "AAA.US",
        date("2026-11-02"),
        date("2026-12-09"),
        24.619,
        0.0731,
        1,
    );
    write_parquet(&dir.path().join("a.parquet"), &rows);
    let b = Baseline::load_dir(dir.path()).unwrap();
    let series = &b.series()[0];
    assert_eq!(series.len(), rows.len());
    assert_eq!(b.rows(), rows.len() as u64);
    for (bar, row) in series.bars().zip(&rows) {
        assert_eq!(bar.source_datetime.to_string(), row.datetime);
        assert_eq!(px(bar.open), row.open);
        assert_eq!(px(bar.high), row.high);
        assert_eq!(px(bar.low), row.low);
        assert_eq!(px(bar.close), row.close);
        assert_eq!(bar.volume.to_bits(), row.volume.to_bits());
        assert_eq!(bar.open_interest, row.open_interest);
    }
    // Warsaw 16:00 is the 10:00 ET bar (winter): bar ends on the ET grid.
    let first = series.bar(0).unwrap().bar_end();
    assert_eq!(first.et_hm(), (10, 0));
    assert_eq!(first.to_string(), "2026-11-02T15:00:00Z");
}

#[test]
fn loading_is_repeatable() {
    let dir = tempfile::tempdir().unwrap();
    standard_fixture(dir.path());
    assert_eq!(
        Baseline::load_dir(dir.path()).unwrap(),
        Baseline::load_dir(dir.path()).unwrap()
    );
}

fn one_row(f: impl FnOnce(&mut Row)) -> Vec<Row> {
    let mut rows = ticker_rows(
        "AAA.US",
        date("2026-12-07"),
        date("2026-12-07"),
        10.0,
        0.1,
        1,
    );
    f(&mut rows[3]);
    rows
}

fn load_rows(rows: &[Row]) -> Result<Baseline, BaselineError> {
    let dir = tempfile::tempdir().unwrap();
    write_parquet(&dir.path().join("x.parquet"), rows);
    Baseline::load_dir(dir.path())
}

#[test]
fn malformed_values_are_rejected_not_repaired() {
    let cases: Vec<(&str, Vec<Row>)> = vec![
        ("missing suffix", one_row(|r| r.ticker = "AAA".into())),
        ("other market", one_row(|r| r.ticker = "AAA.UK".into())),
        ("no dollar sign", one_row(|r| r.close = "10.5".into())),
        ("garbage price", one_row(|r| r.open = "$1,000".into())),
        (
            "seconds",
            one_row(|r| r.datetime = "2026-12-07 19:00:30".into()),
        ),
        (
            "iso datetime",
            one_row(|r| r.datetime = "2026-12-07T19:00:00".into()),
        ),
        ("nan volume", one_row(|r| r.volume = f64::NAN)),
        ("negative volume", one_row(|r| r.volume = -1.0)),
    ];
    for (name, rows) in cases {
        match load_rows(&rows) {
            Err(BaselineError::Value { row: 3, .. }) => {}
            other => panic!("{name}: expected a row-3 value error, got {other:?}"),
        }
    }
}

#[test]
fn unordered_bars_are_rejected() {
    let mut rows = one_row(|_| {});
    rows.swap(1, 2);
    assert!(matches!(
        load_rows(&rows),
        Err(BaselineError::Unordered { .. })
    ));
}

#[test]
fn a_symbol_may_live_in_only_one_file() {
    let dir = tempfile::tempdir().unwrap();
    let rows = one_row(|_| {});
    write_parquet(&dir.path().join("a.parquet"), &rows);
    write_parquet(&dir.path().join("b.parquet"), &rows);
    assert!(matches!(
        Baseline::load_dir(dir.path()),
        Err(BaselineError::DuplicateSymbol { .. })
    ));
}

#[test]
fn empty_directory_is_an_error() {
    let dir = tempfile::tempdir().unwrap();
    assert!(matches!(
        Baseline::load_dir(dir.path()),
        Err(BaselineError::Empty(_))
    ));
}
