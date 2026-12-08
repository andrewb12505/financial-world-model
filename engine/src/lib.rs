//! Financial World Model — simulation engine.
//!
//! The engine owns all hidden world state (in memory, never on the wire) and
//! publishes only whitelisted artifacts under the observability contract
//! (design §2.5; technical_document.md §4.1). All randomness flows from a
//! single seeded RNG stream — the single-RNG-stream principle (design §1.14.9)
//! is what makes every run reproducible from seed + config hash.
//!
//! Scaffold stub: the simulation core (world tiers, entities, mechanics —
//! financial_world_model.md) lands on subsequent feature branches.

/// Engine semantic version — build identity recorded in the run registry
/// (technical_document.md §4.4).
pub fn version() -> &'static str {
    env!("CARGO_PKG_VERSION")
}
