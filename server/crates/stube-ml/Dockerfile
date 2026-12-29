# Photo worker image (photo-intelligence design D19): release build, Debian runtime, no model.
# Build from the repository root: docker build -f server/crates/stube-ml/Dockerfile .
# Bases and downloads are pinned by digest; `scripts/check-deploy.py` enforces it.

FROM rust:1.100.1-trixie@sha256:81a87d0b3d296888fc77f27fa8cd09a17b211a77f029254cbd6e67d148ec4539 AS build
SHELL ["/bin/bash", "-o", "pipefail", "-c"]
ARG CARGO_AUDITABLE_VERSION=0.7.8
# The image's toolchain, not the `stable` that rust-toolchain.toml would download.
ENV RUSTUP_TOOLCHAIN=1.100.1
RUN cargo install cargo-auditable --locked --version "${CARGO_AUDITABLE_VERSION}"
WORKDIR /src
COPY Cargo.toml Cargo.lock ./
COPY server/crates server/crates
# `ort-sys` downloads ONNX Runtime 1.28.0 for the CPU, checks it against the SHA-256 in its own
# source, which Cargo.lock pins, and links it into the binary.
RUN cargo auditable build --release --locked -p stube-ml \
 && install -D -m 0755 target/release/stube-ml /out/stube-ml \
 && strip /out/stube-ml \
 && { echo "# Third-party components of the Stube photo worker image: name version license."; \
      echo; echo "onnxruntime 1.28.0 MIT"; \
      cargo tree --locked -p stube-ml -e normal,build --prefix none --format '{p} {l}' \
        | grep -v ' (/src' | sed 's/ v\([0-9]\)/ \1/' | sort -u; } > /out/THIRD-PARTY.txt

FROM debian:trixie-slim@sha256:8aa5a7bf5a1955bddbe7d74fcdd0b91ab30e74362a8b73af672b0481b35b44a0 AS runtime
ARG VERSION=dev
ARG REVISION=unknown
ARG SOURCE_URL=https://github.com/cedricziel/stube
RUN apt-get update \
 && apt-get install -y --no-install-recommends ca-certificates libstdc++6 \
 && rm -rf /var/lib/apt/lists/* \
 && useradd --uid 10001 --user-group --no-create-home --home-dir /nonexistent --shell /usr/sbin/nologin stube \
 && install -d -o 10001 -g 10001 -m 0750 /models
COPY --from=build /out/stube-ml /usr/local/bin/stube-ml
COPY --from=build /out/THIRD-PARTY.txt /licenses/THIRD-PARTY.txt
COPY LICENSE /licenses/LICENSE
ADD --checksum=sha256:2f07c72751aed99790b8a4869cf2311df85a860b22ded05fa22803587a48922c --chmod=0644 https://raw.githubusercontent.com/microsoft/onnxruntime/v1.28.0/LICENSE /licenses/onnxruntime/LICENSE
ADD --checksum=sha256:0e07b95f3a8d6230037707c5c4a2b554d12c4cb67369669ac255635528ffcee2 --chmod=0644 https://raw.githubusercontent.com/microsoft/onnxruntime/v1.28.0/ThirdPartyNotices.txt /licenses/onnxruntime/ThirdPartyNotices.txt
RUN printf 'Source: %s\nCommit: %s\n' "${SOURCE_URL}" "${REVISION}" > /licenses/SOURCE.txt
LABEL org.opencontainers.image.source="${SOURCE_URL}" \
      org.opencontainers.image.version="${VERSION}" \
      org.opencontainers.image.revision="${REVISION}" \
      org.opencontainers.image.licenses="AGPL-3.0-only" \
      org.opencontainers.image.title="Stube photo worker" \
      org.opencontainers.image.description="Reads what photos show, on the household's own server"
ENV STUBE_ML_LISTEN=0.0.0.0:8091
USER 10001:10001
EXPOSE 8091
# The worker ends its open requests on SIGINT. As process 1 it would ignore SIGTERM.
STOPSIGNAL SIGINT
HEALTHCHECK --interval=15s --timeout=5s --retries=5 --start-period=120s CMD ["stube-ml", "healthcheck"]
ENTRYPOINT ["stube-ml"]
CMD ["serve"]
