# Changelog — Financial World Model

**Stack-release changelog** for the repository, in digest style: it records
repo-level releases — the shipped component versions, breaking changes pulled
through from the parts, and repo-level entries. Per-part detail lives in each
component's own changelog:

[engine](engine/CHANGELOG.md) · [exchange](exchange/CHANGELOG.md) · [harness](harness/CHANGELOG.md) · [benchmark](benchmark/CHANGELOG.md)

Fragments live in `changelog.d/<area>/` (TOML) — conventions: `changelog.d/README.md`;
aggregation: `python scripts/changelog.py`. This file follows
[Keep a Changelog](https://keepachangelog.com); component versions follow
[SemVer](https://semver.org) with bumps derived from fragment types
(technical_document.md §10.1).

## [Unreleased]

- Baseline scaffold (see `changelog.d/repo/baseline.added.toml`).
