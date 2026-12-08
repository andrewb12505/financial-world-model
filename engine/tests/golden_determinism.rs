//! Golden determinism suite — seed → byte-identical outputs
//! (technical_document.md §7).
//!
//! Scaffold placeholder so `cargo test` is green on the baseline; the real
//! golden tests land with the simulation core.

#[test]
fn engine_version_matches_package_metadata() {
    assert_eq!(engine::version(), env!("CARGO_PKG_VERSION"));
}
