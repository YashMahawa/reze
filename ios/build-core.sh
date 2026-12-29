#!/bin/sh
# Builds the shared Rust core for the app being built in Xcode.
set -e
export PATH="$HOME/.cargo/bin:/opt/homebrew/bin:$PATH"
export CARGO_TARGET_DIR="${CARGO_TARGET_DIR:-$HOME/.cache/cargo-targets/ios}"
target=aarch64-apple-ios
[ "$PLATFORM_NAME" = iphonesimulator ] && target=aarch64-apple-ios-sim
profile=quick
[ "$CONFIGURATION" = Release ] && profile=release
# Xcode's SDK is the phone's; build scripts run on the Mac.
unset SDKROOT
cargo build --profile "$profile" --target "$target" --manifest-path "$SRCROOT/bridge/Cargo.toml" --lib
library="$CARGO_TARGET_DIR/$target/$profile/libreze_ios.a"
cmp -s "$library" "$BUILT_PRODUCTS_DIR/libreze_ios.a" || { mkdir -p "$BUILT_PRODUCTS_DIR"; cp -c "$library" "$BUILT_PRODUCTS_DIR/libreze_ios.a"; }
