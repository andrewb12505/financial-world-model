//! Run configuration (`config/world.toml`): the master seed, the baseline
//! location, calibration settings and initial conditions.
//!
//! Ingestion is fail-fast: unknown keys are rejected (`deny_unknown_fields`)
//! and every value is range-checked before a world is built. Configuration is
//! immutable for the life of a run.
//!
//! The initial-condition defaults below are placeholders chosen to be
//! plausible (US-scale magnitudes), not calibrated values. They live in
//! config precisely so they can be tuned without code changes.

use crate::calibration::CalibrationParams;
use crate::events::EventKind;
use crate::private::PrivateParams;
use crate::rng::MasterSeed;
use crate::sectors::SectorParams;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

#[derive(Debug, thiserror::Error)]
pub enum ConfigError {
    #[error("cannot read config {path}: {source}")]
    Io {
        path: PathBuf,
        source: std::io::Error,
    },
    #[error("invalid config {path}: {source}")]
    Parse {
        path: PathBuf,
        source: toml::de::Error,
    },
    #[error("invalid config: {0}")]
    Invalid(String),
}

/// Top-level world configuration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct WorldConfig {
    /// Human label for this configuration, the file's first key
    /// (docs/technical.md §3.3). Bumped with every change to the file;
    /// recorded next to the config hash.
    pub config_version: String,
    /// The master seed. Same seed + same config + same baseline = same world.
    pub seed: MasterSeed,
    /// Directory of baseline Parquet files. Relative paths resolve against
    /// the config file's directory.
    pub baseline_dir: PathBuf,
    /// Directory of `.tera` templates (see [`crate::render`]). Relative
    /// paths resolve against the config file's directory.
    #[serde(default = "default_templates_dir")]
    pub templates_dir: PathBuf,
    #[serde(default)]
    pub calibration: CalibrationParams,
    #[serde(default)]
    pub sectors: SectorParams,
    #[serde(default)]
    pub private: PrivateParams,
    #[serde(default)]
    pub corporate: CorporateInit,
    #[serde(default)]
    pub politics: PoliticsInit,
    #[serde(default)]
    pub government: GovernmentInit,
    #[serde(default)]
    pub scaffold: ScaffoldParams,
    #[serde(default)]
    pub run: RunParams,
}

/// How long a run lasts. The clock ticks hourly (see [`crate::tick`]); the
/// deadline is counted in **calendar days**.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct RunParams {
    /// The run ends at the 16:00 ET close `days` calendar days after day 0
    /// (see [`crate::run::deadline`]): with day 0 = 2026-12-09, `365` ends at
    /// the 2027-12-09 close. A stop signal ends it earlier, on a whole tick.
    pub days: u32,
}

impl RunParams {
    /// Upper bound on `days`: ten calendar years from day 0 (including the
    /// leap days of 2028, 2032 and 2036), the long-run length
    /// (docs/technical.md §11.2).
    pub const MAX_DAYS: u32 = 3653;
}

impl Default for RunParams {
    fn default() -> Self {
        Self { days: 1 }
    }
}

/// Scaffold event generation. Temporary: the real event system will weigh
/// whether, when and what fires; until then the run loop emits a fixed
/// number of events every tick, cycling through every kind
/// ([`crate::run`]).
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct ScaffoldParams {
    /// Events emitted at every tick; 0 = none.
    pub events_per_tick: u32,
}

impl ScaffoldParams {
    /// Upper bound on `events_per_tick`: one of each event kind.
    pub const MAX_EVENTS_PER_TICK: u32 = EventKind::ALL.len() as u32;
}

fn default_templates_dir() -> PathBuf {
    PathBuf::from("templates")
}

/// Initial conditions for corporations and sectors.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct CorporateInit {
    /// Total quarterly demand (USD) across all sectors. Split between sectors
    /// by their members' combined dollar volume, then within a sector by
    /// market share.
    pub total_quarterly_demand: f64,
    /// Fraction of a listed company's value traded per session. A public
    /// corporation's implied net worth is its average dollar volume divided
    /// by this (≈ market cap), putting public and private firms on one
    /// scale.
    pub public_daily_turnover: f64,
    /// Operating margin ~ Normal(mean, sd), clamped to [-0.5, 0.6].
    pub operating_margin_mean: f64,
    pub operating_margin_sd: f64,
    /// Cash reserve = quarterly revenue × Uniform(min, max) quarters.
    pub cash_quarters_min: f64,
    pub cash_quarters_max: f64,
    /// Latent sentiment ~ Normal(0, sd), clamped to [-1, 1].
    pub sentiment_sd: f64,
    /// Party alignment ~ Normal(0, sd), clamped to [-1, 1]. Never published.
    pub alignment_sd: f64,
    /// Spin propensity ~ Beta(alpha, beta).
    pub spin_alpha: f64,
    pub spin_beta: f64,
    /// First earnings report lands uniformly in sessions 1..=this.
    pub earnings_spread_sessions: u64,
}

impl Default for CorporateInit {
    fn default() -> Self {
        Self {
            total_quarterly_demand: 6.0e12,
            public_daily_turnover: 0.008,
            operating_margin_mean: 0.10,
            operating_margin_sd: 0.08,
            cash_quarters_min: 0.5,
            cash_quarters_max: 4.0,
            sentiment_sd: 0.25,
            alignment_sd: 0.30,
            spin_alpha: 2.0,
            spin_beta: 5.0,
            earnings_spread_sessions: 63,
        }
    }
}

/// Initial electorate and offices.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PoliticsInit {
    /// Voter lean ~ Normal(0, sd), clamped to [-1, 1].
    pub lean_sd: f64,
    /// Turnout ~ Normal(mean, sd), clamped to [0.5, 1].
    pub turnout_mean: f64,
    pub turnout_sd: f64,
    /// Poll readings = latent + Normal(0, sd).
    pub poll_noise_sd: f64,
    pub poll_margin_of_error: f64,
    /// Seats in the modelled chamber.
    pub congress_seats: u16,
    /// Party B seat share = 0.5 + lean × sensitivity + Normal(0, noise).
    pub seat_sensitivity: f64,
    pub seat_noise_sd: f64,
}

impl Default for PoliticsInit {
    fn default() -> Self {
        Self {
            lean_sd: 0.08,
            turnout_mean: 0.85,
            turnout_sd: 0.02,
            poll_noise_sd: 0.02,
            poll_margin_of_error: 0.03,
            congress_seats: 435,
            seat_sensitivity: 1.0,
            seat_noise_sd: 0.03,
        }
    }
}

/// Initial fiscal policy and government operations.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct GovernmentInit {
    pub corp_tax_rate: f64,
    pub headcount: u32,
    /// Workload = headcount × Normal(mean, sd), floored at 0.
    pub workload_ratio_mean: f64,
    pub workload_ratio_sd: f64,
}

impl Default for GovernmentInit {
    fn default() -> Self {
        Self {
            corp_tax_rate: 0.21,
            headcount: 2_200_000,
            workload_ratio_mean: 1.02,
            workload_ratio_sd: 0.02,
        }
    }
}

impl WorldConfig {
    /// Read, parse and validate a config file; resolves `baseline_dir` and
    /// `templates_dir`.
    pub fn load(path: &Path) -> Result<Self, ConfigError> {
        let text = std::fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        let mut cfg: WorldConfig = toml::from_str(&text).map_err(|source| ConfigError::Parse {
            path: path.to_path_buf(),
            source,
        })?;
        let base = path.parent().unwrap_or(Path::new("."));
        for dir in [&mut cfg.baseline_dir, &mut cfg.templates_dir] {
            if dir.is_relative() {
                *dir = base.join(&*dir);
            }
        }
        cfg.validate()?;
        Ok(cfg)
    }

    /// Range-check every value.
    pub fn validate(&self) -> Result<(), ConfigError> {
        let bad = |m: &str| Err(ConfigError::Invalid(m.to_owned()));
        let nonneg = |v: f64| v.is_finite() && v >= 0.0;
        if self.config_version.trim().is_empty() {
            return bad("config_version must not be empty");
        }
        self.calibration.validate().map_err(ConfigError::Invalid)?;
        self.sectors.validate().map_err(ConfigError::Invalid)?;
        self.private.validate().map_err(ConfigError::Invalid)?;
        if self.scaffold.events_per_tick > ScaffoldParams::MAX_EVENTS_PER_TICK {
            return Err(ConfigError::Invalid(format!(
                "scaffold.events_per_tick must be at most {}",
                ScaffoldParams::MAX_EVENTS_PER_TICK
            )));
        }
        if !(1..=RunParams::MAX_DAYS).contains(&self.run.days) {
            return Err(ConfigError::Invalid(format!(
                "run.days must be between 1 and {}",
                RunParams::MAX_DAYS
            )));
        }
        if !(self.corporate.public_daily_turnover > 0.0
            && self.corporate.public_daily_turnover <= 1.0)
        {
            return bad("corporate.public_daily_turnover must be in (0, 1]");
        }
        let c = &self.corporate;
        if !(nonneg(c.total_quarterly_demand) && c.total_quarterly_demand > 0.0) {
            return bad("corporate.total_quarterly_demand must be > 0");
        }
        if !(c.operating_margin_mean.is_finite() && nonneg(c.operating_margin_sd)) {
            return bad("corporate.operating_margin_* must be finite, sd >= 0");
        }
        if !(nonneg(c.cash_quarters_min) && c.cash_quarters_min < c.cash_quarters_max) {
            return bad("corporate.cash_quarters_min must be >= 0 and < cash_quarters_max");
        }
        if ![c.sentiment_sd, c.alignment_sd].into_iter().all(nonneg) {
            return bad("corporate sd values must be >= 0");
        }
        if !(c.spin_alpha > 0.0 && c.spin_beta > 0.0) {
            return bad("corporate.spin_alpha and spin_beta must be > 0");
        }
        if c.earnings_spread_sessions == 0 {
            return bad("corporate.earnings_spread_sessions must be >= 1");
        }
        let p = &self.politics;
        if ![
            p.lean_sd,
            p.turnout_sd,
            p.poll_noise_sd,
            p.poll_margin_of_error,
            p.seat_sensitivity,
            p.seat_noise_sd,
        ]
        .into_iter()
        .all(nonneg)
        {
            return bad("politics values must be finite and >= 0");
        }
        if !(0.0..=1.0).contains(&p.turnout_mean) {
            return bad("politics.turnout_mean must be in [0, 1]");
        }
        if p.congress_seats == 0 {
            return bad("politics.congress_seats must be >= 1");
        }
        let g = &self.government;
        if !(0.0..=1.0).contains(&g.corp_tax_rate) {
            return bad("government.corp_tax_rate must be in [0, 1]");
        }
        if !(nonneg(g.workload_ratio_mean) && nonneg(g.workload_ratio_sd)) {
            return bad("government.workload_ratio_* must be >= 0");
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn minimal_config_parses_with_defaults() {
        let cfg: WorldConfig =
            toml::from_str("config_version = \"t\"\nseed = 7\nbaseline_dir = \"v1\"\n").unwrap();
        assert_eq!(cfg.seed, MasterSeed(7));
        assert_eq!(cfg.corporate, CorporateInit::default());
        assert!(cfg.validate().is_ok());
    }

    #[test]
    fn unknown_keys_are_rejected() {
        assert!(
            toml::from_str::<WorldConfig>(
                "config_version = \"t\"\nseed = 1\nbaseline_dir = \"v1\"\nsed = 2\n"
            )
            .is_err()
        );
        assert!(
            toml::from_str::<WorldConfig>(
                "config_version = \"t\"\nseed = 1\nbaseline_dir = \"v1\"\n[politics]\nleen_sd = 0.1\n"
            )
            .is_err()
        );
    }

    #[test]
    fn config_version_is_required_and_non_empty() {
        assert!(toml::from_str::<WorldConfig>("seed = 1\nbaseline_dir = \"v1\"\n").is_err());
        let cfg: WorldConfig =
            toml::from_str("config_version = \" \"\nseed = 1\nbaseline_dir = \"v1\"\n").unwrap();
        assert!(cfg.validate().is_err());
    }

    #[test]
    fn out_of_range_values_are_rejected() {
        let mut cfg: WorldConfig =
            toml::from_str("config_version = \"t\"\nseed = 1\nbaseline_dir = \"v1\"\n").unwrap();
        cfg.government.corp_tax_rate = 1.5;
        assert!(cfg.validate().is_err());
        cfg.government.corp_tax_rate = 0.21;
        assert_eq!(cfg.run.days, 1, "an omitted [run] runs one day");
        cfg.scaffold.events_per_tick = ScaffoldParams::MAX_EVENTS_PER_TICK;
        assert!(cfg.validate().is_ok());
        cfg.scaffold.events_per_tick += 1;
        assert!(cfg.validate().is_err());
        cfg.scaffold.events_per_tick = 0;
        cfg.run.days = RunParams::MAX_DAYS;
        assert!(cfg.validate().is_ok());
        cfg.run.days += 1;
        assert!(cfg.validate().is_err());
        cfg.run.days = 0;
        assert!(cfg.validate().is_err(), "a run always has a deadline");
    }
}
