//! Identifier newtypes shared across schema sections.
//!
//! Dense integer ids (`TickerId`, `CorpId`, …) are **internal**: they index
//! engine arrays and must never appear in published artifacts. The public
//! world refers to companies by [`Symbol`] (or name, for private firms) and
//! to publications by [`MediaId`], which is drawn from its own counter so it
//! cannot be correlated with ground-truth [`EventId`]s.

use serde::{Deserialize, Serialize};
use std::fmt;

/// Dense index of a ticker in [`crate::market::MarketState`]. Internal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct TickerId(pub u32);

/// Corporation identifier; stable for a corporation's whole life
/// (private → IPO → public → delisted). Internal.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct CorpId(pub u32);

/// Sector classification id. Public (the schema marks `sector_id` public).
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct SectorId(pub u16);

/// Ground-truth event identifier. Internal: links a shock to the
/// publications it caused, which is exactly what the agent must not see.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct EventId(pub u64);

/// Publication identifier. Public: an article/post id as a news feed would
/// show it. Allocated independently of [`EventId`].
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct MediaId(pub u64);

/// Government contract identifier.
#[derive(Clone, Copy, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(transparent)]
pub struct ContractId(pub u64);

/// An exchange ticker symbol as displayed publicly, e.g. `AAPL`.
///
/// Restricted to `A–Z`, `0–9`, `-`, `.` and `_` (the baseline's alphabet).
/// Baseline symbols are the source ticker with its `.US` market suffix
/// removed; see [`crate::baseline`].
#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord, Hash, Serialize, Deserialize)]
#[serde(try_from = "String", into = "String")]
pub struct Symbol(String);

impl Symbol {
    pub fn new(s: &str) -> Option<Self> {
        let ok = !s.is_empty()
            && s.len() <= 16
            && s.bytes()
                .all(|b| b.is_ascii_uppercase() || b.is_ascii_digit() || b"-._".contains(&b));
        ok.then(|| Self(s.to_owned()))
    }

    pub fn as_str(&self) -> &str {
        &self.0
    }
}

impl fmt::Display for Symbol {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(&self.0)
    }
}

impl TryFrom<String> for Symbol {
    type Error = String;
    fn try_from(s: String) -> Result<Self, String> {
        Symbol::new(&s).ok_or_else(|| format!("invalid symbol {s:?}"))
    }
}

impl From<Symbol> for String {
    fn from(s: Symbol) -> String {
        s.0
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn symbol_validation() {
        assert!(Symbol::new("AAPL").is_some());
        assert!(Symbol::new("BRK-B").is_some());
        assert!(Symbol::new("aapl").is_none());
        assert!(Symbol::new("").is_none());
        assert!(Symbol::new("AA PL").is_none());
    }
}
