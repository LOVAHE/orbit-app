#!/usr/bin/env bash
set -euo pipefail

here="$(cd "$(dirname "${BASH_SOURCE[0]}")" && pwd)"
root="$(cd "$here/../.." && pwd)"
build="$here/build"

if [ -z "${ORBIT_UI_DIST:-}" ]; then
  (cd "$root/web" && npm ci && npm run build:local)
fi

"$here/build-core.sh"

cd "$here"
xcodegen generate --spec project.yml

archs=arm64
if [ "${ORBIT_SIM_X86:-0}" = 1 ]; then
  archs="arm64 x86_64"
fi

xcodebuild build \
  -project Orbit.xcodeproj \
  -scheme Orbit \
  -configuration Debug \
  -sdk iphonesimulator \
  -destination "generic/platform=iOS Simulator" \
  -derivedDataPath "$build/DerivedData" \
  ARCHS="$archs" \
  ONLY_ACTIVE_ARCH=NO

rm -rf "$build/Orbit.xcarchive" "$build/ipa"
xcodebuild archive \
  -project Orbit.xcodeproj \
  -scheme Orbit \
  -configuration Release \
  -destination "generic/platform=iOS" \
  -archivePath "$build/Orbit.xcarchive" \
  CODE_SIGNING_ALLOWED=NO \
  CODE_SIGNING_REQUIRED=NO \
  CODE_SIGN_IDENTITY=""

mkdir -p "$build/ipa/Payload"
cp -R "$build/Orbit.xcarchive/Products/Applications/Orbit.app" "$build/ipa/Payload/"
codesign --force --sign - --timestamp=none "$build/ipa/Payload/Orbit.app"
rm -f "$build/Orbit.ipa"
(cd "$build/ipa" && zip -qry "$build/Orbit.ipa" Payload)

echo "Simulator app: $build/DerivedData/Build/Products/Debug-iphonesimulator/Orbit.app"
echo "IPA (ad hoc signature): $build/Orbit.ipa"
