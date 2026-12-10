//! Engine run configuration — injected, immutable, fail-fast.
//!
//! Mirrors technical_document.md §3: config is a file mounted read-only at
//! startup (shape follows `config/world.toml` — country scale, corp band,
//! seed); validation fails fast with clear typed errors, never a panic.

use std::path::Path;

use serde::{Deserialize, Serialize};
use thiserror::Error;

/// Current config schema version — bumped in lockstep with config-shape
/// changes (technical_document.md §3.3).
pub const CONFIG_VERSION: u32 = 1;

/// Engine run configuration: the seed plus entity scale.
///
/// Immutable for the duration of a run by design — changing variables after
/// startup would invalidate the determinism guarantee (§3.2).
#[derive(Debug, Clone, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct EngineConfig {
    /// The single world seed — the whole run's randomness flows from it
    /// (design §1.14.9).
    pub seed: u64,
    /// Number of countries to generate.
    pub country_count: usize,
    /// Number of corporations to generate (~1,000 at full scale, §2.1).
    pub corporation_count: usize,
    /// Human label for the config hash (§3.3); defaults to
    /// [`CONFIG_VERSION`].
    #[serde(default = "default_config_version")]
    pub config_version: u32,
}

fn default_config_version() -> u32 {
    CONFIG_VERSION
}

impl Default for EngineConfig {
    fn default() -> Self {
        Self {
            seed: 42,
            country_count: 8,
            corporation_count: 100,
            config_version: CONFIG_VERSION,
        }
    }
}

/// Smallest / largest entity counts the generator accepts — fail-fast
/// sanity band so a typo in config can't produce an empty world or a
/// multi-hour generation.
const MIN_COUNTRIES: usize = 1;
const MAX_COUNTRIES: usize = 64;
const MIN_CORPORATIONS: usize = 1;
const MAX_CORPORATIONS: usize = 100_000;

impl EngineConfig {
    /// Parses a config from a TOML string. Unknown fields and out-of-band
    /// counts are rejected with a typed error.
    pub fn from_toml_str(input: &str) -> Result<Self, ConfigError> {
        let config: EngineConfig = toml::from_str(input)?;
        config.validate()?;
        Ok(config)
    }

    /// Reads and parses a config file.
    pub fn from_path(path: &Path) -> Result<Self, ConfigError> {
        let input = std::fs::read_to_string(path).map_err(|source| ConfigError::Io {
            path: path.to_path_buf(),
            source,
        })?;
        Self::from_toml_str(&input)
    }

    /// Sanity-checks entity counts. Called by the parsers; also usable to
    /// validate a programmatically constructed config.
    pub fn validate(&self) -> Result<(), ConfigError> {
        if !(MIN_COUNTRIES..=MAX_COUNTRIES).contains(&self.country_count) {
            return Err(ConfigError::Invalid(format!(
                "country_count {} outside {}..={}",
                self.country_count, MIN_COUNTRIES, MAX_COUNTRIES
            )));
        }
        if !(MIN_CORPORATIONS..=MAX_CORPORATIONS).contains(&self.corporation_count) {
            return Err(ConfigError::Invalid(format!(
                "corporation_count {} outside {}..={}",
                self.corporation_count, MIN_CORPORATIONS, MAX_CORPORATIONS
            )));
        }
        Ok(())
    }
}

/// Typed, fail-fast config errors — no panics on bad input.
#[derive(Debug, Error)]
pub enum ConfigError {
    #[error("cannot read config {path}: {source}")]
    Io {
        path: std::path::PathBuf,
        #[source]
        source: std::io::Error,
    },

    #[error("invalid config: {0}")]
    Toml(#[from] toml::de::Error),

    #[error("invalid config: {0}")]
    Invalid(String),
}

#[cfg(test)]
mod tests {
    use super::*;

    const VALID: &str = "\
seed = 1234
country_count = 4
corporation_count = 50
";

    #[test]
    fn parses_valid_toml() {
        let config = EngineConfig::from_toml_str(VALID).expect("valid config");
        assert_eq!(config.seed, 1234);
        assert_eq!(config.country_count, 4);
        assert_eq!(config.corporation_count, 50);
        assert_eq!(config.config_version, CONFIG_VERSION);
    }

    #[test]
    fn defaults_are_usable() {
        let config = EngineConfig::default();
        assert!(config.validate().is_ok());
        assert_eq!(config.config_version, CONFIG_VERSION);
    }

    #[test]
    fn missing_seed_is_an_error() {
        let err = EngineConfig::from_toml_str("country_count = 4\n").unwrap_err();
        assert!(
            matches!(err, ConfigError::Toml(_)),
            "expected TOML error, got {err:?}"
        );
    }

    #[test]
    fn unknown_fields_are_rejected() {
        let err = EngineConfig::from_toml_str(
            "seed = 1\ncountry_count = 2\ncorporation_count = 3\nnope = true\n",
        )
        .unwrap_err();
        assert!(matches!(err, ConfigError::Toml(_)), "got {err:?}");
    }

    #[test]
    fn zero_counts_are_rejected() {
        let err =
            EngineConfig::from_toml_str("seed = 1\ncountry_count = 0\ncorporation_count = 3\n")
                .unwrap_err();
        assert!(matches!(err, ConfigError::Invalid(_)), "got {err:?}");
        let err =
            EngineConfig::from_toml_str("seed = 1\ncountry_count = 3\ncorporation_count = 0\n")
                .unwrap_err();
        assert!(matches!(err, ConfigError::Invalid(_)), "got {err:?}");
    }

    #[test]
    fn from_path_reports_missing_file() {
        let err = EngineConfig::from_path(Path::new("/nonexistent/world.toml")).unwrap_err();
        assert!(matches!(err, ConfigError::Io { .. }), "got {err:?}");
    }
}
