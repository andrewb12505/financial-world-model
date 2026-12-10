# Changelog — Financial World Model

**Stack-release changelog** for the repository, in digest style: it records
repo-level releases — the shipped component versions, breaking changes pulled
through from the parts, and repo-level entries. Per-part detail lives in each
component's own changelog:

[engine](engine/CHANGELOG.md)

Changelogs are **edited directly**: each part keeps its own `CHANGELOG.md`
(Keep a Changelog sections under `[Unreleased]`), and this root file records
repo-level releases. Component versions follow [SemVer](https://semver.org).

## [Unreleased]

- engine: deterministic seeded RNG, baseline Parquet ingest, schema §2–§5
  world state, co-movement sectors, hidden private corporations, two-channel
  public boundary (market data + rendered documents), `config/world.toml`.
