# Changelog — exchange

All notable changes to the exchange are recorded here, following
[Keep a Changelog](https://keepachangelog.com/en/1.1.0/). The exchange
follows [SemVer](https://semver.org).

## [Unreleased]

### Added

- Ingestion listener (`src/ingest.ts`, port 8081, compose-internal only):
  receives the engine's signed `DocumentBatch`es. Token and HMAC signature
  are checked on the raw body before parsing; the schema rejects unknown
  fields and non-`.example` URLs; every `html_sha256` is verified; the
  batch sequence is enforced (identical re-sends are acknowledged as
  duplicates, anything else out of order is a 409).
- Admin listener (`src/admin.ts`, port 8080, host loopback only): an admin
  index linking every admin page, `/artifacts` listing every published
  document, and `/artifacts/<id>` serving one under a sandboxing CSP.
  Operator-only; authentication follows.
- In-memory artifact store (`src/store.ts`); emptied on restart.
- Configuration from the environment with docker-secret `_FILE` forms
  (`src/config.ts`), sharing the engine's `FWM_PUBLISH_TOKEN` /
  `FWM_PUBLISH_KEY` names.
- `Dockerfile`: distroless Node 22, non-root, pinned base images.

### Changed

- `server.ts` starts both listeners over one store; the old single
  `/healthz` stub moves to the ingestion listener.
- Node 24 LTS replaces Node 22: the Dockerfile's build and distroless
  runtime images (re-pinned by digest), CI, `engines` (`>=24`) and
  `@types/node` (`^24`). Node 24 ships the built-in `node:sqlite` module the
  exchange's SQLite store will use, with no npm dependency.
