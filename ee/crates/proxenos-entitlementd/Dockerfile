# syntax=docker/dockerfile:1

# The entitlement service's deployable (byzantion/10.4; ADR 0028 + Amendment 03
# — the service is self-hostable, so it ships as an image anyone can build).
#
# BUILD CONTEXT IS THE REPO ROOT, not this directory:
#
#   docker build -f ee/crates/proxenos-entitlementd/Dockerfile -t proxenos-entitlementd .
#
# `ee/` is its own Cargo workspace, but it depends on the AGPL
# `proxenos-mesh-cert` BY PATH — the one allowed edge direction (ADR 0010) —
# and that crate inherits version/license/edition from the ROOT workspace
# manifest. So the build needs the root `Cargo.toml`, that one crate, and
# `ee/`; nothing else in the tree. The repo's `.dockerignore` narrows the
# context to exactly those paths.

# The builder tracks the repo's `stable` pin (rust-toolchain.toml) rather than
# a version tag: the shipped artifact is the runtime layer below, which IS
# digest-pinned, and a hardcoded patch version here would only drift out of
# lockstep with the toolchain the acceptance gate actually runs.
FROM docker.io/library/rust:slim-trixie AS build
WORKDIR /src

# Listed path by path rather than `COPY . .` so an accidental widening of what
# the commercial image pulls in shows up as a diff right here.
COPY Cargo.toml Cargo.lock ./
COPY crates/proxenos-mesh-cert crates/proxenos-mesh-cert
COPY ee/Cargo.toml ee/Cargo.lock ee/
COPY ee/crates ee/crates

# `--locked` because `ee/Cargo.lock` is committed and the deploy must build the
# resolved graph the gate tested, never a fresher one. Only the registry is a
# cache mount, never `ee/target`: Cargo goes by file times, so a target folder
# kept from a newer commit's build can pass that program off as an older one's.
RUN --mount=type=cache,target=/usr/local/cargo/registry \
    cargo build --manifest-path ee/Cargo.toml --release --locked \
 && cp ee/target/release/proxenos-entitlementd /usr/local/bin/proxenos-entitlementd

# The house-pinned Debian base: pinned by digest, never by tag, so the shipped
# layer is the reviewed one. The guests' base in assets/ has a pin of its own.
# This one moves with this server's own updates, so the two can differ.
FROM docker.io/library/debian:trixie-slim@sha256:faa19aad47c2bab02ff384beff2e98af8a452d6a089015a639b502e123d48979 AS runtime

# The ONLY runtime dependency is the CA bundle, for the outbound App Store
# Server API calls: rustls means no OpenSSL, and sqlx's bundled SQLite means no
# libsqlite3. Nothing else is installed — no shell tooling, no curl.
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && rm -rf /var/lib/apt/lists/*

# Non-root, with a FIXED uid because it is load-bearing outside this file: the
# issuer key is a bind mount that must be owned by this uid and mode 0600, or
# the loader refuses it (see compose.yaml, and the README's deploy runbook).
RUN useradd --system --uid 10001 --user-group --home-dir /var/lib/proxenos \
      --shell /usr/sbin/nologin entitlementd \
 && install -d -o entitlementd -g entitlementd -m 0700 /var/lib/proxenos

COPY --from=build /usr/local/bin/proxenos-entitlementd /usr/local/bin/proxenos-entitlementd

USER entitlementd
WORKDIR /var/lib/proxenos

# Loopback would be wrong here — the container's own network namespace is the
# isolation boundary, and the front proxy is what faces the internet. There is
# no TLS at this listener by design (see the deploy runbook).
EXPOSE 8650
ENV PROXENOS_ENTITLEMENT_LISTEN=0.0.0.0:8650 \
    PROXENOS_ENTITLEMENT_DB=/var/lib/proxenos/entitlement.db \
    PROXENOS_ENTITLEMENT_ISSUER_KEY_FILE=/etc/proxenos/issuer.key

# No HEALTHCHECK: it would mean installing curl into an image whose whole point
# is carrying nothing. The front proxy polls /healthz instead.
ENTRYPOINT ["proxenos-entitlementd"]
CMD ["serve"]
