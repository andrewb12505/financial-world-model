//! Financial World Model — simulation engine.
//!
//! The engine owns all hidden world state (in memory, never on the wire) and
//! publishes only whitelisted artifacts under the observability contract
//! (design §2.5; technical_document.md §4.1). All randomness flows from a
//! single seeded RNG stream — the single-RNG-stream principle (design §1.14.9)
//! is what makes every run reproducible from seed + config hash.
//!
//! # Modules
//!
//! - [`schema`] — minimal world schema: the essential fields of the World
//!   ([`schema::Country`], [`schema::Leader`]), Corporate
//!   ([`schema::Corporation`]), and Public ([`schema::PublicEntity`]) tiers,
//!   aggregated in [`schema::WorldState`] with cross-tier invariant
//!   checking ([`schema::WorldState::validate`]).
//! - [`config`] — injected run configuration (seed + entity scale), parsed
//!   fail-fast from TOML (technical_document.md §3).
//! - [`rng`] — the single seeded RNG stream (design §1.14.9).
//! - [`worldgen`] — seeded "reasonable numbers" world generation
//!   (design §1.12); same seed + config → identical world.
//!
//! The simulation mechanics (clock, signal bus, lifecycle, observability
//! pipeline) land on subsequent feature branches.

pub mod config;
pub mod rng;
pub mod schema;
pub mod worldgen;

use sha2::{Digest, Sha256};

/// Engine semantic version — build identity recorded in the run registry
/// (technical_document.md §4.4).
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}

/// Canonical serialization of a world state: MessagePack via `rmp-serde`.
///
/// Deterministic for a given crate version — two runs with the same seed +
/// config produce identical bytes, which is the equality basis of the
/// golden determinism suite (technical_document.md §7).
pub fn canonical_bytes(state: &schema::WorldState) -> Vec<u8> {
    rmp_serde::to_vec(state).expect("WorldState serialization is infallible for plain data")
}

/// SHA-256 fingerprint of a world state's canonical bytes — the reportable
/// determinism fingerprint (a light precursor to the run manifests,
/// technical_document.md §4.3).
pub fn state_sha256_hex(state: &schema::WorldState) -> String {
    let digest = Sha256::digest(canonical_bytes(state));
    let mut hex = String::with_capacity(digest.len() * 2);
    for byte in digest {
        hex.push(char::from_digit(u32::from(byte >> 4), 16).expect("0..=15 is a hex digit"));
        hex.push(char::from_digit(u32::from(byte & 0x0f), 16).expect("0..=15 is a hex digit"));
    }
    hex
}
