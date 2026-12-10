//! Sector assignment for baseline corporations.
//!
//! The baseline carries no industry data, and the simulation does not need
//! the real one: a sector here is a group of corporations sharing a primary
//! product, which the event system uses for sector-wide shocks and which
//! will steer future corporation formation. What matters is that a sector's
//! members genuinely **move together**, so that sector shocks land on
//! tickers whose history makes them plausible peers.
//!
//! # Method
//!
//! 1. **Idiosyncratic returns.** For each calibrated ticker, take its
//!    winsorized one-session returns and remove the market component:
//!    `e = r − β·m`. Without this every ticker correlates through the market
//!    and the clusters would just sort by β.
//! 2. **Correlation geometry.** Each residual series is centred and scaled
//!    to unit length over the window's sessions (missing sessions = 0), so a
//!    dot product is a correlation-like similarity.
//! 3. **Spherical k-means**, seeded k-means++ initialization from the
//!    [`StreamDomain::Sector`] stream, ties broken by lowest index, a fixed
//!    iteration cap. Deterministic for a given seed and baseline.
//! 4. **Thin histories** (fewer than `min_returns` returns) cannot be
//!    clustered; they draw a sector uniformly from their own
//!    [`StreamDomain::SectorAssignment`] sub-stream.
//! 5. **Names** are a seeded draw from a pool of generic product-sector
//!    names. They label clusters; they do not describe the real companies.

use crate::calibration::{CalibrationQuality, MarketCalibration};
use crate::ids::SectorId;
use crate::rng::{SeedTree, StreamDomain};
use rand::RngExt;
use rand::seq::SliceRandom;
use serde::{Deserialize, Serialize};

/// Generic primary-product sector names. Drawn without replacement per
/// world; order here does not matter (the draw is a seeded shuffle).
pub const SECTOR_NAME_POOL: &[&str] = &[
    "Semiconductors",
    "Cloud Software",
    "Cybersecurity",
    "Biotechnology",
    "Pharmaceuticals",
    "Medical Devices",
    "Regional Banking",
    "Insurance",
    "Asset Management",
    "Fintech & Payments",
    "E-commerce",
    "Specialty Retail",
    "Consumer Electronics",
    "Food & Beverage",
    "Household Products",
    "Hospitality & Leisure",
    "Media & Entertainment",
    "Interactive Gaming",
    "Telecommunications",
    "Automotive",
    "Aerospace & Defense",
    "Airlines",
    "Logistics & Freight",
    "Industrial Machinery",
    "Construction & Engineering",
    "Chemicals",
    "Mining & Metals",
    "Oil & Gas",
    "Renewable Energy",
    "Utilities",
    "Real Estate",
    "Agriculture",
];

/// Sector settings (`[sectors]` in `world.toml`).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(deny_unknown_fields, default)]
pub struct SectorParams {
    /// Number of sectors (clusters). At most `SECTOR_NAME_POOL.len()`.
    pub count: u16,
    /// k-means iteration cap.
    pub max_iterations: u32,
}

impl Default for SectorParams {
    fn default() -> Self {
        Self {
            count: 12,
            max_iterations: 100,
        }
    }
}

impl SectorParams {
    pub fn validate(&self) -> Result<(), String> {
        if self.count == 0 || usize::from(self.count) > SECTOR_NAME_POOL.len() {
            return Err(format!(
                "sectors.count must be in 1..={}",
                SECTOR_NAME_POOL.len()
            ));
        }
        if self.max_iterations == 0 {
            return Err("sectors.max_iterations must be >= 1".into());
        }
        Ok(())
    }
}

/// How a corporation got its sector.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum SectorMethod {
    /// By co-movement clustering.
    Clustered,
    /// History too thin; seeded uniform draw.
    Random,
}

/// The result of sector assignment.
#[derive(Clone, Debug, PartialEq)]
pub struct SectorAssignment {
    /// Per series: its sector.
    pub sector_of: Vec<SectorId>,
    /// Per series: how it was assigned.
    pub method: Vec<SectorMethod>,
    /// Name of each sector, indexed by `SectorId`.
    pub names: Vec<String>,
    /// k-means iterations run.
    pub iterations: u32,
    /// Mean similarity of clustered tickers to their own centroid.
    pub cohesion: f64,
    /// Mean similarity of clustered tickers to their closest *other*
    /// centroid. Cohesion well above separation means real groupings.
    pub separation: f64,
}

/// Assign every baseline series a sector.
pub fn assign_sectors(
    calib: &MarketCalibration,
    params: &SectorParams,
    seeds: &SeedTree,
) -> SectorAssignment {
    let k = usize::from(params.count);
    let dims = calib.window_sessions as usize;

    // Unit residual vectors for clusterable tickers.
    let mut points: Vec<(usize, Vec<f64>)> = vec![];
    for (i, (t, rets)) in calib.tickers.iter().zip(&calib.daily_returns).enumerate() {
        if !matches!(t.quality, CalibrationQuality::Calibrated { .. }) {
            continue;
        }
        if let Some(v) = residual_vector(rets, &calib.market_factor, t.market_beta, dims) {
            points.push((i, v));
        }
    }

    let mut rng = seeds.stream(StreamDomain::Sector, 0);
    let (centroids, labels, iterations) = if points.len() >= k {
        kmeans(&points, k, params.max_iterations, &mut rng)
    } else {
        (vec![], vec![], 0)
    };

    let n = calib.tickers.len();
    let mut sector_of = vec![SectorId(0); n];
    let mut method = vec![SectorMethod::Random; n];
    let mut clustered = vec![false; n];
    for ((i, _), &label) in points.iter().zip(&labels) {
        sector_of[*i] = SectorId(label as u16);
        method[*i] = SectorMethod::Clustered;
        clustered[*i] = true;
    }
    for i in (0..n).filter(|&i| !clustered[i]) {
        let mut r = seeds.stream(StreamDomain::SectorAssignment, i as u32);
        sector_of[i] = SectorId(r.random_range(0..params.count));
    }

    let (cohesion, separation) = quality(&points, &labels, &centroids);

    let mut pool: Vec<&str> = SECTOR_NAME_POOL.to_vec();
    pool.shuffle(&mut seeds.stream(StreamDomain::Sector, 1));
    let names = pool.into_iter().take(k).map(str::to_owned).collect();

    SectorAssignment {
        sector_of,
        method,
        names,
        iterations,
        cohesion,
        separation,
    }
}

/// Centred, unit-length idiosyncratic return vector, or `None` if it has no
/// variation.
fn residual_vector(
    rets: &[(u32, f64)],
    market: &[Option<f64>],
    beta: f64,
    dims: usize,
) -> Option<Vec<f64>> {
    let resid: Vec<(usize, f64)> = rets
        .iter()
        .filter_map(|&(d, r)| {
            let d = d as usize;
            market.get(d).copied().flatten().map(|m| (d, r - beta * m))
        })
        .collect();
    if resid.len() < 2 {
        return None;
    }
    let mean = resid.iter().map(|x| x.1).sum::<f64>() / resid.len() as f64;
    let mut v = vec![0.0; dims];
    for (d, e) in resid {
        if d < dims {
            v[d] = e - mean;
        }
    }
    normalize(&mut v).then_some(v)
}

fn dot(a: &[f64], b: &[f64]) -> f64 {
    a.iter().zip(b).map(|(x, y)| x * y).sum()
}

/// Scale to unit length; `false` if the vector is zero.
fn normalize(v: &mut [f64]) -> bool {
    let norm = dot(v, v).sqrt();
    if norm > 0.0 && norm.is_finite() {
        v.iter_mut().for_each(|x| *x /= norm);
        true
    } else {
        false
    }
}

/// Index and value of the most similar centroid (lowest index on ties).
fn best(x: &[f64], centroids: &[Vec<f64>]) -> (usize, f64) {
    let mut best = (0, f64::NEG_INFINITY);
    for (j, c) in centroids.iter().enumerate() {
        let s = dot(x, c);
        if s > best.1 {
            best = (j, s);
        }
    }
    best
}

/// Spherical k-means with seeded k-means++ initialization.
fn kmeans(
    points: &[(usize, Vec<f64>)],
    k: usize,
    max_iterations: u32,
    rng: &mut crate::rng::SimRng,
) -> (Vec<Vec<f64>>, Vec<usize>, u32) {
    let n = points.len();
    let mut centroids: Vec<Vec<f64>> = Vec::with_capacity(k);
    centroids.push(points[rng.random_range(0..n)].1.clone());
    while centroids.len() < k {
        // Distance 1 − best similarity, sampled ∝ distance².
        let weights: Vec<f64> = points
            .iter()
            .map(|(_, x)| (1.0 - best(x, &centroids).1).max(0.0).powi(2))
            .collect();
        let total: f64 = weights.iter().sum();
        let pick = if total > 0.0 {
            let u = rng.random_range(0.0..total);
            let mut acc = 0.0;
            weights
                .iter()
                .position(|w| {
                    acc += w;
                    acc > u
                })
                .unwrap_or(n - 1)
        } else {
            rng.random_range(0..n)
        };
        centroids.push(points[pick].1.clone());
    }

    let mut labels = vec![usize::MAX; n];
    let mut iterations = 0;
    for _ in 0..max_iterations {
        iterations += 1;
        let mut changed = false;
        for (label, (_, x)) in labels.iter_mut().zip(points) {
            let (j, _) = best(x, &centroids);
            if *label != j {
                *label = j;
                changed = true;
            }
        }
        if !changed {
            break;
        }
        let dims = centroids[0].len();
        let mut sums = vec![vec![0.0; dims]; k];
        let mut counts = vec![0usize; k];
        for (&label, (_, x)) in labels.iter().zip(points) {
            counts[label] += 1;
            sums[label].iter_mut().zip(x).for_each(|(s, v)| *s += v);
        }
        for j in 0..k {
            if counts[j] > 0 && normalize(&mut sums[j]) {
                centroids[j] = std::mem::take(&mut sums[j]);
            } else {
                // Empty (or degenerate) cluster: reseed at the point worst
                // served by the current centroids.
                let worst = points
                    .iter()
                    .enumerate()
                    .map(|(i, (_, x))| (i, best(x, &centroids).1))
                    .fold((0, f64::INFINITY), |a, b| if b.1 < a.1 { b } else { a })
                    .0;
                centroids[j] = points[worst].1.clone();
            }
        }
    }
    (centroids, labels, iterations)
}

fn quality(points: &[(usize, Vec<f64>)], labels: &[usize], centroids: &[Vec<f64>]) -> (f64, f64) {
    if points.is_empty() || centroids.len() < 2 {
        return (0.0, 0.0);
    }
    let (mut own, mut other) = (0.0, 0.0);
    for ((_, x), &l) in points.iter().zip(labels) {
        own += dot(x, &centroids[l]);
        other += centroids
            .iter()
            .enumerate()
            .filter(|(j, _)| *j != l)
            .map(|(_, c)| dot(x, c))
            .fold(f64::NEG_INFINITY, f64::max);
    }
    let n = points.len() as f64;
    (own / n, other / n)
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::rng::MasterSeed;

    /// Two planted groups driven by different factors must be separated.
    #[test]
    fn kmeans_recovers_planted_groups() {
        let tree = SeedTree::new(MasterSeed(3));
        let mut noise = tree.stream(StreamDomain::Events, 0);
        let dims = 60;
        let f1: Vec<f64> = (0..dims).map(|d| ((d * 7) % 11) as f64 - 5.0).collect();
        let f2: Vec<f64> = (0..dims).map(|d| ((d * 5) % 13) as f64 - 6.0).collect();
        let mut points = vec![];
        for i in 0..40 {
            let f = if i % 2 == 0 { &f1 } else { &f2 };
            let mut v: Vec<f64> = f
                .iter()
                .map(|x| x + noise.random_range(-2.0..2.0))
                .collect();
            let m = v.iter().sum::<f64>() / dims as f64;
            v.iter_mut().for_each(|x| *x -= m);
            assert!(normalize(&mut v));
            points.push((i, v));
        }
        let (centroids, labels, _) =
            kmeans(&points, 2, 50, &mut tree.stream(StreamDomain::Sector, 0));
        for (i, &l) in labels.iter().enumerate() {
            assert_eq!(l, labels[i % 2], "point {i} misassigned");
        }
        assert_ne!(labels[0], labels[1]);
        let (cohesion, separation) = quality(&points, &labels, &centroids);
        assert!(cohesion > separation + 0.3, "{cohesion} vs {separation}");
    }

    #[test]
    fn params_validation_and_name_pool() {
        assert!(SectorParams::default().validate().is_ok());
        let too_many = SectorParams {
            count: SECTOR_NAME_POOL.len() as u16 + 1,
            ..Default::default()
        };
        assert!(too_many.validate().is_err());
        let mut names = SECTOR_NAME_POOL.to_vec();
        names.sort_unstable();
        names.dedup();
        assert_eq!(
            names.len(),
            SECTOR_NAME_POOL.len(),
            "duplicate sector names"
        );
    }
}
