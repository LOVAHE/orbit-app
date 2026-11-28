#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
profile="${ORBIT_PROFILE:-release}"
targets=(aarch64-apple-ios aarch64-apple-ios-sim)
if [ "${ORBIT_SIM_X86:-0}" = 1 ]; then
  targets+=(x86_64-apple-ios)
fi

export CARGO_TARGET_DIR="$here/.build/target"
export ORBIT_UI_DIST="${ORBIT_UI_DIST:-$root/web/dist-local}"
export IPHONEOS_DEPLOYMENT_TARGET=16.0

if [ ! -f "$ORBIT_UI_DIST/app/index.html" ]; then
  echo "The page is not built: $ORBIT_UI_DIST/app/index.html is missing" >&2
  exit 1
fi

if command -v rustup >/dev/null; then
  rustup target add "${targets[@]}"
fi

for target in "${targets[@]}"; do
  (cd "$root/probe" && cargo rustc --locked -p orbit-local --lib --crate-type staticlib \
    --features embed-ui --profile "$profile" --target "$target")
done

if [ "$(uname -s)" != Darwin ]; then
  echo "Static libraries built; the XCFramework needs Xcode on macOS"
  exit 0
fi

out="$CARGO_TARGET_DIR"
dir="$profile"
if [ "$profile" = dev ]; then
  dir=debug
fi
simulator="$out/aarch64-apple-ios-sim/$dir/liborbit_local.a"
if [ "${ORBIT_SIM_X86:-0}" = 1 ]; then
  mkdir -p "$here/.build/simulator"
  lipo -create "$simulator" "$out/x86_64-apple-ios/$dir/liborbit_local.a" \
    -output "$here/.build/simulator/liborbit_local.a"
  simulator="$here/.build/simulator/liborbit_local.a"
fi

rm -rf "$here/.build/OrbitCore.xcframework"
xcodebuild -create-xcframework \
  -library "$out/aarch64-apple-ios/$dir/liborbit_local.a" -headers "$here/Core/include" \
  -library "$simulator" -headers "$here/Core/include" \
  -output "$here/.build/OrbitCore.xcframework"
