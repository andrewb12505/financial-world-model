//! Engine binary — thin entrypoint around the simulation library.
//!
//! Distroless container, non-root, **zero published ports**
//! (technical_document.md §3.1, §6). Scaffold stub only: no simulation yet.

use std::process::ExitCode;

fn main() -> ExitCode {
    println!("financial-world-model engine v{}", engine::version());
    ExitCode::SUCCESS
}
