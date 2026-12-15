#!/bin/sh
# Builds ByteBoost.app and a .dmg on a Mac (Apple only allows Mac apps to be built on macOS).
#   sh macos/build.sh
# Needs Rust (https://rustup.rs) and Xcode's command-line tools (xcode-select --install).
#
# Signing: without settings the app is signed "ad hoc" (people right-click > Open the
# first time). With an Apple Developer ID it is signed and notarized so it opens normally:
#   export MACOS_SIGN_IDENTITY="Developer ID Application: Your Name (TEAMID)"
#   export MACOS_NOTARY_PROFILE="byteboost"   # from: xcrun notarytool store-credentials
set -e
cd "$(dirname "$0")/.."
version=$(sed -n 's/^version = "\([^"]*\)".*/\1/p' native/Cargo.toml | head -1 | tr -d '\r')
out=Build/macos
rm -rf "$out" && mkdir -p "$out"

# One app for both Apple silicon and Intel Macs.
rustup target add aarch64-apple-darwin x86_64-apple-darwin >/dev/null
for target in aarch64-apple-darwin x86_64-apple-darwin; do
  MACOSX_DEPLOYMENT_TARGET=11.0 cargo build --manifest-path native/Cargo.toml --target-dir target-macos --release --locked --target "$target"
done

app="$out/ByteBoost.app"
mkdir -p "$app/Contents/MacOS" "$app/Contents/Resources"
lipo -create -output "$app/Contents/MacOS/byteboost" \
  target-macos/aarch64-apple-darwin/release/parcel-downloads \
  target-macos/x86_64-apple-darwin/release/parcel-downloads
sed "s/@VERSION@/$version/g" macos/Info.plist > "$app/Contents/Info.plist"
cp -R extension "$app/Contents/Resources/extension"

# The app icon, in every size macOS asks for.
iconset="$out/ByteBoost.iconset"
mkdir -p "$iconset"
for size in 16 32 128 256 512; do
  sips -z $size $size macos/byteboost-squircle-1024.png --out "$iconset/icon_${size}x${size}.png" >/dev/null
  double=$((size * 2))
  sips -z $double $double macos/byteboost-squircle-1024.png --out "$iconset/icon_${size}x${size}@2x.png" >/dev/null
done
iconutil -c icns "$iconset" -o "$app/Contents/Resources/ByteBoost.icns"
rm -rf "$iconset"

identity="${MACOS_SIGN_IDENTITY:--}"
codesign --force --options runtime --timestamp=none --sign "$identity" "$app" 2>/dev/null \
  || codesign --force --sign "$identity" "$app"
[ "$identity" != "-" ] && codesign --force --options runtime --timestamp --sign "$identity" "$app"
codesign --verify --deep --strict "$app"

# Disk image with a shortcut to Applications to drag the app onto.
stage="$out/dmg"
mkdir -p "$stage"
cp -R "$app" "$stage/"
ln -s /Applications "$stage/Applications"
cp macos/README.txt "$stage/Read me.txt"
dmg="$out/ByteBoost-$version-macos.dmg"
hdiutil create -volname "ByteBoost $version" -srcfolder "$stage" -ov -format UDZO "$dmg" >/dev/null
rm -rf "$stage"
if [ "$identity" != "-" ]; then
  codesign --force --sign "$identity" "$dmg"
  if [ -n "$MACOS_NOTARY_PROFILE" ]; then
    xcrun notarytool submit "$dmg" --keychain-profile "$MACOS_NOTARY_PROFILE" --wait
    xcrun stapler staple "$dmg"
  fi
fi
(cd "$out" && shasum -a 256 "ByteBoost-$version-macos.dmg" > SHA256SUMS-macos.txt)
echo "macOS release $version ready in $out"
