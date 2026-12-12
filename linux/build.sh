#!/bin/sh
# Builds the Linux release inside a Rust container. Run from the app folder by
# `node build.cjs linux` (needs Docker), or directly on a Linux machine with Rust.
set -e
cd "$(dirname "$0")/.."
cargo build --manifest-path native/Cargo.toml --target-dir target-linux --release --locked
version=$(sed -n 's/^version = "\([^"]*\)".*/\1/p' native/Cargo.toml | head -1 | tr -d '\r')
arch=$(uname -m)
out=Build/linux
stage="$out/ByteBoost-$version"
rm -rf "$out" && mkdir -p "$stage"
cp target-linux/release/parcel-downloads "$stage/byteboost"
cp native/assets/byteboost.png "$stage/byteboost.png"
cp linux/byteboost.desktop linux/install.sh linux/README.txt "$stage/"
cp -r extension "$stage/extension"
chmod 755 "$stage/byteboost" "$stage/install.sh"
tar -C "$out" -czf "$out/ByteBoost-$version-linux-$arch.tar.gz" "ByteBoost-$version"
# The bare program, named for auto-update to find on a GitHub release.
cp "$stage/byteboost" "$out/ByteBoost-linux-$arch"
rm -rf "$stage"
(cd "$out" && sha256sum "ByteBoost-$version-linux-$arch.tar.gz" "ByteBoost-linux-$arch" > SHA256SUMS-linux.txt)
echo "Linux release $version ready in $out"
