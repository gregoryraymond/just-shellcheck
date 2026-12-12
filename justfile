# Development tasks for just-shellcheck. `just --list` shows them all.

set shell := ["bash", "-euo", "pipefail", "-c"]

# `just lint` runs just-shellcheck through cargo, so the recipe JS024 looks for is there.
# just-shellcheck: allow(missing-lint-recipe)

vscode := "editors/vscode"

# Build the CLI (process backend)
build:
    cargo build

# Build the CLI with ShellCheck linked in (needs GHC; see crates/shellcheck-shim/build.rs)
build-embedded:
    cargo build --release --features embedded

# Run every test: Rust, then the VS Code extension against the built CLI
test: build
    cargo test --workspace
    npm --prefix {{vscode}} test

# Formatting, clippy, and just-shellcheck on this justfile
lint:
    cargo fmt --all --check
    cargo clippy --all-targets -- -D warnings
    cargo run --quiet -- --deny all justfile

# Apply rustfmt and just-shellcheck's suggested fixes
fix:
    cargo fmt --all
    cargo run --quiet -- --fix justfile

# Regenerate docs/checks.md from the lint definitions
docs:
    cargo run --quiet -- --lint-docs > docs/checks.md

# Package the VS Code extension as a .vsix
vsix:
    npm --prefix {{vscode}} ci --no-audit --no-fund
    cd {{vscode}} && npx vsce package --no-dependencies

# Build and test everything in the dev container image
docker:
    docker build --target build -t just-shellcheck-build .

# Lint a justfile with the CLI built from this checkout
check path="justfile":
    cargo run --quiet -- {{quote(path)}}
