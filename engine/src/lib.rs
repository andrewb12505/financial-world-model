//! Financial World Model simulation engine.
//!
//! Foundation layer: deterministic seeded randomness ([`rng`]), time and the
//! trading calendar ([`clock`]), shared identifiers ([`ids`]) and the
//! immutable real-market baseline ([`baseline`]).

#![forbid(unsafe_code)]
#![cfg_attr(not(test), deny(clippy::unwrap_used, clippy::expect_used))]

pub mod baseline;
pub mod clock;
pub mod ids;
pub mod rng;
