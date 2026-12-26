#!/usr/bin/env bash
# Builds the Debian package into target/debian. Needs: cargo install cargo-deb --locked
# Build on the oldest release you want to support: the package needs at least that glibc.
set -euo pipefail
cd "$(dirname "$0")/.."
# Keep the local build directory (user name, paths) out of the binary
export RUSTFLAGS="${RUSTFLAGS:-} --remap-path-prefix=$PWD=/build/monkeyone --remap-path-prefix=${CARGO_HOME:-$HOME/.cargo}=/cargo"
cargo deb --locked "$@"
