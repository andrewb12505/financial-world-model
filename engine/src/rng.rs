//! Deterministic randomness: one master seed, many independent sub-streams.
//!
//! # Contract
//!
//! *The same master seed always reproduces the same random numbers*, on every
//! machine, in every run, independent of how many other entities exist or in
//! which order they draw. Three pieces make that hold:
//!
//! 1. **Key derivation is ours, not a library's.** The 32-byte ChaCha key is
//!    `SHA-256(KEY_DOMAIN || master_seed as little-endian u64)`. This does not
//!    depend on `rand_core::SeedableRng::seed_from_u64`, whose expansion is
//!    an implementation detail of whichever `rand_core` version is in the
//!    lockfile.
//! 2. **ChaCha8 is a fixed, specified cipher.** Its keystream for a given
//!    key, stream id and word position is bit-identical across platforms and
//!    versions; [`tests`](self#tests) pins known-answer vectors so a change
//!    in the underlying crate fails loudly instead of silently re-rolling
//!    every world.
//! 3. **Sub-streams are addressed, not chained.** Every consumer asks the
//!    [`SeedTree`] for `(StreamDomain, entity)`; that pair maps to ChaCha's
//!    64-bit stream id under the single world key. Corporation 7 draws the
//!    same values whether there are 10 corporations or 10,000, and whether
//!    the politics system ran first or last. This is the "single RNG stream
//!    per world seed" principle (one key per world) with per-entity
//!    addressing on top.
//!
//! # Rules for engine code
//!
//! - Never construct an RNG any other way: no OS entropy, no thread RNG, no
//!   `seed_from_u64` on an ad-hoc generator. `engine/clippy.toml` bans the
//!   entropy-backed constructors so CI rejects them.
//! - Never renumber or reuse a [`StreamDomain`] discriminant. Changing one
//!   re-rolls every world that draws from it; add new domains with new
//!   numbers instead.
//! - Iterate state in a deterministic order (`Vec`, `BTreeMap`) before
//!   drawing. `HashMap`/`HashSet` are banned in `clippy.toml` for this reason.
//!
//! Scalar value generation (`random_range`, `rand_distr::Normal`, …) comes
//! from `rand`/`rand_distr`, pinned by `Cargo.lock` and the pinned toolchain.
//! The raw integer streams are portable everywhere; derived floats that pass
//! through transcendental functions (`ln`, `exp`) use the platform libm, so
//! cross-platform bit-identity of those values assumes the same target as CI.

use rand::{SeedableRng, TryRng};
use rand_chacha::ChaCha8Rng;
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};
use std::convert::Infallible;

/// Domain separator mixed into the key derivation. Bumping the suffix is a
/// deliberate, world-re-rolling change.
const KEY_DOMAIN: &[u8] = b"financial-world-model/engine/rng/v1\0";

/// The world's root seed. Every random value in a run descends from it.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MasterSeed(pub u64);

/// Which subsystem a sub-stream belongs to.
///
/// The discriminant is part of the stream address. **Never renumber**; only
/// append.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[repr(u32)]
pub enum StreamDomain {
    /// Per-ticker market draws (bar synthesis, volume noise).
    Market = 1,
    /// Per-corporation latent traits and fundamentals.
    Corporate = 2,
    /// Per-sector demand draws.
    Sector = 3,
    /// Electorate, polling, elections.
    Politics = 4,
    /// Government operations: headcount, workload, contracts, legislation.
    Government = 5,
    /// Event and shock generation.
    Events = 6,
    /// Media publication: template shuffle decks, bias draws.
    Media = 7,
    /// Per-corporation sector draws for corporations whose price history is
    /// too thin to cluster.
    SectorAssignment = 8,
    /// Per-private-corporation draws, addressed by private index (not
    /// `corp_id`), so they do not shift when the baseline changes size.
    PrivateCorporate = 9,
    /// Private-corporation name draws (kept apart from traits so redrawing a
    /// colliding name never shifts them).
    PrivateName = 10,
    /// Per-corporation disclosure profile: the cost-structure split, filer
    /// details and officers its filings print. Addressed by `corp_id` and
    /// redrawn identically for every report, so it is stable across quarters
    /// without being stored.
    Disclosure = 11,
    /// Scaffold bar volumes ([`crate::market::scaffold_session_bar`]),
    /// one stream per simulated session hour, addressed by its index since
    /// day 0. Temporary: retired when real bar synthesis lands.
    MarketScaffold = 12,
    /// Per-tick draws of the random event kinds
    /// ([`crate::schedule::due`]), one stream per (tick, kind).
    EventSchedule = 13,
    /// Per-company reporting habit ([`crate::schedule::earnings_habit`]):
    /// report hour and notice lead. Stable for the run.
    EarningsHabit = 14,
}

/// Derives every sub-stream of a world from its [`MasterSeed`].
///
/// Cheap to clone; holds only the 32-byte derived key.
#[derive(Clone, PartialEq, Eq)]
pub struct SeedTree {
    seed: MasterSeed,
    key: [u8; 32],
}

impl std::fmt::Debug for SeedTree {
    // The key is derived state; printing the seed is enough to reproduce it.
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        f.debug_struct("SeedTree")
            .field("seed", &self.seed)
            .finish()
    }
}

impl SeedTree {
    /// Derive the world key from the master seed.
    pub fn new(seed: MasterSeed) -> Self {
        let mut hasher = Sha256::new();
        hasher.update(KEY_DOMAIN);
        hasher.update(seed.0.to_le_bytes());
        let key: [u8; 32] = hasher.finalize().into();
        Self { seed, key }
    }

    /// The master seed this tree was derived from.
    pub fn seed(&self) -> MasterSeed {
        self.seed
    }

    /// A fresh generator for `(domain, entity)`, positioned at the start of
    /// its stream. Calling this twice with the same arguments yields two
    /// generators that produce identical sequences.
    pub fn stream(&self, domain: StreamDomain, entity: u32) -> SimRng {
        let mut inner = ChaCha8Rng::from_seed(self.key);
        inner.set_stream(stream_id(domain, entity));
        SimRng { inner }
    }
}

/// `domain` in the high 32 bits, `entity` in the low 32: every pair maps to a
/// distinct ChaCha stream.
fn stream_id(domain: StreamDomain, entity: u32) -> u64 {
    (u64::from(domain as u32) << 32) | u64::from(entity)
}

/// The engine's only RNG type. Implements [`rand::Rng`] (via
/// [`rand::TryRng`]), so the usual `rand::RngExt` and `rand_distr` APIs work.
///
/// Obtainable only from [`SeedTree::stream`], so every generator in the engine
/// is seeded from the world's master seed by construction.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct SimRng {
    inner: ChaCha8Rng,
}

impl SimRng {
    /// Position in the stream, in 32-bit words consumed. Together with the
    /// seed and stream address this pins the generator's exact state; it is
    /// the hook a future mid-run checkpoint will serialize.
    pub fn word_pos(&self) -> u128 {
        self.inner.get_word_pos()
    }

    /// The ChaCha stream id this generator draws from.
    pub fn stream_id(&self) -> u64 {
        self.inner.get_stream()
    }
}

impl TryRng for SimRng {
    type Error = Infallible;

    fn try_next_u32(&mut self) -> Result<u32, Infallible> {
        self.inner.try_next_u32()
    }

    fn try_next_u64(&mut self) -> Result<u64, Infallible> {
        self.inner.try_next_u64()
    }

    fn try_fill_bytes(&mut self, dst: &mut [u8]) -> Result<(), Infallible> {
        self.inner.try_fill_bytes(dst)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use rand::{Rng, RngExt};

    fn take(rng: &mut SimRng, n: usize) -> Vec<u64> {
        (0..n).map(|_| rng.next_u64()).collect()
    }

    #[test]
    fn same_seed_same_stream_same_values() {
        let a = SeedTree::new(MasterSeed(42));
        let b = SeedTree::new(MasterSeed(42));
        assert_eq!(
            take(&mut a.stream(StreamDomain::Market, 3), 64),
            take(&mut b.stream(StreamDomain::Market, 3), 64)
        );
    }

    #[test]
    fn different_seeds_diverge() {
        let a = SeedTree::new(MasterSeed(1));
        let b = SeedTree::new(MasterSeed(2));
        assert_ne!(
            take(&mut a.stream(StreamDomain::Market, 0), 4),
            take(&mut b.stream(StreamDomain::Market, 0), 4)
        );
    }

    #[test]
    fn streams_are_independent_of_each_other() {
        let tree = SeedTree::new(MasterSeed(7));
        let corp = take(&mut tree.stream(StreamDomain::Corporate, 0), 8);
        let ticker = take(&mut tree.stream(StreamDomain::Market, 0), 8);
        let corp1 = take(&mut tree.stream(StreamDomain::Corporate, 1), 8);
        assert_ne!(corp, ticker);
        assert_ne!(corp, corp1);
    }

    #[test]
    fn draws_do_not_depend_on_other_streams_being_used() {
        let tree = SeedTree::new(MasterSeed(99));
        let alone = take(&mut tree.stream(StreamDomain::Politics, 0), 16);
        // Burn other streams heavily first; the politics stream must not move.
        for e in 0..100 {
            take(&mut tree.stream(StreamDomain::Corporate, e), 50);
        }
        let after = take(&mut tree.stream(StreamDomain::Politics, 0), 16);
        assert_eq!(alone, after);
    }

    #[test]
    fn stream_addresses_are_distinct() {
        assert_ne!(
            stream_id(StreamDomain::Market, 1),
            stream_id(StreamDomain::Corporate, 0)
        );
        assert_eq!(stream_id(StreamDomain::Corporate, 5), (2u64 << 32) | 5);
    }

    #[test]
    fn word_position_tracks_consumption() {
        let tree = SeedTree::new(MasterSeed(0));
        let mut rng = tree.stream(StreamDomain::Events, 0);
        assert_eq!(rng.word_pos(), 0);
        rng.next_u64();
        assert_eq!(rng.word_pos(), 2);
    }

    #[test]
    fn rand_ext_api_is_available_and_deterministic() {
        let tree = SeedTree::new(MasterSeed(5));
        let x: f64 = tree.stream(StreamDomain::Sector, 0).random_range(0.0..1.0);
        let y: f64 = tree.stream(StreamDomain::Sector, 0).random_range(0.0..1.0);
        assert_eq!(x.to_bits(), y.to_bits());
        assert!((0.0..1.0).contains(&x));
    }

    /// Known-answer vectors. These pin the full chain — key derivation,
    /// ChaCha8 keystream, stream addressing — to exact bits. If this test
    /// fails, every world generated from a seed has changed: that is a
    /// deliberate, versioned decision, never a side effect of a dependency
    /// bump.
    #[test]
    fn known_answer_vectors() {
        let tree = SeedTree::new(MasterSeed(0));
        let got = take(&mut tree.stream(StreamDomain::Market, 0), 2);
        let got2 = take(
            &mut SeedTree::new(MasterSeed(20_261_210)).stream(StreamDomain::Corporate, 4_674),
            2,
        );
        assert_eq!(got, KAT_SEED0_MARKET0, "seed 0 / Market / 0: {got:#018x?}");
        assert_eq!(
            got2, KAT_SEED_B_CORP,
            "seed 20261210 / Corporate / 4674: {got2:#018x?}"
        );
    }

    // Cross-checked against an independent from-spec ChaCha8 implementation
    // (SHA-256 key derivation as above; 64-bit block counter in words 12-13,
    // stream id in words 14-15; u64 = two little-endian u32 words).
    const KAT_SEED0_MARKET0: [u64; 2] = [0x1a19_9a47_0ed2_50d2, 0xcde4_5a8b_3e13_a461];
    const KAT_SEED_B_CORP: [u64; 2] = [0x56a9_8742_9100_73fd, 0x958a_9df8_3a91_a6dd];
}
