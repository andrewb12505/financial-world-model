# Changelog — benchmark

Notable changes to the **benchmark** component. Entries are aggregated from
fragments in [`changelog.d/benchmark/`](../changelog.d/benchmark/) by
`python scripts/changelog.py build --part benchmark --version benchmark-vX.Y.Z`.

The benchmark's version axes are `benchmark_spec` / `catalog_version` /
`prompt_version` (recorded in every scorecard's lineage block, technical_document.md
§4.5) — rubric-level changes are major and stand alone: they invalidate score
comparability but never force a stack major (technical_document.md §10.1).

## [Unreleased]

### Added

- Initial rubric mirror (technical_document.md §11) in README.md; golden prompt + golden config pre-register at spec freeze.
