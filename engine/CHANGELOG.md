# Changelog — engine

Notable changes to the **engine** component, edited directly under
`[Unreleased]`.

Follows [Keep a Changelog](https://keepachangelog.com) and [SemVer](https://semver.org)
(breaking → major, non-breaking addition → minor, else patch;
technical_document.md §10.1).

## [Unreleased]

### Added

- Minimal world schema (`schema`): World-tier `Country`/`Leader` (design §1.2/§1.3),
  Corporate-tier `Corporation` with financial core, exec persona and CEO (§2.2 A/B/E
  essentials), Public-tier `PublicEntity` with the §3.2 population partition, voter
  alignment and public-sector residual (§3.6) — plus `WorldState::validate` for the
  cross-tier invariants.
- Injected run configuration (`config`): `EngineConfig` (seed + entity scale) parsed
  fail-fast from TOML with typed errors (technical_document.md §3).
- Single seeded RNG stream (`rng`) and seeded world generation (`worldgen`) —
  same seed + config produces a byte-identical world (design §1.12/§1.14.9).
- State fingerprinting helpers: canonical MessagePack bytes + SHA-256 (`lib`).
- Engine smoke path: `engine [--config <path>]` generates, validates and prints the
  world's state hash.
- Completion test `tests/minimal_schema_seed.rs`: population, invariants,
  determinism (same seed identical / different seed diverges), TOML-driven config.

### Changed

- Initial crate scaffold: library + binary entrypoint + golden-determinism test placeholder.
