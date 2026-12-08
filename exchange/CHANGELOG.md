# Changelog — exchange

Notable changes to the **exchange** component. Entries are aggregated from
fragments in [`changelog.d/exchange/`](../changelog.d/exchange/) by
`python scripts/changelog.py build --part exchange --version exchange-vX.Y.Z`.

Follows [Keep a Changelog](https://keepachangelog.com) and [SemVer](https://semver.org) —
bumps derive from fragment types (breaking → major, added → minor, else patch;
technical_document.md §10.1).

## [Unreleased]

### Added

- Initial service scaffold: Fastify server with schema-validated `/healthz`, smoke test, strict TypeScript, ESLint flat config.
