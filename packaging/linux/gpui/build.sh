#!/bin/sh
# In the builder image (./Dockerfile), from the repository root: the release
# app and engine, and the newest glibc symbol they need.
#   sh packaging/linux/gpui/build.sh OUTDIR
set -eu
out=${1:?output directory}
target=${CARGO_TARGET_DIR:-$PWD/target}
export CARGO_TARGET_DIR="$target"
cargo build --release --locked --manifest-path desktop/gpui/Cargo.toml
cargo build --release --locked --manifest-path reze-core/Cargo.toml --bin reze-engine
mkdir -p "$out"
cp "$target/x86_64-unknown-linux-gnu/release/reze" "$target/x86_64-unknown-linux-gnu/release/reze-engine" "$out/"
floor=$(sed -n 's/^MIN_GLIBC = "\(.*\)"/\1/p' packaging/linux/package.py)
# Weak references (pidfd_spawnp) are optional at run time.
need=$(x86_64-linux-gnu-objdump -T "$out/reze" "$out/reze-engine" | grep -v ' w ' |
    grep -o 'GLIBC_[0-9.]*' | sed 's/GLIBC_//' | sort -Vu | tail -n1)
echo "newest glibc symbol: $need; packages declare $floor"
[ "$(printf '%s\n%s\n' "$need" "$floor" | sort -V | tail -n1)" = "$floor" ]
