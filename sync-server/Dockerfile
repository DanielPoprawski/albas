FROM rust:1-slim AS build
# Built from the repo root (see Dockerfile.dockerignore): `albas-mcp` is a
# path dependency at ../mcp, so the two crates keep their relative layout.
WORKDIR /build/sync-server
# rusqlite's "bundled" feature compiles SQLite from source, so cc is required.
# webauthn-rs pulls in openssl-sys, which needs pkg-config and the OpenSSL headers.
RUN apt-get update && apt-get install -y --no-install-recommends gcc libc6-dev pkg-config libssl-dev \
    && rm -rf /var/lib/apt/lists/*
# Cargo.lock is copied and --locked enforced so your friend's build resolves the
# same dependency versions that were tested here.
COPY mcp/Cargo.toml /build/mcp/Cargo.toml
COPY mcp/src /build/mcp/src
COPY sync-server/Cargo.toml sync-server/Cargo.lock ./
COPY sync-server/src ./src
RUN cargo build --release --locked

FROM debian:bookworm-slim
# sqlite3 is for operators: `scripts/admin.sh --sql` opens the live database
# read-only inside the container (the image has no curl/psql-style client
# otherwise). Everything else the CLI needs is in the binary itself.
RUN apt-get update && apt-get install -y --no-install-recommends ca-certificates libssl3 sqlite3 \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --system --uid 10001 albas \
    && mkdir -p /data && chown albas /data
COPY --from=build /build/sync-server/target/release/albas-sync /usr/local/bin/albas-sync
USER albas
VOLUME ["/data"]
EXPOSE 8787
ENV ALBAS_SYNC_DB=/data/albas-sync.db \
    ALBAS_SYNC_ADDR=0.0.0.0:8787
CMD ["albas-sync"]
