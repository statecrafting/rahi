# syntax=docker/dockerfile:1.7
# One container is a complete authenticated application (spec 031 B-4).
#
# Three stages: the pinned rauthy release, taken from its published image by
# digest; the workspace built with --locked --release; and a slim runtime
# holding the two binaries, a non-root user, one volume, one port, and no
# entry point but entrypoint.sh. linux/amd64 and linux/arm64 build from this
# same file, each on its own native runner (image.yml).

# Rauthy, pinned by the digest of its multi-architecture index (spec 053
# B-2, D-15, D-30): upstream `ghcr.io/sebadob/rauthy` 0.38.4, built on hiqlite
# 0.17.0, the same hiqlite as the app store. The build refuses a binary
# whose version or hash is not the one pinned here (FR-002). Bump the image,
# the version and both hashes together, here and in the other Dockerfile;
# image.yml refuses the two files disagreeing.
ARG RAUTHY_IMAGE=ghcr.io/sebadob/rauthy:0.38.4@sha256:59681c630b6665947a28561fd25267741c6163663eb5ec7acd048bb2846fe51c
ARG RAUTHY_VERSION="rauthy 0.38.4"
ARG RAUTHY_SHA256_AMD64=d1fd51f48ef580487218e180789f4381ce6d6a797135ebe3f8815d4dd7fbe724
ARG RAUTHY_SHA256_ARM64=f8e774db1fefbb1cab7ceab09e3882de9571b1a9ee896699aae65463a9752df3
# The toolchain rust-toolchain.toml pins (spec 010 B-2).
ARG RUST_VERSION=1.100.1
# The package and binary that become the cell: the empty cell until an app
# (spec 034) names its own.
ARG RAHI_PACKAGE=rahi-cli
ARG RAHI_BIN=rahi
# The cell's static directory in this workspace, if it has one (spec 039
# B-5). It is copied to RAHI_STATIC_DIR, so the page exists where the image
# serves it; hello-cell passes apps/hello-cell/web.
ARG RAHI_STATIC_SRC=

FROM ${RAUTHY_IMAGE} AS rauthy

FROM rust:${RUST_VERSION}-bookworm AS build
ARG RAHI_PACKAGE
ARG RAHI_BIN
ARG RAHI_STATIC_SRC
WORKDIR /src
COPY . .
RUN --mount=type=cache,target=/usr/local/cargo/registry,sharing=locked \
    --mount=type=cache,target=/src/target,sharing=locked \
    cargo build --release --locked -p "${RAHI_PACKAGE}" \
    && mkdir -p /out/static \
    && cp "target/release/${RAHI_BIN}" /out/rahi \
    && if [ -n "${RAHI_STATIC_SRC}" ]; then cp -a "${RAHI_STATIC_SRC}/." /out/static/; fi

FROM debian:bookworm-slim AS runtime
RUN apt-get update \
    && apt-get install -y --no-install-recommends ca-certificates \
    && rm -rf /var/lib/apt/lists/* \
    && useradd --uid 10001 --user-group --home-dir /data --shell /usr/sbin/nologin rahi \
    && mkdir -p /data /usr/local/share/rahi/static \
    && chown rahi:rahi /data \
    && chmod 0700 /data
COPY --from=rauthy /app/rauthy /usr/local/bin/rauthy
# Spec 053 FR-002: the binary is the pinned build, by version and by hash.
ARG TARGETARCH
ARG RAUTHY_VERSION
ARG RAUTHY_SHA256_AMD64
ARG RAUTHY_SHA256_ARM64
RUN set -eu; \
    case "${TARGETARCH}" in \
      amd64) want="${RAUTHY_SHA256_AMD64}" ;; \
      arm64) want="${RAUTHY_SHA256_ARM64}" ;; \
      *) echo "no pinned rauthy hash for ${TARGETARCH}" >&2; exit 1 ;; \
    esac; \
    echo "${want}  /usr/local/bin/rauthy" | sha256sum -c -; \
    got="$(/usr/local/bin/rauthy --version)"; \
    if [ "${got}" != "${RAUTHY_VERSION}" ]; then \
      echo "rauthy --version printed '${got}', pinned '${RAUTHY_VERSION}'" >&2; exit 1; \
    fi
COPY --from=build /out/rahi /usr/local/bin/rahi
# Spec 039 B-5: the cell's page, where RAHI_STATIC_DIR says it is. Empty for
# a cell that has none, which is what the empty cell is.
COPY --from=build /out/static /usr/local/share/rahi/static
COPY docker/entrypoint.sh /usr/local/bin/entrypoint.sh
RUN chmod 0755 /usr/local/bin/entrypoint.sh /usr/local/bin/rahi /usr/local/bin/rauthy
USER rahi
WORKDIR /data
VOLUME ["/data"]
EXPOSE 8443
# Spec 040 B-12, FR-010: what the image builder knew, as OCI labels. The
# revision is the commit image.yml built; nothing reads it back into the
# binding document, and it is builder metadata, not provenance.
ARG RAHI_BUILD_REVISION=unknown
ARG RAHI_BUILD_VERSION=0.0.0-dev
ARG RAHI_BUILD_SOURCE=https://github.com/statecrafting/rahi
LABEL org.opencontainers.image.revision="${RAHI_BUILD_REVISION}" \
      org.opencontainers.image.source="${RAHI_BUILD_SOURCE}" \
      org.opencontainers.image.version="${RAHI_BUILD_VERSION}"
# Spec 040 B-5, B-12: the Rauthy source image this build packaged, for the
# binding document's `components.rauthy.image`. Declared by the build from
# the same argument it copied Rauthy from; the runtime never checks it.
ARG RAUTHY_IMAGE
ENV RAHI_DATA_DIR=/data \
    RAHI_RAUTHY_BIN=/usr/local/bin/rauthy \
    RAHI_RAUTHY_IMAGE=${RAUTHY_IMAGE} \
    RAHI_STATIC_DIR=/usr/local/share/rahi/static
ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
