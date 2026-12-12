#!/bin/sh
# Builds Mogambo.app and a disk image to install it from.
#
# Usage: tools/macos-app.sh [OUTPUT_DIR]   (default target/macos)
#
# The app holds one universal binary when both Apple targets are
# installed (rustup target add x86_64-apple-darwin aarch64-apple-darwin),
# and the host's otherwise. It is signed ad hoc: it runs on the machine
# that built it, and elsewhere after the person allows it in System
# Settings. Distribution to others needs a Developer ID signature and
# Apple's notarisation.
set -eu

out=${1:-target/macos}
version=$(sed -n 's/^version = "\(.*\)"/\1/p' Cargo.toml | head -n 1)
app="$out/Mogambo.app"

installed=$(rustup target list --installed 2>/dev/null || true)
binaries=""
for target in aarch64-apple-darwin x86_64-apple-darwin; do
  if echo "$installed" | grep -qx "$target"; then
    cargo build --locked --release -p mogambo-app --target "$target"
    binaries="$binaries target/$target/release/mogambo-app"
  fi
done
if [ -z "$binaries" ]; then
  cargo build --locked --release -p mogambo-app
  binaries="target/release/mogambo-app"
fi

rm -rf "$app" "$out/dmg"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
# shellcheck disable=SC2086
lipo -create $binaries -output "$app/Contents/MacOS/mogambo-app"
sed "s/VERSION/$version/g" crates/mogambo-app/macos/Info.plist > "$app/Contents/Info.plist"
# The icon, in every size macOS asks for, from the one drawn by
# tools/make_icon.py, with the system's own sips and iconutil.
iconset="$out/AppIcon.iconset"
rm -rf "$iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
  sips -z "$size" "$size" crates/mogambo-app/icon/mogambo.png --out "$iconset/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z "$double" "$double" crates/mogambo-app/icon/mogambo.png --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/AppIcon.icns"
rm -rf "$iconset"
codesign --force --sign - "$app"

mkdir -p "$out/dmg"
cp -R "$app" "$out/dmg/"
ln -s /Applications "$out/dmg/Applications"
rm -f "$out/Mogambo-$version.dmg"
hdiutil create -quiet -volname Mogambo -srcfolder "$out/dmg" -format UDZO "$out/Mogambo-$version.dmg"
rm -rf "$out/dmg"
echo "$app"
echo "$out/Mogambo-$version.dmg"
