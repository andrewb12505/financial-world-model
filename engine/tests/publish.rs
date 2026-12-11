//! The push publisher against a local stand-in for the exchange's
//! ingestion endpoint: what goes over the wire, how it is signed, and how
//! delivery failures behave.

mod common;

use common::*;
use engine::clock::SimTime;
use engine::events::EventKind;
use engine::newsroom::Newsroom;
use engine::public::{self, DocumentBatch};
use engine::publish::{PublishError, Publisher, PublisherConfig, RetryPolicy, Secret};
use engine::rng::{MasterSeed, SeedTree, StreamDomain};
use engine::world::World;
use hmac::{Hmac, KeyInit, Mac};
use rand::TryRng;
use sha2::{Digest, Sha256};
use std::collections::BTreeMap;
use std::io::{BufRead, BufReader, Read, Write};
use std::net::TcpListener;
use std::sync::mpsc;
use std::time::Duration;

const TOKEN: &str = "test-token";

/// Master seed for test keys. It is unrelated to any world seed.
const KEY_SEED: MasterSeed = MasterSeed(0x6b65_7973);

/// An HMAC key for one test: hex of 32 bytes drawn from a seeded stream.
/// Each `n` gives a different key, and the same `n` always gives the same
/// key. No key material lives in the source (code scanning rightly flags
/// hard-coded keys), and the tests only need the two sides to agree. The
/// draw goes through `SeedTree` like every other random value
/// (`engine/clippy.toml`), so it works on every platform.
fn test_key(n: u32) -> String {
    let mut bytes = [0u8; 32];
    let Ok(()) = SeedTree::new(KEY_SEED)
        .stream(StreamDomain::Events, n)
        .try_fill_bytes(&mut bytes);
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

/// One request as the stand-in exchange received it.
struct Request {
    line: String,
    headers: BTreeMap<String, String>,
    body: Vec<u8>,
}

/// Serve one connection per entry of `statuses`, answering each request
/// with that status, then stop listening. Returns the endpoint URL and the
/// captured requests.
fn exchange(statuses: Vec<u16>) -> (String, mpsc::Receiver<Request>) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let url = format!(
        "http://{}/internal/v1/batches",
        listener.local_addr().unwrap()
    );
    let (tx, rx) = mpsc::channel();
    std::thread::spawn(move || {
        for status in statuses {
            let (mut stream, _) = listener.accept().unwrap();
            let mut reader = BufReader::new(stream.try_clone().unwrap());
            let mut line = String::new();
            reader.read_line(&mut line).unwrap();
            let mut headers = BTreeMap::new();
            loop {
                let mut h = String::new();
                reader.read_line(&mut h).unwrap();
                let h = h.trim_end();
                if h.is_empty() {
                    break;
                }
                let (k, v) = h.split_once(':').unwrap();
                headers.insert(k.trim().to_ascii_lowercase(), v.trim().to_owned());
            }
            let len: usize = headers["content-length"].parse().unwrap();
            let mut body = vec![0; len];
            reader.read_exact(&mut body).unwrap();
            tx.send(Request {
                line: line.trim_end().to_owned(),
                headers,
                body,
            })
            .unwrap();
            write!(
                stream,
                "HTTP/1.1 {status} X\r\nContent-Length: 0\r\nConnection: close\r\n\r\n"
            )
            .unwrap();
        }
    });
    (url, rx)
}

fn config(url: String, key: &str, attempts: u32) -> PublisherConfig {
    PublisherConfig {
        endpoint: url,
        token: Secret::new(TOKEN),
        key: Secret::new(key),
        retry: RetryPolicy {
            attempts,
            base_delay: Duration::ZERO,
            timeout: Duration::from_secs(5),
        },
    }
}

/// A world with a few events of every kind published.
fn world(dir: &std::path::Path) -> World {
    let mut w =
        World::initialize(standard_baseline(dir), &config_with_private(21, dir, 12)).unwrap();
    let gov = &mut w.state_mut().gov;
    gov.gov_workload = gov.gov_headcount + 40_000;
    let n = Newsroom::load(&templates_dir()).unwrap();
    for round in 0..3 {
        for (i, kind) in EventKind::ALL.into_iter().enumerate() {
            let at = w.state().now.add_minutes(60 * (round * 5 + i as i64));
            n.emit(&mut w, kind, at).unwrap();
        }
    }
    w
}

fn latest(w: &World) -> SimTime {
    w.state()
        .media
        .iter()
        .map(|m| m.published_at)
        .max()
        .unwrap()
}

fn received(rx: &mpsc::Receiver<Request>) -> Request {
    rx.recv_timeout(Duration::from_secs(5)).unwrap()
}

#[test]
fn delivers_a_signed_batch_of_public_documents() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let (url, rx) = exchange(vec![204]);
    let key = test_key(1);
    let mut p = Publisher::new(config(url, &key, 1));
    let as_of = latest(&w);
    assert_eq!(p.publish(&w, as_of).unwrap(), w.state().media.len());
    assert_eq!(p.acknowledged(), 1);

    let r = received(&rx);
    assert_eq!(r.line, "POST /internal/v1/batches HTTP/1.1");
    assert_eq!(r.headers["authorization"], format!("Bearer {TOKEN}"));
    assert_eq!(r.headers["content-type"], "application/json");
    assert_eq!(r.headers["x-fwm-sequence"], "1");
    // The signature covers the exact body bytes.
    let mut mac = Hmac::<Sha256>::new_from_slice(key.as_bytes()).unwrap();
    mac.update(&r.body);
    let hex = r.headers["x-fwm-signature"]
        .strip_prefix("sha256=")
        .unwrap()
        .to_owned();
    let sig: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).unwrap())
        .collect();
    mac.verify_slice(&sig).unwrap();

    // The body is exactly the public projection: strict schema, nothing
    // hidden, every page under its URL with a matching hash.
    let body = String::from_utf8(r.body).unwrap();
    let batch: DocumentBatch = serde_json::from_str(&body).unwrap();
    assert_eq!(batch.sequence, 1);
    assert_eq!(batch.as_of, as_of);
    assert_eq!(batch.documents, public::documents(&w, as_of));
    for d in &batch.documents {
        let hash: String = Sha256::digest(d.html.as_bytes())
            .iter()
            .map(|b| format!("{b:02x}"))
            .collect();
        assert_eq!(d.html_sha256, hash);
        assert!(d.url.starts_with("https://") && d.url.contains(".example/"));
    }
    for key in [
        "event_id",
        "epistemic_label",
        "template_id",
        "subjects",
        "bias_axis",
        "outlet",
    ] {
        assert!(!body.contains(&format!("\"{key}\"")), "{key} leaked");
    }
}

#[test]
fn sends_only_documents_that_are_new_and_visible() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let media = &w.state().media;
    let first = media.iter().map(|m| m.published_at).min().unwrap();
    let early = media.iter().filter(|m| m.published_at <= first).count();
    assert!(early < media.len());

    let (url, rx) = exchange(vec![204, 204]);
    let mut p = Publisher::new(config(url, &test_key(2), 1));
    assert_eq!(p.publish(&w, first).unwrap(), early);
    assert_eq!(p.publish(&w, latest(&w)).unwrap(), media.len() - early);
    // Nothing new: no request at all (the stand-in has stopped listening).
    assert_eq!(p.publish(&w, latest(&w)).unwrap(), 0);
    assert_eq!(p.acknowledged(), 2);

    let a: DocumentBatch = serde_json::from_slice(&received(&rx).body).unwrap();
    let b: DocumentBatch = serde_json::from_slice(&received(&rx).body).unwrap();
    assert_eq!((a.sequence, b.sequence), (1, 2));
    assert!(a.documents.iter().all(|d| d.published_at <= first));
    assert!(
        a.documents
            .iter()
            .all(|d| b.documents.iter().all(|e| e.document_id != d.document_id))
    );
}

#[test]
fn transient_failures_are_retried_and_resent_unchanged() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let (url, rx) = exchange(vec![500, 503, 204]);
    let mut p = Publisher::new(config(url, &test_key(3), 2));
    let as_of = latest(&w);
    match p.publish(&w, as_of) {
        Err(PublishError::Undelivered {
            sequence: 1,
            attempts: 2,
            ..
        }) => {}
        other => panic!("{other:?}"),
    }
    assert_eq!(p.acknowledged(), 0);
    // The next call re-sends the same batch under the same sequence.
    assert_eq!(p.publish(&w, as_of).unwrap(), w.state().media.len());
    let bodies: Vec<Vec<u8>> = (0..3).map(|_| received(&rx).body).collect();
    assert!(bodies.iter().all(|b| b == &bodies[0]));
    assert_eq!(p.acknowledged(), 1);
}

#[test]
fn rejections_fail_at_once() {
    let dir = tempfile::tempdir().unwrap();
    let w = world(dir.path());
    let (url, rx) = exchange(vec![401, 204]);
    let mut p = Publisher::new(config(url, &test_key(4), 3));
    match p.publish(&w, latest(&w)) {
        Err(PublishError::Rejected {
            sequence: 1,
            status: 401,
        }) => {}
        other => panic!("{other:?}"),
    }
    received(&rx);
    assert!(rx.recv_timeout(Duration::from_millis(300)).is_err());
}

#[test]
fn configuration_comes_from_the_environment() {
    let env = |pairs: &[(&str, String)]| {
        let map: BTreeMap<String, String> = pairs
            .iter()
            .map(|(k, v)| ((*k).to_owned(), v.clone()))
            .collect();
        move |k: &str| map.get(k).cloned()
    };
    let url = (
        "FWM_EXCHANGE_INGEST_URL",
        "http://exchange:8080/in".to_owned(),
    );
    let token = ("FWM_PUBLISH_TOKEN", TOKEN.to_owned());
    let secret_key = test_key(5);
    let key = ("FWM_PUBLISH_KEY", secret_key.clone());

    // No endpoint: publishing is off.
    assert!(
        PublisherConfig::from_lookup(env(&[token.clone(), key.clone()]))
            .unwrap()
            .is_none()
    );
    let cfg = PublisherConfig::from_lookup(env(&[url.clone(), token.clone(), key.clone()]))
        .unwrap()
        .unwrap();
    assert_eq!(cfg.endpoint, "http://exchange:8080/in");
    // Secrets never print.
    let shown = format!("{cfg:?}");
    assert!(
        !shown.contains(TOKEN) && !shown.contains(&secret_key),
        "{shown}"
    );

    // A secret file wins over the plain variable.
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("key");
    let file_key = test_key(6);
    std::fs::write(&file, format!("{file_key}\n")).unwrap();
    let cfg = PublisherConfig::from_lookup(env(&[
        url.clone(),
        token.clone(),
        key.clone(),
        ("FWM_PUBLISH_KEY_FILE", file.display().to_string()),
    ]))
    .unwrap()
    .unwrap();
    assert_eq!(
        engine::publish::signature(&cfg.key, b"x").unwrap(),
        engine::publish::signature(&Secret::new(file_key.as_str()), b"x").unwrap()
    );

    // Missing or weak secrets, or a non-HTTP endpoint, are errors whose
    // messages carry no secret.
    for bad in [
        vec![url.clone(), key.clone()],
        vec![url.clone(), token.clone()],
        vec![
            url.clone(),
            token.clone(),
            ("FWM_PUBLISH_KEY", secret_key[..16].to_owned()),
        ],
        vec![
            ("FWM_EXCHANGE_INGEST_URL", "exchange:8080".into()),
            token.clone(),
            key.clone(),
        ],
        vec![
            ("FWM_EXCHANGE_INGEST_URL", "https://exchange:8080/in".into()),
            token.clone(),
            key.clone(),
        ],
    ] {
        let err = PublisherConfig::from_lookup(env(&bad)).unwrap_err();
        let msg = err.to_string();
        assert!(matches!(err, PublishError::Config(_)), "{msg}");
        assert!(
            !msg.contains(TOKEN) && !msg.contains(&secret_key) && !msg.contains(&secret_key[..16])
        );
    }
}
