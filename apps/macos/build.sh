#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
configuration="${1:-Debug}"

"$here/build-core.sh"

cd "$here"
xcodegen generate --spec project.yml
xcodebuild \
  -project Orbit.xcodeproj \
  -scheme Orbit \
  -configuration "$configuration" \
  -destination "generic/platform=macOS" \
  -derivedDataPath .build/DerivedData \
  ONLY_ACTIVE_ARCH=NO \
  CODE_SIGN_IDENTITY=- \
  build

app="$here/.build/DerivedData/Build/Products/$configuration/Orbit.app"
codesign --verify --strict "$app"
lipo -info "$app/Contents/MacOS/Orbit"
echo "$app"
