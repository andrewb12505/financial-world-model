//! Completion test for the minimal schema + configurable deterministic
//! seed (technical_document.md §7): populate a world from a seed, verify
//! the essential fields and cross-tier invariants, and verify that the
//! seeding is deterministic — same seed + config → identical state;
//! different seed → different world.

use engine::config::EngineConfig;
use engine::schema::WorldState;
use engine::worldgen;

fn default_config() -> EngineConfig {
    EngineConfig::default()
}

/// The essential-fields population check: every tier is fully populated
/// and every cross-tier invariant holds.
#[test]
fn seed_populates_minimal_schema_and_satisfies_invariants() {
    let config = default_config();
    let state = worldgen::generate(&config);

    // — scale matches config —
    assert_eq!(state.countries.len(), config.country_count);
    assert_eq!(state.corporations.len(), config.corporation_count);
    assert_eq!(state.seed, config.seed);
    assert_eq!(state.config_version, config.config_version);

    // — invariants (partition, employed residual, voters cap, alignment,
    //    ranges, HQ references) —
    assert_eq!(state.validate(), Ok(()));

    // — world tier essentials are populated —
    for country in &state.countries {
        assert!(!country.name.is_empty(), "country name");
        assert!(!country.region.is_empty(), "country region");
        assert!(!country.capital.is_empty(), "country capital");
        assert!(!country.ruling_party.is_empty(), "ruling party");
        assert!(!country.currency_name.is_empty(), "currency");
        assert!(country.population > 0, "population");
        assert!(country.gdp_nominal > 0.0, "GDP");
        assert!(country.annual_revenue > 0.0, "annual revenue");
        assert!(country.annual_spending > 0.0, "annual spending");
        assert!(country.total_government_debt > 0.0, "government debt");
        assert!(
            (0.0..=1.0).contains(&country.corporate_tax_rate),
            "tax rate"
        );
        assert!(country.fx_value_vs_usd > 0.0, "FX");
        assert!(!country.leader.name.is_empty(), "leader name");
    }

    // — corporate tier essentials are populated —
    for corp in &state.corporations {
        assert!(!corp.name.is_empty(), "corp name");
        assert_eq!(corp.ticker.len(), 4, "ticker length");
        assert!(!corp.known_for.is_empty(), "known-for label");
        assert!(corp.revenue_ttm > 0.0, "revenue TTM");
        assert!(corp.cash >= 0.0 && corp.equity >= 0.0, "balance sheet");
        assert!(!corp.ceo.name.is_empty(), "CEO name");
        assert!(corp.ceo.salary > 0.0, "CEO salary");
    }

    // — public tier essentials are populated —
    let public = &state.public;
    assert!(public.total_population > 0);
    assert!(public.employed > 0);
    assert_eq!(
        public.total_population,
        public.employed + public.unemployed + public.not_in_labor_force,
        "population partition (§3.2)"
    );
    assert!(
        public.voters <= public.total_population,
        "voters cap (§3.2)"
    );
    assert!(!public.voter_alignment.is_empty(), "voter alignment (§3.3)");
}

/// Same seed + config → byte-identical world (the determinism guarantee).
#[test]
fn same_seed_reproduces_byte_identical_world() {
    let config = default_config();
    let a = worldgen::generate(&config);
    let b = worldgen::generate(&config);

    assert_eq!(a, b, "same seed produced unequal worlds");
    assert_eq!(
        engine::canonical_bytes(&a),
        engine::canonical_bytes(&b),
        "same seed produced non-identical canonical bytes"
    );
    assert_eq!(
        engine::state_sha256_hex(&a),
        engine::state_sha256_hex(&b),
        "same seed produced different state hashes"
    );
}

/// Different seed → different world (the seed actually drives generation).
#[test]
fn different_seed_diverges() {
    let a = EngineConfig {
        seed: 42,
        ..default_config()
    };
    let b = EngineConfig {
        seed: 43,
        ..default_config()
    };
    let world_a: WorldState = worldgen::generate(&a);
    let world_b: WorldState = worldgen::generate(&b);

    assert_ne!(
        engine::state_sha256_hex(&world_a),
        engine::state_sha256_hex(&world_b),
        "different seeds produced the same state hash"
    );
}

/// The seed arrives through the TOML config, not just the struct: a config
/// file with its own seed/counts drives a reproducible world.
#[test]
fn toml_config_drives_reproducible_world() {
    let toml = "\
seed = 777
country_count = 3
corporation_count = 25
";
    let config = EngineConfig::from_toml_str(toml).expect("valid TOML config");
    assert_eq!(config.seed, 777);

    let world = worldgen::generate(&config);
    assert_eq!(world.countries.len(), 3);
    assert_eq!(world.corporations.len(), 25);
    assert_eq!(world.seed, 777);
    assert_eq!(world.validate(), Ok(()));

    // Reproducible from the same config.
    let again = EngineConfig::from_toml_str(toml).expect("valid TOML config");
    assert_eq!(world, worldgen::generate(&again));

    // And from a real file on disk (from_path).
    let dir = tempfile::tempdir().expect("tempdir");
    let path = dir.path().join("world.toml");
    std::fs::write(&path, toml).expect("write config");
    let from_file = EngineConfig::from_path(&path).expect("read config file");
    assert_eq!(config, from_file);
    assert_eq!(world, worldgen::generate(&from_file));
}
