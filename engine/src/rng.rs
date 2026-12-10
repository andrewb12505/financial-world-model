//! The single seeded RNG stream (design §1.14.9).
//!
//! Every draw in the engine flows from one ChaCha stream seeded from the
//! run's `seed`. **No other RNG entry point is allowed anywhere in the
//! engine** — no `rand::rng()`, no `thread_rng()`, no OS entropy: the
//! single-RNG-stream principle is what makes every run reproducible from
//! seed + config hash (technical_document.md §7).

use rand::SeedableRng;
use rand_chacha::ChaCha20Rng;

/// Creates the world RNG stream for a run seed.
///
/// This is the only constructor the engine uses; generation code threads
/// the returned stream through every draw in a fixed order.
pub fn world_rng(seed: u64) -> ChaCha20Rng {
    ChaCha20Rng::seed_from_u64(seed)
}

#[cfg(test)]
mod tests {
    use rand::RngExt;

    use super::*;

    #[test]
    fn same_seed_produces_same_stream() {
        let a = world_rng(42).random::<u64>();
        let b = world_rng(42).random::<u64>();
        assert_eq!(a, b);
    }

    #[test]
    fn different_seeds_diverge() {
        let a = world_rng(42).random::<u64>();
        let b = world_rng(43).random::<u64>();
        assert_ne!(a, b);
    }
}
