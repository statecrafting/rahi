# syntax=docker/dockerfile:1.7
# The runtime a cell is built on (spec 039 B-4).
#
# This is `docker/Dockerfile`'s runtime stage on its own: the pinned rauthy,
# a non-root user, `/data`, the entrypoint, and no cell. A cell in another
# repository builds its own binary and lands on top of this image:
#
#   FROM ghcr.io/statecrafting/rahi-runtime:0.1.0
#   COPY --from=build /out/my-cell /usr/local/bin/rahi
#   COPY web/ /usr/local/share/rahi/static/
#
# The binary is always `/usr/local/bin/rahi`, whatever the cell's package
# calls it, because the entrypoint names that path. The static directory is
# already declared by `RAHI_STATIC_DIR` (spec 039 B-5), so a page dropped
# there is served and a cell with no page leaves it empty.
#
# The two files are kept in step by `image.yml`, which refuses a build whose
# pinned rauthy differs between them.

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

FROM ${RAUTHY_IMAGE} AS rauthy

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
COPY docker/entrypoint.sh /usr/local/bin/entrypoint.sh
RUN chmod 0755 /usr/local/bin/entrypoint.sh /usr/local/bin/rauthy
USER rahi
WORKDIR /data
VOLUME ["/data"]
EXPOSE 8443
# Spec 040 B-5, B-12: the Rauthy source image this build packaged, for the
# binding document's `components.rauthy.image`. Declared by the build from
# the same argument it copied Rauthy from; the runtime never checks it.
ARG RAUTHY_IMAGE
ENV RAHI_DATA_DIR=/data \
    RAHI_RAUTHY_BIN=/usr/local/bin/rauthy \
    RAHI_RAUTHY_IMAGE=${RAUTHY_IMAGE} \
    RAHI_STATIC_DIR=/usr/local/share/rahi/static
ENTRYPOINT ["/usr/local/bin/entrypoint.sh"]
