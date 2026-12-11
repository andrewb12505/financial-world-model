//! Ticks: the simulation clock advancing, and a hash chain that records it.
//!
//! One tick is one simulated hour ([`crate::clock::SimTime::next_hour`]),
//! around the full 24-hour day. Tick 0 is the world as initialized; each
//! [`TickChain::step`] advances the world by one tick
//! ([`World::advance_tick`]) and records it.
//!
//! The chain is the run's history in miniature. No copy of each tick's
//! state is kept, only its fingerprint ([`World::fingerprint`]) and a
//! running hash over every fingerprint so far:
//!
//! ```text
//! chain_0 = SHA-256(DOMAIN || state_0)
//! chain_t = SHA-256(chain_{t-1} || state_t)
//! ```
//!
//! So two runs with equal chain heads passed through the same states in
//! the same order. Any tick's state can be rebuilt by replaying from seed
//! and config (docs/technical.md §7.3); its fingerprint then checks the
//! replay against the record.

use crate::clock::SimTime;
use crate::world::{World, WorldError};
use serde::Serialize;
use sha2::{Digest, Sha256};

/// Domain separation for the first link, so a chain hash can never be
/// confused with any other SHA-256 in the system.
pub const CHAIN_DOMAIN: &[u8] = b"fwm/tick-chain/v1";

/// One tick of the record.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct TickRecord {
    /// 0 for the initialized world, then 1, 2, …
    pub tick: u64,
    /// The world's clock at this tick.
    pub at: SimTime,
    /// [`World::fingerprint`] at this tick.
    #[serde(serialize_with = "hex32")]
    pub state_sha256: [u8; 32],
    /// The chain hash through this tick.
    #[serde(serialize_with = "hex32")]
    pub chain_sha256: [u8; 32],
}

fn hex32<S: serde::Serializer>(bytes: &[u8; 32], s: S) -> Result<S::Ok, S::Error> {
    s.serialize_str(&to_hex(bytes))
}

/// Lowercase hex of a 32-byte hash.
pub fn to_hex(bytes: &[u8; 32]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

impl TickRecord {
    pub fn state_hex(&self) -> String {
        to_hex(&self.state_sha256)
    }

    pub fn chain_hex(&self) -> String {
        to_hex(&self.chain_sha256)
    }
}

/// The record of every tick of a run, from tick 0.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TickChain {
    head: TickRecord,
    records: Vec<TickRecord>,
}

/// The chain hash following `prev` (or the domain, for tick 0).
pub fn link(prev: Option<&[u8; 32]>, state: &[u8; 32]) -> [u8; 32] {
    let mut h = Sha256::new();
    h.update(prev.map_or(CHAIN_DOMAIN, |p| p.as_slice()));
    h.update(state);
    h.finalize().into()
}

impl TickChain {
    /// Record `world` as it stands as tick 0.
    pub fn start(world: &World) -> Result<Self, WorldError> {
        let state = world.fingerprint()?;
        let head = TickRecord {
            tick: 0,
            at: world.state().now,
            state_sha256: state,
            chain_sha256: link(None, &state),
        };
        Ok(Self {
            head,
            records: vec![head],
        })
    }

    /// Advance `world` by one tick and record it.
    pub fn step(&mut self, world: &mut World) -> Result<TickRecord, WorldError> {
        self.step_with(world, |_| Ok::<_, WorldError>(()))
            .map(|(record, ())| record)
    }

    /// Advance `world` by one tick, run `work` on it at the new time (e.g.
    /// emit the tick's events), then record it. The record's fingerprint
    /// covers everything `work` did, so a tick's events belong to that
    /// tick's state. If `work` fails, nothing is recorded.
    pub fn step_with<T, E: From<WorldError>>(
        &mut self,
        world: &mut World,
        work: impl FnOnce(&mut World) -> Result<T, E>,
    ) -> Result<(TickRecord, T), E> {
        world.advance_tick();
        let out = work(world)?;
        let record = self.record(world)?;
        Ok((record, out))
    }

    fn record(&mut self, world: &World) -> Result<TickRecord, WorldError> {
        let state = world.fingerprint()?;
        let record = TickRecord {
            tick: self.head.tick + 1,
            at: world.state().now,
            state_sha256: state,
            chain_sha256: link(Some(&self.head.chain_sha256), &state),
        };
        self.head = record;
        self.records.push(record);
        Ok(record)
    }

    /// The latest tick.
    pub fn head(&self) -> TickRecord {
        self.head
    }

    /// Every tick, from tick 0.
    pub fn records(&self) -> &[TickRecord] {
        &self.records
    }
}
