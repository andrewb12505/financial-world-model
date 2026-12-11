# Engine image (technical_document.md §6): a distroless, non-root runtime
# with no shell and no package manager, and zero published ports. The engine
# only pushes outbound to the exchange.
#
# Base images are pinned by digest; bump them deliberately.

# --- build -----------------------------------------------------------------
# Same Rust as rust-toolchain.toml (1.100.1). That file is deliberately not
# copied in: it also asks for rustfmt/clippy, which a release build does not
# need and would otherwise be downloaded here.
FROM rust:1.100.1-slim-trixie@sha256:391b75c3f92c9be38199a8c5b93a4e05394f1b33e288aac99f327706f918a578 AS build
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY src ./src
RUN cargo build --release --locked --bin engine

# --- runtime ---------------------------------------------------------------
FROM gcr.io/distroless/cc-debian13:nonroot@sha256:147226966a55b5d45e282d5c504872f2b0abcc2ef2a3a7eba44f8e175f872bdd
COPY --from=build /src/target/release/engine /engine
USER nonroot
# Config (world.toml, templates, baseline) is mounted read-only at /config.
ENV FWM_CONFIG=/config/world.toml
ENTRYPOINT ["/engine"]
