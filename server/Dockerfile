# Server image (distribution design D2): web assets, auditable release build, Debian runtime.
# Build from the repository root: docker build -f server/Dockerfile .
# Base images are pinned by digest; `scripts/check-deploy.py` enforces it.

FROM node:26.14.0-trixie-slim@sha256:0266f6c9d930c7e62881a56f737231ea23fc02b0e96703da0784a09032f71389 AS web
RUN apt-get update \
 && apt-get install -y --no-install-recommends make \
 && rm -rf /var/lib/apt/lists/*
WORKDIR /src
COPY . .
# A missing or broken bundle fails the build instead of shipping without it (MVP reconciliation F24).
ENV STUBE_WEB_REQUIRED=1
# hadolint ignore=SC2016
RUN npm install --global "pnpm@$(node -p 'require("./package.json").packageManager.split("@")[1]')" \
 && make web \
 && pnpm --recursive licenses list --prod --json > /tmp/npm-licenses.json \
 && node -e ' \
      const byLicense = JSON.parse(require("fs").readFileSync("/tmp/npm-licenses.json", "utf8")); \
      const lines = Object.values(byLicense).flat().flatMap((p) => p.versions.map((v) => `${p.name} ${v} ${p.license}`)); \
      console.log([...new Set(lines)].sort().join("\n"));' > /src/npm-third-party.txt \
 && find . -name node_modules -prune -exec rm -rf {} +

# The workspace with every source emptied. It changes only with a manifest, the lock file or a
# crate's targets, so the layer of compiled dependencies below outlives a change to our code.
FROM rust:1.100.1-trixie@sha256:81a87d0b3d296888fc77f27fa8cd09a17b211a77f029254cbd6e67d148ec4539 AS manifests
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY server server
# `search_latency` stays because its manifest names it; cargo refuses a manifest without the file.
RUN find server -type f ! -name Cargo.toml ! -path 'server/crates/*/build.rs' \
      ! -path '*/src/lib.rs' ! -path '*/src/main.rs' ! -path '*/src/bin/*.rs' \
      ! -path server/crates/stube/tests/search_latency.rs -delete \
 && find server -type f -name '*.rs' -exec sh -c 'for f; do echo "fn main() { }" > "$f"; done' _ {} + \
 && find server -type d -empty -delete

FROM rust:1.100.1-trixie@sha256:81a87d0b3d296888fc77f27fa8cd09a17b211a77f029254cbd6e67d148ec4539 AS build
SHELL ["/bin/bash", "-o", "pipefail", "-c"]
ARG CARGO_AUDITABLE_VERSION=0.7.8
# The image's toolchain, not the `stable` that rust-toolchain.toml would download;
# the web flag makes a missing bundle a compile error here too.
ENV RUSTUP_TOOLCHAIN=1.100.1 \
    STUBE_WEB_REQUIRED=1
RUN cargo install cargo-auditable --locked --version "${CARGO_AUDITABLE_VERSION}"
WORKDIR /src
# The same packages as below, so that the dependencies get the same features. Our emptied crates
# are cleaned out: cargo compares times and could take one for the real crate.
COPY --from=manifests /src /src
RUN cargo auditable build --release --locked -p stube -p stube-photos-sandbox -p stube-document-text \
 && find server/crates -mindepth 1 -maxdepth 1 -printf '-p %f\n' | xargs cargo clean --release --locked
COPY --from=web /src /src
RUN cargo auditable build --release --locked -p stube -p stube-photos-sandbox -p stube-document-text \
 && install -D -m 0755 target/release/stube /out/stube \
 && install -D -m 0755 target/release/stube-photos-sandbox /out/stube-photos-sandbox \
 && install -D -m 0755 target/release/stube-document-text /out/stube-document-text \
 && strip /out/stube \
 && { echo "# Third-party components of the Stube server image: name version license."; \
      echo; echo "## Rust crates"; \
      { cargo tree --locked -p stube -e normal,build --prefix none --format '{p} {l}'; \
        cargo tree --locked -p stube-photos-sandbox -e normal,build --prefix none --format '{p} {l}'; \
        cargo tree --locked -p stube-document-text -e normal,build --prefix none --format '{p} {l}'; } \
        | grep -v ' (/src' | sed 's/ v\([0-9]\)/ \1/' | sort -u; \
      echo; echo "## npm packages"; \
      cat npm-third-party.txt; } > /out/THIRD-PARTY.txt \
 && rm -rf target

FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0 AS runtime
# Equals [database] major in deploy/image/versions.toml (checked by scripts/check-deploy.py).
ARG PG_MAJOR=19
ARG VERSION=dev
ARG REVISION=unknown
ARG SOURCE_URL=https://github.com/cedricziel/stube
COPY deploy/image/runtime-packages.txt /tmp/runtime-packages.txt
# Trixie's default repository does not carry the matching PostgreSQL client major.
ADD --checksum=sha256:0144068502a1eddd2a0280ede10ef607d1ec592ce819940991203941564e8e76 https://www.postgresql.org/media/keys/ACCC4CF8.asc /usr/share/postgresql-common/pgdg/apt.postgresql.org.asc
# The package list is split into words on purpose.
# hadolint ignore=SC2046
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates \
 && update-ca-certificates \
 && install -d /usr/share/postgresql-common/pgdg \
 && chmod 0644 /usr/share/postgresql-common/pgdg/apt.postgresql.org.asc \
 && printf 'Types: deb\nURIs: https://apt.postgresql.org/pub/repos/apt\nSuites: trixie-pgdg\nArchitectures: %s\nComponents: main\nSigned-By: /usr/share/postgresql-common/pgdg/apt.postgresql.org.asc\n' \
      "$(dpkg --print-architecture)" >/etc/apt/sources.list.d/pgdg.sources \
 && apt-get update \
 && apt-get install -y --no-install-recommends $(sed 's/#.*//' /tmp/runtime-packages.txt) postgresql-client-${PG_MAJOR} \
 && apt-get purge -y --auto-remove curl \
 && rm -rf /var/lib/apt/lists/* /tmp/runtime-packages.txt \
 && useradd --uid 10001 --user-group --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin stube \
 && install -d -o 10001 -g 10001 -m 0750 /data /backups /models \
 && install -d -o 10001 -g 10001 -m 0700 /keys
COPY --from=build /out/stube /usr/local/bin/stube
COPY --from=build /out/stube-photos-sandbox /usr/local/bin/stube-photos-sandbox
COPY --from=build /out/stube-document-text /usr/local/bin/stube-document-text
COPY --from=build /out/THIRD-PARTY.txt /licenses/THIRD-PARTY.txt
COPY LICENSE /licenses/LICENSE
RUN printf 'Source: %s\nCommit: %s\n' "${SOURCE_URL}" "${REVISION}" > /licenses/SOURCE.txt
LABEL org.opencontainers.image.source="${SOURCE_URL}" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.revision="${REVISION}" \
      org.opencontainers.image.licenses="AGPL-3.0-only" \
      org.opencontainers.image.title="Stube" \
      org.opencontainers.image.description="Modular, self-hosted home server"
# The versioned client tools, not Debian's Perl wrapper, answer `pg_dump`.
ENV PATH="/usr/lib/postgresql/${PG_MAJOR}/bin:${PATH}" \
    STUBE_SOURCE_URL="${SOURCE_URL}" \
    STUBE_SERVER__LISTEN=0.0.0.0:8080 \
    STUBE_SERVER__DATA_DIR=/data \
    STUBE_SERVER__MASTER_KEY_FILE=/keys/master.key \
    STUBE_OBSERVABILITY__ADMIN_LISTEN=0.0.0.0:9464 \
    STUBE_OBSERVABILITY__LOG_FORMAT=json
USER 10001:10001
EXPOSE 8080 9464
# No HEALTHCHECK: the one-shot services would inherit it (design D2).
ENTRYPOINT ["stube"]
