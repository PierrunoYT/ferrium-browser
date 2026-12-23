#!/bin/bash
# Copyright (C) 2026 PierrunoYT
# SPDX-License-Identifier: GPL-3.0-or-later
#
# Builds target/installer/Ferrium.dmg for Macs with Apple silicon and Intel. Needs Rust and the Xcode
# Command Line Tools.

set -euo pipefail
cd "$(dirname "$0")/../.."

# Must match LSMinimumSystemVersion in Info.plist.
export MACOSX_DEPLOYMENT_TARGET=12.0
targets=(aarch64-apple-darwin x86_64-apple-darwin)
rustup target add "${targets[@]}"
# Names the folder, so that no Cargo setting puts the programs elsewhere and leaves old ones here.
build=(cargo build --release --locked --target-dir target --target "${targets[0]}" --target "${targets[1]}")
"${build[@]}"
package=$(cargo pkgid --locked)
version=$(sed 's/.*[#@]//' <<< "$package")
icon=$("${build[@]}" --message-format=json 2>/dev/null |
  grep -F "\"reason\":\"build-script-executed\",\"package_id\":\"$package\"" |
  sed -n '1s/.*"out_dir":"\([^"]*\)".*/\1/p')/icon.png

output=target/installer
image=$output/image
contents=$image/Ferrium.app/Contents
rm -rf "$image" "$output/ferrium.iconset"
mkdir -p "$contents/MacOS" "$contents/Resources" "$output/ferrium.iconset"

lipo -create "target/${targets[0]}/release/ferrium" "target/${targets[1]}/release/ferrium" \
  -output "$contents/MacOS/ferrium"
sed "s/@VERSION@/$version/" installer/macos/Info.plist > "$contents/Info.plist"
cp LICENSE LICENSE-EXCEPTION.md THIRD-PARTY-LICENSES.txt "$contents/Resources"
for size in 16 32 128 256 512; do
  sips -z $size $size "$icon" --out "$output/ferrium.iconset/icon_${size}x$size.png" >/dev/null
  sips -z $((size * 2)) $((size * 2)) "$icon" \
    --out "$output/ferrium.iconset/icon_${size}x$size@2x.png" >/dev/null
done
iconutil -c icns "$output/ferrium.iconset" -o "$contents/Resources/ferrium.icns"

# "-" signs without a certificate. Apple silicon does not start apps that have no signature at all.
codesign --force --sign - "$image/Ferrium.app"

ln -s /Applications "$image/Applications"
hdiutil create -quiet -ov -volname Ferrium -srcfolder "$image" -format UDZO "$output/Ferrium.dmg"
rm -rf "$image" "$output/ferrium.iconset"
ls -l "$output/Ferrium.dmg"
