//! Schema §4 — Political, Legislative & Government Operations
//! (`PoliticsState`, `GovState`).
//!
//! **All hidden state.** Citizens learn about polls, election results,
//! enacted policy and contract awards from documents the engine renders
//! (news coverage, official notices; see [`crate::render`]), never as
//! structured data.
//!
//! | schema field | here | how the public learns of it |
//! |---|---|---|
//! | `voter_lean` | [`PoliticsState::voter_lean`] | never; polls are noisy readings |
//! | `voter_turnout` | [`PoliticsState::voter_turnout`] | never; polls and results |
//! | `polling_estimate & moe` | [`Poll`] | poll write-ups |
//! | `executive_party` | [`PoliticsState::executive_party`] | election coverage |
//! | `congress_seats_a / b` | [`CongressSeats`] | election coverage |
//! | `corp_tax_rate` | [`GovState::corp_tax_rate`] | legislative coverage, official notices |
//! | `sector_subsidies` | [`GovState::sector_subsidies`] | legislative coverage |
//! | `gov_headcount` | [`GovState::gov_headcount`] | never directly |
//! | `gov_staffing_deficit` | [`GovState::staffing_deficit`] (derived) | RFP notices, coverage |
//! | `active_contracts` | [`Contract`] | award notices |
//!
//! Added: `gov_workload` (the deficit is defined as workload minus headcount,
//! so workload must exist), contract ids and award times, and the poll's
//! publication time. `Map<u16, f64>` is a `BTreeMap` so iteration order is
//! deterministic.

use crate::clock::SimTime;
use crate::ids::{ContractId, CorpId, SectorId};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;

/// The two parties. On every alignment/lean axis Party A is −1, Party B +1.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Serialize, Deserialize)]
pub enum Party {
    PartyA,
    PartyB,
}

impl Party {
    /// The party's name as documents print it.
    pub fn name(self) -> &'static str {
        match self {
            Party::PartyA => "Party A",
            Party::PartyB => "Party B",
        }
    }

    /// The party a lean value favours (ties go to Party A).
    pub fn favoured_by(lean: f64) -> Self {
        if lean > 0.0 {
            Party::PartyB
        } else {
            Party::PartyA
        }
    }
}

/// A published poll: noisy, lagged readings of the latent electorate.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
pub struct Poll {
    /// Estimated lean, `[-1, 1]`.
    pub lean_estimate: f64,
    /// Estimated turnout, `[0, 1]`.
    pub turnout_estimate: f64,
    /// Margin of error on `lean_estimate` (same units).
    pub margin_of_error: f64,
    pub published_at: SimTime,
}

/// Seats per party in the single modelled chamber.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct CongressSeats {
    pub party_a: u16,
    pub party_b: u16,
}

impl CongressSeats {
    pub fn total(self) -> u16 {
        self.party_a + self.party_b
    }

    pub fn majority(self) -> Option<Party> {
        match self.party_a.cmp(&self.party_b) {
            std::cmp::Ordering::Greater => Some(Party::PartyA),
            std::cmp::Ordering::Less => Some(Party::PartyB),
            std::cmp::Ordering::Equal => None,
        }
    }
}

/// Electorate and elected offices (schema §4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PoliticsState {
    /// P_t: latent partisan preference, Party A (−1) … Party B (+1).
    /// Internal.
    pub voter_lean: f64,
    /// V_t: participating voter fraction (≈0.85). Internal.
    pub voter_turnout: f64,
    /// Most recent published poll.
    pub latest_poll: Option<Poll>,
    /// Holder of the presidency (changes at 4-year inaugurations).
    pub executive_party: Party,
    /// Chamber split (changes at 2-year elections).
    pub congress: CongressSeats,
}

/// A government contract (schema §4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct Contract {
    pub contract_id: ContractId,
    /// Awardee.
    pub corp_id: CorpId,
    pub sector_id: SectorId,
    /// Total award value, USD.
    pub dollar_value: f64,
    pub duration_days: u32,
    pub awarded_at: SimTime,
}

/// Fiscal policy and government operations (schema §4).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct GovState {
    /// τ_corp: enacted federal corporate tax rate; changes only when a bill
    /// passes.
    pub corp_tax_rate: f64,
    /// Enacted per-sector credit (+) or burden (−), as a rate.
    pub sector_subsidies: BTreeMap<SectorId, f64>,
    /// Government employees. Internal.
    pub gov_headcount: u32,
    /// Administrative workload, in headcount-equivalents. Internal.
    pub gov_workload: u32,
    /// Awarded, unexpired contracts.
    pub active_contracts: Vec<Contract>,
}

impl GovState {
    /// Shortfall of headcount against workload as a fraction of workload,
    /// `[0, 1]` (0 when fully staffed); a positive deficit
    /// is what triggers outsourcing RFPs.
    pub fn staffing_deficit(&self) -> f64 {
        if self.gov_workload == 0 {
            return 0.0;
        }
        let short = f64::from(self.gov_workload.saturating_sub(self.gov_headcount));
        short / f64::from(self.gov_workload)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn staffing_deficit_is_a_bounded_fraction() {
        let mut g = GovState {
            corp_tax_rate: 0.21,
            sector_subsidies: BTreeMap::new(),
            gov_headcount: 900,
            gov_workload: 1000,
            active_contracts: vec![],
        };
        assert!((g.staffing_deficit() - 0.1).abs() < 1e-12);
        g.gov_headcount = 1200;
        assert_eq!(g.staffing_deficit(), 0.0);
        g.gov_workload = 0;
        assert_eq!(g.staffing_deficit(), 0.0);
    }

    #[test]
    fn party_conventions() {
        assert_eq!(Party::favoured_by(-0.2), Party::PartyA);
        assert_eq!(Party::favoured_by(0.2), Party::PartyB);
        let c = CongressSeats {
            party_a: 220,
            party_b: 215,
        };
        assert_eq!(c.majority(), Some(Party::PartyA));
        assert_eq!(c.total(), 435);
    }
}
