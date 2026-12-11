# syntax=docker/dockerfile:1
#
# Everything needed to build and test just-shellcheck, as code.
#
#   docker build --target dev     -t just-shellcheck-dev .  # toolchain (used by .devcontainer)
#   docker build --target build   -t just-shellcheck-build .  # build + test everything
#   docker build                  -t just-shellcheck .      # small image with the CLI
#   docker run --rm -v "$PWD:/work" just-shellcheck          # lint ./justfile
#
# Toolchain:
#   * Rust (rustup, stable)              the CLI and the shim crate
#   * shellcheck (apt)                   the default `process` backend and tests
#   * GHC + ShellCheck's Haskell deps    the `embedded` feature (crates/shellcheck-shim)
#     (apt) and the ShellCheck source
#     release from Hackage
#   * Node.js 22                         the VS Code extension (editors/vscode)
#   * just                               the repository's justfile

ARG UBUNTU=ubuntu:24.04

FROM ${UBUNTU} AS dev
ARG RUST_TOOLCHAIN=stable
ARG NODE_VERSION=22.24.0
ARG NODE_SHA256_X64=d97f6cf3dcda8aac8401ffc168b0e6b6debb387a10816752e40e4bc88de33fa2
ARG NODE_SHA256_ARM64=2c80687029b236cb3db838be270e061391b6cee0bf32ac9aa303a3f15c405152
ARG SHELLCHECK_HS_VERSION=0.10.0
ARG SHELLCHECK_HS_SHA256=4d08db432d75a34486a55f6fff9d3e3340ce56125c7804b7f8fd14421b936d21
ARG JUST_VERSION=1.59.0

ENV DEBIAN_FRONTEND=noninteractive \
    RUSTUP_HOME=/usr/local/rustup \
    CARGO_HOME=/usr/local/cargo \
    PATH=/usr/local/cargo/bin:/usr/local/node/bin:$PATH \
    SHELLCHECK_SHIM_SOURCE=/opt/ShellCheck

RUN apt-get update && apt-get install -y --no-install-recommends \
        build-essential ca-certificates curl git xz-utils pkg-config \
        shellcheck \
        ghc libgmp-dev libffi-dev \
        libghc-aeson-dev libghc-diff-dev libghc-fgl-dev libghc-regex-tdfa-dev libghc-quickcheck2-dev \
    && rm -rf /var/lib/apt/lists/*

# ShellCheck's source release, compiled into the shim by crates/shellcheck-shim/build.rs.
RUN curl -fsSL -o /tmp/sc.tar.gz \
        "https://hackage.haskell.org/package/ShellCheck-${SHELLCHECK_HS_VERSION}/ShellCheck-${SHELLCHECK_HS_VERSION}.tar.gz" \
    && echo "${SHELLCHECK_HS_SHA256}  /tmp/sc.tar.gz" | sha256sum -c - \
    && mkdir -p "${SHELLCHECK_SHIM_SOURCE}" \
    && tar -xzf /tmp/sc.tar.gz -C "${SHELLCHECK_SHIM_SOURCE}" --strip-components=1 \
    && rm /tmp/sc.tar.gz

RUN case "$(uname -m)" in \
        x86_64) arch=x64; sum="${NODE_SHA256_X64}" ;; \
        aarch64) arch=arm64; sum="${NODE_SHA256_ARM64}" ;; \
        *) echo "unsupported architecture $(uname -m)" >&2; exit 1 ;; \
    esac \
    && curl -fsSL -o /tmp/node.tar.xz "https://nodejs.org/dist/v${NODE_VERSION}/node-v${NODE_VERSION}-linux-${arch}.tar.xz" \
    && echo "${sum}  /tmp/node.tar.xz" | sha256sum -c - \
    && mkdir -p /usr/local/node && tar -xJf /tmp/node.tar.xz -C /usr/local/node --strip-components=1 \
    && rm /tmp/node.tar.xz

RUN curl -fsSL https://static.rust-lang.org/rustup/rustup-init.sh | sh -s -- -y --no-modify-path --profile minimal \
        --default-toolchain "${RUST_TOOLCHAIN}" --component rustfmt,clippy \
    && cargo install just --locked --version "${JUST_VERSION}" \
    && rm -rf "${CARGO_HOME}/registry" "${CARGO_HOME}/git" \
    && chmod -R a+rwX "${RUSTUP_HOME}" "${CARGO_HOME}"

WORKDIR /work

# ---------------------------------------------------------------------------
FROM dev AS build
COPY . /src
WORKDIR /src
# just is installed above, so the rule tests that compare a fix's behaviour
# with the original under the real `just` must run, not skip.
ENV JUST_LINTS_REQUIRE_JUST=1
RUN cargo fmt --all --check \
    && cargo clippy --workspace --all-targets --features embedded -- -D warnings \
    && cargo test --workspace \
    && cargo test --workspace --features embedded \
    && cargo build --release --features embedded \
    && strip target/release/just-shellcheck \
    && target/release/just-shellcheck --print-backend
RUN cd editors/vscode && npm ci --no-audit --no-fund && npm test && npx vsce package --no-dependencies -o /src/just-shellcheck.vsix

# ---------------------------------------------------------------------------
FROM ${UBUNTU} AS runtime
RUN apt-get update && apt-get install -y --no-install-recommends libgmp10 libffi8 \
    && rm -rf /var/lib/apt/lists/*
COPY --from=build /src/target/release/just-shellcheck /usr/local/bin/just-shellcheck
WORKDIR /work
ENTRYPOINT ["just-shellcheck"]
