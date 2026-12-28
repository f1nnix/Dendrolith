#!/bin/sh
# Builds the Rust core for the app: the library, its Swift side
# (Sources/Dendrolith/Core/DendrolithCore.swift) and build/DendrolithFFI.xcframework.
#   macos/build-core.sh [--release]
set -eu
cd "$(dirname "$0")/../core"

profile=debug
flag=
case "${1:-}" in
  --release) profile=release; flag=--release ;;
  "") ;;
  *) echo "unknown option: $1" >&2; exit 2 ;;
esac

export MACOSX_DEPLOYMENT_TARGET=26.0
build=../macos/build
mkdir -p "$build"

# shellcheck disable=SC2086  # one optional word
cargo build -q -p dendrolith-ffi $flag
lib="$PWD/target/$profile/libdendrolith_ffi.a"

# The interface is read from the library's own objects only: with all the
# dependencies it takes minutes.
meta="$build/meta"
rm -rf "$meta" "$build/bindings" "$build/include"
mkdir -p "$meta" "$build/include" ../macos/Sources/Dendrolith/Core
(cd "$meta" && ar t "$lib" | grep '^dendrolith_ffi-' | xargs ar x "$lib" && ar rcs meta.a ./*.o)
cargo run -q -p dendrolith-ffi --features cli --bin uniffi-bindgen-swift -- \
  "$meta/meta.a" "$build/bindings" --swift-sources --headers --modulemap \
  --module-name dendrolith_ffiFFI --modulemap-filename module.modulemap
rm -rf "$meta"

# An unchanged file keeps its date, so Swift isn't compiled again for nothing.
swift=$(ls "$build"/bindings/*.swift)
cmp -s "$swift" ../macos/Sources/Dendrolith/Core/DendrolithCore.swift || cp "$swift" ../macos/Sources/Dendrolith/Core/DendrolithCore.swift
cp "$build"/bindings/*.h "$build/bindings/module.modulemap" "$build/include/"

rm -rf "$build/DendrolithFFI.xcframework"
xcodebuild -create-xcframework -library "$lib" -headers "$build/include" \
  -output "$build/DendrolithFFI.xcframework" > /dev/null
echo "core: $profile"
