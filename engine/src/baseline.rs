//! The baseline: real hourly market history loaded from `config/baseline/v1/*.parquet`.
//!
//! `config/baseline/v1` is a Nasdaq dump (Stooq hourly bars) through the **2026-12-09
//! close**. That final close is simulation day 0; the simulation's first
//! round is the next session. Most tickers carry history from 2024-08; the
//! schema's calibration ("2026 history") uses the 2026 calendar year by
//! default.
//!
//! This is the engine's baseline schema. Everything in [`crate::market`],
//! [`crate::corp`], [`crate::politics`] and [`crate::events`] builds on it:
//! every baseline ticker becomes a public corporation in the simulation's
//! first round.
//!
//! # Source schema (validated, fail-fast)
//!
//! | column          | parquet type        | content                                   |
//! |-----------------|---------------------|-------------------------------------------|
//! | `ticker`        | BYTE_ARRAY (UTF-8)  | `AAPL.US` — symbol plus `.US` market suffix |
//! | `datetime`      | BYTE_ARRAY (UTF-8)  | `YYYY-MM-DD HH:MM:SS`, Europe/Warsaw wall clock, bar **end** |
//! | `open` `high` `low` `close` | BYTE_ARRAY (UTF-8) | `$`-prefixed decimal, e.g. `$24.619` |
//! | `volume`        | DOUBLE              | share volume (provider-adjusted, may be fractional) |
//! | `open_interest` | INT64               | always 0 for equities                     |
//!
//! # Immutability
//!
//! Parsing is the only transformation: text becomes numbers and timestamps,
//! and the `.US` suffix is stripped from tickers (the one deliberate
//! normalization: it is the same constant on every row, and any ticker
//! without it is rejected rather than guessed at). After that the data is
//! read-only: [`Baseline`] has no mutating API, nothing is re-sorted,
//! deduplicated, winsorized or filled in place. Prices are held as `f64`,
//! which represents every source decimal exactly enough to round-trip (Rust
//! parses to the nearest double, and the sources carry at most 7 decimals).
//! Derived quantities (calibration, ET session dates) are computed *from*
//! the baseline into other structures, never written back.

use crate::clock::{Date, NaiveDateTime, SimTime};
use crate::ids::Symbol;
use parquet::basic::{ConvertedType, LogicalType, Type as PhysicalType};
use parquet::column::reader::ColumnReader;
use parquet::data_type::ByteArray;
use parquet::file::reader::{FileReader, SerializedFileReader};
use std::collections::BTreeMap;
use std::fs::File;
use std::path::{Path, PathBuf};

/// The market suffix every baseline ticker carries and the engine strips.
pub const TICKER_SUFFIX: &str = ".US";

/// Errors from loading the baseline. Each names the file and, where
/// relevant, the row and column, so bad input is fixable without a debugger.
#[derive(Debug, thiserror::Error)]
pub enum BaselineError {
    #[error("baseline I/O error at {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("parquet error in {path}: {source}")]
    Parquet {
        path: PathBuf,
        source: parquet::errors::ParquetError,
    },
    #[error("no .parquet files found in {0}")]
    Empty(PathBuf),
    #[error("{path}: schema mismatch: {detail}")]
    Schema { path: PathBuf, detail: String },
    #[error("{path}: row {row}, column `{column}`: invalid value {value:?}: {reason}")]
    Value {
        path: PathBuf,
        row: u64,
        column: &'static str,
        value: String,
        reason: &'static str,
    },
    #[error("symbol {symbol} appears in both {first} and {second}")]
    DuplicateSymbol {
        symbol: String,
        first: PathBuf,
        second: PathBuf,
    },
    #[error("{symbol}: bar timestamps are not strictly increasing at {at}")]
    Unordered { symbol: String, at: String },
}

/// Expected columns, in file order: name, physical type, UTF-8 string?
const COLUMNS: [(&str, PhysicalType, bool); 8] = [
    ("ticker", PhysicalType::BYTE_ARRAY, true),
    ("datetime", PhysicalType::BYTE_ARRAY, true),
    ("open", PhysicalType::BYTE_ARRAY, true),
    ("high", PhysicalType::BYTE_ARRAY, true),
    ("low", PhysicalType::BYTE_ARRAY, true),
    ("close", PhysicalType::BYTE_ARRAY, true),
    ("volume", PhysicalType::DOUBLE, false),
    ("open_interest", PhysicalType::INT64, false),
];

/// One baseline bar, as parsed. A by-value view into [`BaselineSeries`].
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct BaselineBar {
    /// The `datetime` column exactly as recorded (Warsaw wall clock, bar end).
    pub source_datetime: NaiveDateTime,
    pub open: f64,
    pub high: f64,
    pub low: f64,
    pub close: f64,
    pub volume: f64,
    pub open_interest: i64,
}

impl BaselineBar {
    /// The bar's end as an instant (derived from `source_datetime`).
    pub fn bar_end(&self) -> SimTime {
        SimTime::from_warsaw(self.source_datetime)
    }
}

/// `open_interest`, stored losslessly: the equity baseline is all zeros, so
/// a dense column would be ~100 MB of zeros.
#[derive(Clone, Debug, PartialEq)]
enum OpenInterest {
    AllZero,
    Values(Vec<i64>),
}

/// One ticker's full hourly history, columnar.
#[derive(Clone, Debug, PartialEq)]
pub struct BaselineSeries {
    symbol: Symbol,
    source_file: usize,
    times: Vec<NaiveDateTime>,
    open: Vec<f64>,
    high: Vec<f64>,
    low: Vec<f64>,
    close: Vec<f64>,
    volume: Vec<f64>,
    open_interest: OpenInterest,
}

impl BaselineSeries {
    /// The exchange symbol (source ticker without `.US`).
    pub fn symbol(&self) -> &Symbol {
        &self.symbol
    }

    /// The original ticker as it appears in the source file.
    pub fn source_ticker(&self) -> String {
        format!("{}{TICKER_SUFFIX}", self.symbol)
    }

    pub fn len(&self) -> usize {
        self.times.len()
    }

    pub fn is_empty(&self) -> bool {
        self.times.is_empty()
    }

    /// Bar `i` (0 = oldest), or `None` past the end.
    pub fn bar(&self, i: usize) -> Option<BaselineBar> {
        Some(BaselineBar {
            source_datetime: *self.times.get(i)?,
            open: self.open[i],
            high: self.high[i],
            low: self.low[i],
            close: self.close[i],
            volume: self.volume[i],
            open_interest: match &self.open_interest {
                OpenInterest::AllZero => 0,
                OpenInterest::Values(v) => v[i],
            },
        })
    }

    /// All bars, oldest first.
    pub fn bars(&self) -> impl Iterator<Item = BaselineBar> + '_ {
        (0..self.len()).filter_map(|i| self.bar(i))
    }

    pub fn last_bar(&self) -> Option<BaselineBar> {
        self.len().checked_sub(1).and_then(|i| self.bar(i))
    }

    /// Index of the source file (into [`Baseline::source_files`]).
    pub fn source_file(&self) -> usize {
        self.source_file
    }
}

/// A source file that contributed to the baseline.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SourceFile {
    pub path: PathBuf,
    pub rows: u64,
}

/// The loaded, immutable baseline. Series are ordered by symbol, which is
/// also the order dense ids are assigned in, so ids never depend on file
/// order or filesystem enumeration.
#[derive(Clone, Debug, PartialEq)]
pub struct Baseline {
    files: Vec<SourceFile>,
    series: Vec<BaselineSeries>,
}

impl Baseline {
    /// Load every `*.parquet` file in `dir` (files read in name order).
    pub fn load_dir(dir: &Path) -> Result<Self, BaselineError> {
        let io = |source| BaselineError::Io {
            path: dir.to_path_buf(),
            source,
        };
        let mut paths = vec![];
        for entry in std::fs::read_dir(dir).map_err(io)? {
            let path = entry.map_err(io)?.path();
            if path.extension().is_some_and(|e| e == "parquet") {
                paths.push(path);
            }
        }
        paths.sort();
        if paths.is_empty() {
            return Err(BaselineError::Empty(dir.to_path_buf()));
        }
        Self::load_files(&paths)
    }

    /// Load the given files. A symbol may live in only one file.
    pub fn load_files(paths: &[PathBuf]) -> Result<Self, BaselineError> {
        let mut builders: BTreeMap<Symbol, SeriesBuilder> = BTreeMap::new();
        let mut files = Vec::with_capacity(paths.len());
        for (file_idx, path) in paths.iter().enumerate() {
            let rows = read_file(path, file_idx, paths, &mut builders)?;
            files.push(SourceFile {
                path: path.clone(),
                rows,
            });
        }
        let series = builders
            .into_iter()
            .map(|(symbol, b)| b.finish(symbol))
            .collect::<Result<Vec<_>, _>>()?;
        Ok(Self { files, series })
    }

    pub fn source_files(&self) -> &[SourceFile] {
        &self.files
    }

    /// All series, ordered by symbol.
    pub fn series(&self) -> &[BaselineSeries] {
        &self.series
    }

    pub fn get(&self, symbol: &Symbol) -> Option<&BaselineSeries> {
        self.series
            .binary_search_by(|s| s.symbol.cmp(symbol))
            .ok()
            .map(|i| &self.series[i])
    }

    /// Total bars across all series.
    pub fn rows(&self) -> u64 {
        self.files.iter().map(|f| f.rows).sum()
    }

    /// The final trading date in the baseline (ET), i.e. simulation day 0.
    pub fn last_session_date(&self) -> Option<Date> {
        self.series
            .iter()
            .filter_map(|s| s.last_bar())
            .map(|b| b.bar_end().et_date())
            .max()
    }
}

#[derive(Default)]
struct SeriesBuilder {
    source_file: usize,
    times: Vec<NaiveDateTime>,
    open: Vec<f64>,
    high: Vec<f64>,
    low: Vec<f64>,
    close: Vec<f64>,
    volume: Vec<f64>,
    open_interest: Vec<i64>,
}

impl SeriesBuilder {
    fn finish(self, symbol: Symbol) -> Result<BaselineSeries, BaselineError> {
        if let Some(w) = self.times.windows(2).find(|w| w[0] >= w[1]) {
            return Err(BaselineError::Unordered {
                symbol: symbol.to_string(),
                at: w[1].to_string(),
            });
        }
        let open_interest = if self.open_interest.iter().all(|&v| v == 0) {
            OpenInterest::AllZero
        } else {
            OpenInterest::Values(self.open_interest)
        };
        Ok(BaselineSeries {
            symbol,
            source_file: self.source_file,
            times: self.times,
            open: self.open,
            high: self.high,
            low: self.low,
            close: self.close,
            volume: self.volume,
            open_interest,
        })
    }
}

fn read_file(
    path: &Path,
    file_idx: usize,
    all_paths: &[PathBuf],
    builders: &mut BTreeMap<Symbol, SeriesBuilder>,
) -> Result<u64, BaselineError> {
    let pq = |source| BaselineError::Parquet {
        path: path.to_path_buf(),
        source,
    };
    let file = File::open(path).map_err(|source| BaselineError::Io {
        path: path.to_path_buf(),
        source,
    })?;
    let reader = SerializedFileReader::new(file).map_err(pq)?;
    validate_schema(path, &reader)?;

    let mut row_base: u64 = 0;
    for rg in 0..reader.num_row_groups() {
        let rg_reader = reader.get_row_group(rg).map_err(pq)?;
        let n = usize::try_from(rg_reader.metadata().num_rows()).unwrap_or(0);
        let col = |i: usize| rg_reader.get_column_reader(i).map_err(pq);

        let tickers = read_byte_arrays(path, col(0)?, n)?;
        let datetimes = read_byte_arrays(path, col(1)?, n)?;
        let opens = read_byte_arrays(path, col(2)?, n)?;
        let highs = read_byte_arrays(path, col(3)?, n)?;
        let lows = read_byte_arrays(path, col(4)?, n)?;
        let closes = read_byte_arrays(path, col(5)?, n)?;
        let volumes = read_f64(path, col(6)?, n)?;
        let ois = read_i64(path, col(7)?, n)?;

        // Rows of one ticker are contiguous in practice; cache the current
        // builder to avoid a map lookup per row.
        let mut current: Option<(Vec<u8>, Symbol)> = None;
        for i in 0..n {
            let row = row_base + i as u64;
            let err =
                |column: &'static str, value: &[u8], reason: &'static str| BaselineError::Value {
                    path: path.to_path_buf(),
                    row,
                    column,
                    value: String::from_utf8_lossy(value).into_owned(),
                    reason,
                };
            let raw_ticker = tickers[i].data();
            let symbol = match &current {
                Some((raw, sym)) if raw.as_slice() == raw_ticker => sym.clone(),
                _ => {
                    let sym = parse_ticker(raw_ticker)
                        .ok_or_else(|| err("ticker", raw_ticker, "expected <SYMBOL>.US"))?;
                    current = Some((raw_ticker.to_vec(), sym.clone()));
                    sym
                }
            };
            let b = builders
                .entry(symbol.clone())
                .or_insert_with(|| SeriesBuilder {
                    source_file: file_idx,
                    ..Default::default()
                });
            if b.source_file != file_idx {
                return Err(BaselineError::DuplicateSymbol {
                    symbol: symbol.to_string(),
                    first: all_paths[b.source_file].clone(),
                    second: path.to_path_buf(),
                });
            }

            let dt_raw = datetimes[i].data();
            let dt = std::str::from_utf8(dt_raw)
                .ok()
                .and_then(NaiveDateTime::parse_baseline)
                .ok_or_else(|| err("datetime", dt_raw, "expected YYYY-MM-DD HH:MM:00"))?;
            let price = |column: &'static str, v: &ByteArray| {
                parse_price(v.data()).ok_or_else(|| err(column, v.data(), "expected $<decimal>"))
            };
            let open = price("open", &opens[i])?;
            let high = price("high", &highs[i])?;
            let low = price("low", &lows[i])?;
            let close = price("close", &closes[i])?;
            let volume = volumes[i];
            if !volume.is_finite() || volume < 0.0 {
                return Err(err(
                    "volume",
                    volume.to_string().as_bytes(),
                    "must be finite and >= 0",
                ));
            }

            b.times.push(dt);
            b.open.push(open);
            b.high.push(high);
            b.low.push(low);
            b.close.push(close);
            b.volume.push(volume);
            b.open_interest.push(ois[i]);
        }
        row_base += n as u64;
    }
    Ok(row_base)
}

fn validate_schema(path: &Path, reader: &SerializedFileReader<File>) -> Result<(), BaselineError> {
    let schema = reader.metadata().file_metadata().schema_descr();
    let cols = schema.columns();
    let fail = |detail: String| BaselineError::Schema {
        path: path.to_path_buf(),
        detail,
    };
    if cols.len() != COLUMNS.len() {
        return Err(fail(format!(
            "expected {} columns, found {}",
            COLUMNS.len(),
            cols.len()
        )));
    }
    for (col, (name, ty, utf8)) in cols.iter().zip(COLUMNS) {
        if col.name() != name || col.physical_type() != ty || col.max_rep_level() != 0 {
            return Err(fail(format!(
                "column `{}` ({:?}) where `{name}` ({ty:?}, non-repeated) was expected",
                col.name(),
                col.physical_type()
            )));
        }
        let is_string = matches!(col.logical_type_ref(), Some(LogicalType::String))
            || col.converted_type() == ConvertedType::UTF8;
        if utf8 && !is_string {
            return Err(fail(format!("column `{name}` is not annotated as UTF-8")));
        }
    }
    Ok(())
}

/// Read one column chunk fully. Nulls are rejected: every baseline field is
/// required, and a null would otherwise shift values against rows.
macro_rules! read_column {
    ($fn:ident, $variant:ident, $t:ty) => {
        fn $fn(path: &Path, reader: ColumnReader, n: usize) -> Result<Vec<$t>, BaselineError> {
            let ColumnReader::$variant(mut r) = reader else {
                return Err(BaselineError::Schema {
                    path: path.to_path_buf(),
                    detail: concat!("unexpected column reader, wanted ", stringify!($variant))
                        .into(),
                });
            };
            let mut values: Vec<$t> = Vec::with_capacity(n);
            let mut defs: Vec<i16> = Vec::with_capacity(n);
            let (records, _, _) = r
                .read_records(n, Some(&mut defs), None, &mut values)
                .map_err(|source| BaselineError::Parquet {
                    path: path.to_path_buf(),
                    source,
                })?;
            if records != n || values.len() != n {
                return Err(BaselineError::Schema {
                    path: path.to_path_buf(),
                    detail: format!(
                        "column chunk has nulls or is short: {records} records, {} values, {n} rows",
                        values.len()
                    ),
                });
            }
            Ok(values)
        }
    };
}

read_column!(read_byte_arrays, ByteArrayColumnReader, ByteArray);
read_column!(read_f64, DoubleColumnReader, f64);
read_column!(read_i64, Int64ColumnReader, i64);

/// `AAPL.US` → `AAPL`. Anything without the suffix, or with an invalid
/// symbol body, is rejected.
pub fn parse_ticker(raw: &[u8]) -> Option<Symbol> {
    let s = std::str::from_utf8(raw).ok()?;
    Symbol::new(s.strip_suffix(TICKER_SUFFIX)?)
}

/// `$24.619` → `24.619`. Strict: `$`, digits, optionally `.` and digits.
pub fn parse_price(raw: &[u8]) -> Option<f64> {
    let digits = raw.strip_prefix(b"$")?;
    let (int, frac) = match digits.iter().position(|&c| c == b'.') {
        Some(p) => (&digits[..p], Some(&digits[p + 1..])),
        None => (digits, None),
    };
    let all_digits = |b: &[u8]| !b.is_empty() && b.iter().all(u8::is_ascii_digit);
    if !all_digits(int) || frac.is_some_and(|f| !all_digits(f)) {
        return None;
    }
    let v: f64 = std::str::from_utf8(digits).ok()?.parse().ok()?;
    v.is_finite().then_some(v)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ticker_suffix_is_required_and_stripped() {
        assert_eq!(parse_ticker(b"AAPL.US").unwrap().as_str(), "AAPL");
        assert_eq!(parse_ticker(b"BRK-B.US").unwrap().as_str(), "BRK-B");
        assert!(parse_ticker(b"AAPL").is_none());
        assert!(parse_ticker(b"AAPL.UK").is_none());
        assert!(parse_ticker(b".US").is_none());
    }

    #[test]
    fn prices_parse_strictly_and_exactly() {
        assert_eq!(parse_price(b"$24.619"), Some(24.619));
        assert_eq!(parse_price(b"$10"), Some(10.0));
        assert_eq!(parse_price(b"$0.0005"), Some(0.0005));
        assert_eq!(parse_price(b"$13742991356"), Some(13_742_991_356.0));
        for bad in [
            &b"24.6"[..],
            b"$",
            b"$1.",
            b"$.5",
            b"$-1",
            b"$1e3",
            b"$ 1",
            b"$nan",
        ] {
            assert_eq!(parse_price(bad), None, "{:?}", String::from_utf8_lossy(bad));
        }
        // Round-trip: the shortest decimal rendering reproduces the source.
        assert_eq!(
            parse_price(b"$3.95992").map(|v| v.to_string()).as_deref(),
            Some("3.95992")
        );
    }
}
