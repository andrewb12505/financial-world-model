//! Outbound publishing: the engine **pushes** what it publishes to the
//! exchange (technical_document.md §3.1).
//!
//! The engine opens no inbound port. A [`Publisher`] collects the documents
//! that have become visible since its last delivery, wraps them in a
//! [`DocumentBatch`] (a sealed [`Publishable`](crate::public::Publishable),
//! so nothing hidden can be serialized), signs the exact request body and
//! POSTs it to the exchange's ingestion endpoint. Building the exchange side
//! is not part of this module; this is the contract it receives.
//!
//! # Wire contract
//!
//! `POST {endpoint}` with body = the batch's JSON ([`public::to_json`]) and
//! headers:
//!
//! | Header | Value |
//! |---|---|
//! | `Content-Type` | `application/json` |
//! | `Authorization` | `Bearer {token}` |
//! | `X-FWM-Signature` | `sha256={hex HMAC-SHA256(key, body)}` |
//! | `X-FWM-Sequence` | the batch's `sequence` |
//!
//! The receiver verifies the token and the signature over the raw body
//! before parsing, rejects unknown fields, and acknowledges with any 2xx.
//! `sequence` starts at 1 and rises by one per acknowledged batch. A batch
//! that was not acknowledged is re-sent **unchanged under the same
//! sequence** (its documents may have arrived), so a repeated sequence with
//! the same body is a duplicate, not new data.
//!
//! # Delivery
//!
//! Transport errors, 5xx and 429 are retried with exponential backoff
//! ([`RetryPolicy`]); other statuses (auth, validation) fail at once.
//! Publishing never touches world state or any RNG stream, so it cannot
//! affect determinism.
//!
//! # Configuration
//!
//! Deployment settings, not world settings, so they come from the
//! environment rather than `world.toml` (whose hash identifies a world):
//!
//! | Variable | Meaning |
//! |---|---|
//! | `FWM_EXCHANGE_INGEST_URL` | Full `http://` ingestion URL; unset = publishing off |
//! | `FWM_PUBLISH_TOKEN` / `FWM_PUBLISH_TOKEN_FILE` | Bearer token |
//! | `FWM_PUBLISH_KEY` / `FWM_PUBLISH_KEY_FILE` | HMAC key, ≥ 32 bytes |
//!
//! The `_FILE` forms read a docker secret; they win over the plain forms.
//! Secrets are never logged or included in errors.
//!
//! The engine is built without TLS (`ureq` without default features): it
//! only talks to the exchange over the compose stack's internal network,
//! where the HMAC signature and bearer token provide authenticity.

use crate::clock::SimTime;
use crate::ids::MediaId;
use crate::public::{self, DocumentBatch};
use crate::world::World;
use hmac::{Hmac, KeyInit, Mac};
use sha2::Sha256;
use std::collections::BTreeSet;
use std::fmt;
use std::time::Duration;

/// Minimum HMAC key length in bytes (the SHA-256 output size).
pub const MIN_KEY_BYTES: usize = 32;

/// Publishing failures. Messages never contain secrets.
#[derive(Debug, thiserror::Error)]
pub enum PublishError {
    #[error("publisher configuration: {0}")]
    Config(String),
    #[error("serializing batch: {0}")]
    Serialize(#[from] serde_json::Error),
    #[error("exchange rejected batch {sequence} with HTTP {status}")]
    Rejected { sequence: u64, status: u16 },
    #[error("delivering batch {sequence} failed after {attempts} attempts: {reason}")]
    Undelivered {
        sequence: u64,
        attempts: u32,
        reason: String,
    },
}

/// A secret value: usable, but never printed.
#[derive(Clone, PartialEq, Eq)]
pub struct Secret(String);

impl Secret {
    pub fn new(value: impl Into<String>) -> Self {
        Self(value.into())
    }
    fn expose(&self) -> &str {
        &self.0
    }
}

impl fmt::Debug for Secret {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str("Secret(<redacted>)")
    }
}

/// How undelivered batches are retried.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct RetryPolicy {
    /// Total attempts per batch, ≥ 1.
    pub attempts: u32,
    /// Delay before the second attempt; doubles after each failure.
    pub base_delay: Duration,
    /// Per-request timeout.
    pub timeout: Duration,
}

impl Default for RetryPolicy {
    fn default() -> Self {
        Self {
            attempts: 4,
            base_delay: Duration::from_millis(250),
            timeout: Duration::from_secs(10),
        }
    }
}

/// Where and how to publish.
#[derive(Clone, Debug)]
pub struct PublisherConfig {
    /// The exchange's ingestion URL.
    pub endpoint: String,
    pub token: Secret,
    pub key: Secret,
    pub retry: RetryPolicy,
}

impl PublisherConfig {
    /// Read the configuration from the process environment; `Ok(None)` when
    /// `FWM_EXCHANGE_INGEST_URL` is unset (publishing off).
    pub fn from_env() -> Result<Option<Self>, PublishError> {
        Self::from_lookup(|k| std::env::var(k).ok())
    }

    /// [`from_env`](Self::from_env) with an injectable variable lookup.
    pub fn from_lookup(
        lookup: impl Fn(&str) -> Option<String>,
    ) -> Result<Option<Self>, PublishError> {
        let Some(endpoint) = lookup("FWM_EXCHANGE_INGEST_URL").filter(|v| !v.trim().is_empty())
        else {
            return Ok(None);
        };
        let endpoint = endpoint.trim().to_owned();
        // The engine is built without TLS: it only ever talks to the
        // exchange inside the compose network.
        if !endpoint.starts_with("http://") {
            return Err(PublishError::Config(
                "FWM_EXCHANGE_INGEST_URL must be an http:// URL (no TLS support)".into(),
            ));
        }
        let secret = |name: &str| -> Result<Secret, PublishError> {
            let file_var = format!("{name}_FILE");
            let value = match lookup(&file_var) {
                Some(path) => std::fs::read_to_string(path.trim())
                    .map_err(|e| PublishError::Config(format!("reading {file_var}: {e}")))?,
                None => lookup(name).unwrap_or_default(),
            };
            let value = value.trim();
            if value.is_empty() {
                return Err(PublishError::Config(format!(
                    "{name} (or {file_var}) is required when publishing"
                )));
            }
            Ok(Secret::new(value))
        };
        let token = secret("FWM_PUBLISH_TOKEN")?;
        let key = secret("FWM_PUBLISH_KEY")?;
        if key.expose().len() < MIN_KEY_BYTES {
            return Err(PublishError::Config(format!(
                "FWM_PUBLISH_KEY must be at least {MIN_KEY_BYTES} bytes"
            )));
        }
        Ok(Some(Self {
            endpoint,
            token,
            key,
            retry: RetryPolicy::default(),
        }))
    }
}

/// `sha256=` + lowercase hex HMAC-SHA256 of `body` under `key`: the value
/// of the `X-FWM-Signature` header.
pub fn signature(key: &Secret, body: &[u8]) -> Result<String, PublishError> {
    let mut mac = Hmac::<Sha256>::new_from_slice(key.expose().as_bytes())
        .map_err(|_| PublishError::Config("invalid HMAC key".into()))?;
    mac.update(body);
    let hex: String = mac
        .finalize()
        .into_bytes()
        .iter()
        .map(|b| format!("{b:02x}"))
        .collect();
    Ok(format!("sha256={hex}"))
}

/// Pushes newly visible documents to the exchange.
pub struct Publisher {
    config: PublisherConfig,
    agent: ureq::Agent,
    /// Sequence of the last acknowledged batch (0 before the first).
    acknowledged: u64,
    /// Documents already delivered.
    sent: BTreeSet<MediaId>,
}

impl Publisher {
    pub fn new(config: PublisherConfig) -> Self {
        let agent = ureq::Agent::config_builder()
            .timeout_global(Some(config.retry.timeout))
            .http_status_as_error(false)
            .build()
            .into();
        Self {
            config,
            agent,
            acknowledged: 0,
            sent: BTreeSet::new(),
        }
    }

    /// Sequence of the last acknowledged batch (0 before the first).
    pub fn acknowledged(&self) -> u64 {
        self.acknowledged
    }

    /// Push every document published at or before `as_of` that has not been
    /// delivered yet, as one batch. Returns how many documents were sent;
    /// with none pending, no request is made. On error nothing is marked
    /// delivered, so the next call re-sends the same batch.
    pub fn publish(&mut self, world: &World, as_of: SimTime) -> Result<usize, PublishError> {
        let documents: Vec<_> = public::documents(world, as_of)
            .into_iter()
            .filter(|d| !self.sent.contains(&d.document_id))
            .collect();
        if documents.is_empty() {
            return Ok(0);
        }
        let batch = DocumentBatch {
            sequence: self.acknowledged + 1,
            as_of,
            documents,
        };
        let body = public::to_json(&batch)?;
        self.deliver(batch.sequence, &body)?;
        self.acknowledged = batch.sequence;
        self.sent
            .extend(batch.documents.iter().map(|d| d.document_id));
        Ok(batch.documents.len())
    }

    /// POST `body` until acknowledged, retrying transient failures.
    fn deliver(&self, sequence: u64, body: &str) -> Result<(), PublishError> {
        let signature = signature(&self.config.key, body.as_bytes())?;
        let retry = self.config.retry;
        let attempts = retry.attempts.max(1);
        let mut delay = retry.base_delay;
        let mut reason = String::new();
        for attempt in 1..=attempts {
            if attempt > 1 {
                std::thread::sleep(delay);
                delay = delay.saturating_mul(2);
            }
            let result = self
                .agent
                .post(&self.config.endpoint)
                .header(
                    "Authorization",
                    format!("Bearer {}", self.config.token.expose()),
                )
                .header("X-FWM-Signature", &signature)
                .header("X-FWM-Sequence", sequence.to_string())
                .content_type("application/json")
                .send(body.as_bytes());
            match result {
                Ok(response) => {
                    let status = response.status().as_u16();
                    if (200..300).contains(&status) {
                        return Ok(());
                    }
                    if !(status >= 500 || status == 429) {
                        return Err(PublishError::Rejected { sequence, status });
                    }
                    reason = format!("HTTP {status}");
                }
                // ureq errors describe the connection, never the headers.
                Err(e) => reason = e.to_string(),
            }
        }
        Err(PublishError::Undelivered {
            sequence,
            attempts,
            reason,
        })
    }
}
