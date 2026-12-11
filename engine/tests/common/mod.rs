//! Shared test fixtures: synthetic baseline Parquet files in the exact
//! `config/baseline/v1` source schema (nullable UTF-8 strings, `$`-prefixed prices,
//! Europe/Warsaw bar-end timestamps), small enough for debug-mode tests.
#![allow(dead_code)]

use engine::baseline::Baseline;
use engine::clock::{Date, TradingCalendar};
use engine::config::WorldConfig;
use engine::rng::MasterSeed;
use parquet::basic::{Compression, ZstdLevel};
use parquet::data_type::{ByteArray, ByteArrayType, DoubleType, Int64Type};
use parquet::file::properties::WriterProperties;
use parquet::file::writer::SerializedFileWriter;
use parquet::schema::parser::parse_message_type;
use std::path::{Path, PathBuf};
use std::sync::Arc;

const SCHEMA: &str = "message schema {
    optional binary ticker (STRING);
    optional binary datetime (STRING);
    optional binary open (STRING);
    optional binary high (STRING);
    optional binary low (STRING);
    optional binary close (STRING);
    optional double volume;
    optional int64 open_interest;
}";

/// One source row, as text exactly as it would appear in the file.
#[derive(Clone, Debug)]
pub struct Row {
    pub ticker: String,
    pub datetime: String,
    pub open: String,
    pub high: String,
    pub low: String,
    pub close: String,
    pub volume: f64,
    pub open_interest: i64,
}

/// Write `rows` to `path` as a single-row-group ZSTD Parquet file.
pub fn write_parquet(path: &Path, rows: &[Row]) {
    let schema = Arc::new(parse_message_type(SCHEMA).unwrap());
    let props = Arc::new(
        WriterProperties::builder()
            .set_compression(Compression::ZSTD(ZstdLevel::default()))
            .build(),
    );
    let file = std::fs::File::create(path).unwrap();
    let mut writer = SerializedFileWriter::new(file, schema, props).unwrap();
    let mut rg = writer.next_row_group().unwrap();
    let defs = vec![1i16; rows.len()];
    let strings: [Vec<ByteArray>; 6] = [
        rows.iter().map(|r| r.ticker.as_str().into()).collect(),
        rows.iter().map(|r| r.datetime.as_str().into()).collect(),
        rows.iter().map(|r| r.open.as_str().into()).collect(),
        rows.iter().map(|r| r.high.as_str().into()).collect(),
        rows.iter().map(|r| r.low.as_str().into()).collect(),
        rows.iter().map(|r| r.close.as_str().into()).collect(),
    ];
    let volumes: Vec<f64> = rows.iter().map(|r| r.volume).collect();
    let ois: Vec<i64> = rows.iter().map(|r| r.open_interest).collect();
    let mut idx = 0;
    while let Some(mut col) = rg.next_column().unwrap() {
        match idx {
            0..=5 => {
                col.typed::<ByteArrayType>()
                    .write_batch(&strings[idx], Some(&defs), None)
                    .unwrap();
            }
            6 => {
                col.typed::<DoubleType>()
                    .write_batch(&volumes, Some(&defs), None)
                    .unwrap();
            }
            _ => {
                col.typed::<Int64Type>()
                    .write_batch(&ois, Some(&defs), None)
                    .unwrap();
            }
        }
        col.close().unwrap();
        idx += 1;
    }
    rg.close().unwrap();
    writer.close().unwrap();
}

/// Format a price the way the source does.
pub fn px(v: f64) -> String {
    format!("${v}")
}

/// Generate a ticker's rows: 7 Warsaw-time bars (16:00–22:00, i.e. 10:00–16:00
/// EST) per Nasdaq session in `[from, to]`. Only valid while both zones are on
/// standard time (November 2 to late March). `every` keeps one session in
/// `every` (sparse tickers). Prices follow a deterministic zig-zag drift.
pub fn ticker_rows(
    ticker: &str,
    from: Date,
    to: Date,
    start: f64,
    step: f64,
    every: usize,
) -> Vec<Row> {
    let mut rows = vec![];
    let mut d = from;
    let mut price = start;
    let mut session = 0usize;
    while d <= to {
        if TradingCalendar::is_session(d) {
            if session.is_multiple_of(every) {
                for (k, hour) in (16..=22).enumerate() {
                    let wiggle = if k % 2 == 0 { 1.0 } else { -1.0 } * step * 0.25;
                    let open = round4(price);
                    let close = round4(price + step / 7.0 + wiggle);
                    let (lo, hi) = if open < close {
                        (open, close)
                    } else {
                        (close, open)
                    };
                    rows.push(Row {
                        ticker: ticker.into(),
                        datetime: format!("{d} {hour:02}:00:00"),
                        open: px(open),
                        high: px(round4(hi + 0.01)),
                        low: px(round4(lo - 0.01)),
                        close: px(close),
                        volume: 1000.0 + 37.5 * k as f64 + session as f64,
                        open_interest: 0,
                    });
                    price = close;
                }
            }
            session += 1;
        }
        d = d.add_days(1);
    }
    rows
}

fn round4(v: f64) -> f64 {
    (v * 10_000.0).round() / 10_000.0
}

pub fn date(s: &str) -> Date {
    s.parse().unwrap()
}

/// A standard three-ticker fixture across two files:
/// `AAA` and `BBB` trade every session Nov 2 – Dec 9 2026; `CCC` trades one
/// session in five (too sparse to calibrate on its own).
pub fn standard_fixture(dir: &Path) -> Vec<PathBuf> {
    let (from, to) = (date("2026-11-02"), date("2026-12-09"));
    let mut f1 = ticker_rows("AAA.US", from, to, 50.0, 0.12, 1);
    f1.extend(ticker_rows("BBB.US", from, to, 12.5, -0.03, 1));
    let f2 = ticker_rows("CCC.US", from, to, 3.25, 0.01, 5);
    let p1 = dir.join("part1.parquet");
    let p2 = dir.join("part2.parquet");
    write_parquet(&p1, &f1);
    write_parquet(&p2, &f2);
    vec![p1, p2]
}

pub fn standard_baseline(dir: &Path) -> Arc<Baseline> {
    standard_fixture(dir);
    Arc::new(Baseline::load_dir(dir).unwrap())
}

/// [`config`] plus `n` private corporations.
pub fn config_with_private(seed: u64, dir: &Path, n: u32) -> WorldConfig {
    let mut cfg = config(seed, dir);
    cfg.private.count = n;
    cfg
}

/// The repository's current template set (`config/templates/v1`).
pub fn templates_dir() -> std::path::PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../config/templates/v1")
}

pub fn config(seed: u64, dir: &Path) -> WorldConfig {
    WorldConfig {
        config_version: "test".into(),
        seed: MasterSeed(seed),
        baseline_dir: dir.to_path_buf(),
        templates_dir: templates_dir(),
        calibration: Default::default(),
        // Only AAA and BBB have enough history to cluster.
        sectors: engine::sectors::SectorParams {
            count: 2,
            ..Default::default()
        },
        private: Default::default(),
        corporate: Default::default(),
        scaffold: Default::default(),
        run: Default::default(),
        politics: Default::default(),
        government: Default::default(),
    }
}
