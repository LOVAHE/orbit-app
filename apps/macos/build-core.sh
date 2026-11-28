#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
targets=(aarch64-apple-darwin x86_64-apple-darwin)

if [[ -z "${ORBIT_UI_DIST:-}" ]]; then
  (cd "$root/web" && npm ci && npm run build:local)
  export ORBIT_UI_DIST="$root/web/dist-local"
fi

export CARGO_TARGET_DIR="$here/.build/target"
export MACOSX_DEPLOYMENT_TARGET=13.0

if command -v rustup >/dev/null; then
  rustup target add "${targets[@]}"
fi

libraries=()
for target in "${targets[@]}"; do
  cargo rustc \
    --manifest-path "$root/probe/Cargo.toml" \
    --locked \
    --release \
    --package orbit-local \
    --features embed-ui \
    --target "$target" \
    --lib \
    --crate-type staticlib
  libraries+=("$CARGO_TARGET_DIR/$target/release/liborbit_local.a")
done

mkdir -p "$here/.build/core"
"${LIPO:-lipo}" -create "${libraries[@]}" -output "$here/.build/core/liborbit_local.a"
"${LIPO:-lipo}" -info "$here/.build/core/liborbit_local.a"
