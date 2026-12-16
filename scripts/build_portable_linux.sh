#!/usr/bin/env bash
# Build inside an isolated Ubuntu 22.04 filesystem, even on a newer host.
set -euo pipefail
cd "$(dirname "$0")/.."
rustup toolchain install 1.94.0 --profile minimal
toolchain=$(rustc +1.94.0 --print sysroot)
python3 scripts/setup.py
image=$(docker build --quiet - < scripts/portable/Dockerfile)
docker run --rm --user "$(id -u):$(id -g)" \
    -v "$toolchain:/opt/rust:ro" -v "$PWD:/work" "$image" bash -ec '
        getconf GNU_LIBC_VERSION
        cargo build --locked --release -p sami-scribe
        cargo test --locked --release --workspace
        cargo test --locked --release --manifest-path scripts/portable/Cargo.toml
        python3 scripts/release_linux.py --build
    '
