//! Private corporations: generated, never listed, never reporting.
//!
//! Private firms compete with listed ones for the same sector demand, but
//! nothing about them is published as data: no ticker, no filings, no
//! earnings dates. Their market share is demand that public numbers cannot
//! account for; the agent can only learn of them from event-driven posts.
//!
//! # Grounding
//!
//! Every private firm is **bounded by the baseline's public market**, the
//! ground truth for what is feasible:
//!
//! - its sector is drawn in proportion to how many public firms each sector
//!   has, so private firms mirror the observed sector mix;
//! - its `net_worth` is a real public peer's implied net worth (from the same
//!   sector, picked at random) scaled by `size_scale` and log-normal noise,
//!   then **clamped to that sector's observed public range** `[min, max]`.
//!
//! Each private firm draws its traits from its own
//! [`StreamDomain::PrivateCorporate`] sub-stream addressed by its private
//! index, so they do not depend on the size of the baseline or on other
//! firms. Names come from [`StreamDomain::PrivateName`]; a name that
//! collides with an earlier firm's is redrawn from that stream.
//!
//! [`StreamDomain::PrivateCorporate`]: crate::rng::StreamDomain::PrivateCorporate
//! [`StreamDomain::PrivateName`]: crate::rng::StreamDomain::PrivateName

use crate::rng::SimRng;
use rand::RngExt;
use serde::{Deserialize, Serialize};

/// Private-firm settings (`[private]` in `world.toml`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct PrivateParams {
    /// Number of private corporations at the start of the simulation.
    pub count: u32,
    /// Multiplier on the sampled public peer's net worth (private firms are
    /// typically smaller than listed peers). The result is still clamped to
    /// the sector's public range.
    pub size_scale: f64,
    /// Log-normal noise (σ of the log) applied to the sampled net worth.
    pub size_noise_sd: f64,
}

impl Default for PrivateParams {
    fn default() -> Self {
        Self {
            count: 0,
            size_scale: 0.5,
            size_noise_sd: 0.5,
        }
    }
}

impl PrivateParams {
    pub fn validate(&self) -> Result<(), String> {
        if !(self.size_scale.is_finite() && self.size_scale > 0.0) {
            return Err("private.size_scale must be > 0".into());
        }
        if !(self.size_noise_sd.is_finite() && self.size_noise_sd >= 0.0) {
            return Err("private.size_noise_sd must be >= 0".into());
        }
        Ok(())
    }
}

const NAME_PREFIX: &[&str] = &[
    "Ash", "Bright", "Cedar", "Copper", "Crest", "Delta", "Ember", "Fair", "Fern", "Glen",
    "Granite", "Harbor", "Iron", "Juniper", "Kestrel", "Lark", "Maple", "Meridian", "North", "Oak",
    "Onyx", "Pine", "Quarry", "Raven", "Ridge", "Sable", "Silver", "Stone", "Summit", "Thorn",
    "Vale", "Willow",
];

const NAME_ROOT: &[&str] = &[
    "bay", "brook", "field", "ford", "gate", "haven", "hill", "land", "light", "mark", "mere",
    "moor", "point", "port", "stead", "wood",
];

const NAME_KIND: &[&str] = &[
    "Holdings",
    "Industries",
    "Partners",
    "Systems",
    "Group",
    "Works",
    "Labs",
    "Co.",
    "Enterprises",
    "Technologies",
    "Supply",
    "Ventures",
];

/// A generated company name, e.g. `Kestrelbrook Systems`. Fictional by
/// construction: a prefix + root compound and a kind.
pub fn generate_name(rng: &mut SimRng) -> String {
    let prefix = NAME_PREFIX[rng.random_range(0..NAME_PREFIX.len())];
    let root = NAME_ROOT[rng.random_range(0..NAME_ROOT.len())];
    let kind = NAME_KIND[rng.random_range(0..NAME_KIND.len())];
    format!("{prefix}{root} {kind}")
}

/// Number of distinct names [`generate_name`] can produce.
pub const NAME_SPACE: usize = NAME_PREFIX.len() * NAME_ROOT.len() * NAME_KIND.len();

// Ample headroom over typical private counts keeps collision redraws rare.
const _: () = assert!(NAME_SPACE >= 5_000);

/// Draw an index from `weights` (all ≥ 0, not all zero) in proportion to
/// weight.
pub fn weighted_index(rng: &mut SimRng, weights: &[f64]) -> usize {
    let total: f64 = weights.iter().sum();
    if total <= 0.0 {
        return rng.random_range(0..weights.len().max(1));
    }
    let u = rng.random_range(0.0..total);
    let mut acc = 0.0;
    weights
        .iter()
        .position(|w| {
            acc += w;
            acc > u
        })
        .unwrap_or(weights.len() - 1)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::{MasterSeed, SeedTree, StreamDomain};

    #[test]
    fn names_are_deterministic_and_plentiful() {
        let tree = SeedTree::new(MasterSeed(1));
        let a = generate_name(&mut tree.stream(StreamDomain::PrivateCorporate, 3));
        let b = generate_name(&mut tree.stream(StreamDomain::PrivateCorporate, 3));
        assert_eq!(a, b);
        assert!(a.contains(' '));
    }

    #[test]
    fn weighted_index_respects_zero_weights() {
        let tree = SeedTree::new(MasterSeed(2));
        let mut rng = tree.stream(StreamDomain::PrivateCorporate, 0);
        for _ in 0..200 {
            assert_eq!(weighted_index(&mut rng, &[0.0, 3.0, 0.0]), 1);
        }
    }
}
