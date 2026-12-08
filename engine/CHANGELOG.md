# Changelog — engine

Notable changes to the **engine** component. Entries are aggregated from
fragments in [`changelog.d/engine/`](../changelog.d/engine/) by
`python scripts/changelog.py build --part engine --version engine-vX.Y.Z`.

Follows [Keep a Changelog](https://keepachangelog.com) and [SemVer](https://semver.org) —
bumps derive from fragment types (breaking → major, added → minor, else patch;
technical_document.md §10.1).

## [Unreleased]

### Added

- Initial crate scaffold: library + binary entrypoint + golden-determinism test placeholder.
