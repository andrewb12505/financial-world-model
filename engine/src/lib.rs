//! Financial World Model simulation engine.
//!
//! All hidden state lives here, in memory. Only what a person could see on
//! the public internet leaves the engine while it runs, through two channels
//! defined in [`public`]: raw **market data** (quotes and hourly bars) sent
//! to the exchange, and Tera-rendered **documents** ([`render`]: earnings
//! reports, filings, news, social posts) that the agent must read and
//! interpret. The sealed [`public::Publishable`] trait is the only way out.
//!
//! # Schema map
//!
//! | layer | module | role |
//! |---|---|---|
//! | baseline | [`baseline`] | real Nasdaq hourly history (`config/baseline/v1`), parsed once, immutable |
//! | §2 market & pricing | [`market`] (+ [`calibration`]) | `TickerState`, `HourlyBar`, intraday profile |
//! | §3 corporate | [`corp`] (+ [`sectors`], [`private`]) | `CorpState`, filings, sectors grouped by co-movement |
//! | §4 politics & government | [`politics`] | `PoliticsState`, `GovState`, contracts |
//! | §5 events & media | [`events`] (+ [`newsroom`]) | `EventRecord`, `MediaItem`, `EventKind`; starter events and their wire stories |
//! | public projection | [`public`] | market data + published documents only |
//! | outbound push | [`publish`] | signed document batches to the exchange; no inbound port |
//! | documents | [`render`] | Tera templates → HTML pages |
//! | determinism | [`rng`] | master seed → addressed ChaCha8 sub-streams |
//! | time | [`clock`] | UTC [`clock::SimTime`], 24-hour clock, Nasdaq session calendar |
//!
//! Schema §1 (run manifest and provenance hashes) and §6 (portfolio and
//! scorecard) are deliberately not implemented yet.
//!
//! # Determinism
//!
//! Same master seed + same config + same baseline gives a bit-identical world
//! ([`world::World::fingerprint`]). All randomness comes from
//! [`rng::SeedTree`]; all state is held in ordered collections.

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

pub mod baseline;
pub mod calibration;
pub mod clock;
pub mod config;
pub mod corp;
pub mod events;
pub mod ids;
pub mod market;
pub mod newsroom;
pub mod politics;
pub mod private;
pub mod public;
pub mod publish;
pub mod render;
pub mod rng;
pub mod run;
pub mod schedule;
pub mod sectors;
pub mod tick;
pub mod world;
