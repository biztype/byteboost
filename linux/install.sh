#!/bin/sh
# Installs ByteBoost for the current user (no sudo needed):
#   ~/.local/bin/byteboost, its icon, a menu entry, and the browser extension's folder.
# Run with --uninstall to remove it again (your downloads and settings stay).
set -e
here=$(cd "$(dirname "$0")" && pwd)
bin="$HOME/.local/bin"
lib="$HOME/.local/lib/byteboost"
apps="${XDG_DATA_HOME:-$HOME/.local/share}/applications"
icons="${XDG_DATA_HOME:-$HOME/.local/share}/icons/hicolor/256x256/apps"

if [ "$1" = "--uninstall" ]; then
  rm -f "$bin/byteboost" "$apps/byteboost.desktop" "$icons/byteboost.png"
  rm -rf "$lib"
  update-desktop-database "$apps" 2>/dev/null || true
  echo "ByteBoost removed. Your settings are still in ~/.local/share/ByteBoost."
  exit 0
fi

mkdir -p "$bin" "$apps" "$icons" "$lib"
install -m 755 "$here/byteboost" "$bin/byteboost"
install -m 644 "$here/byteboost.png" "$icons/byteboost.png"
# ByteBoost looks for the extension here (extension_folder in native/src/app.rs).
rm -rf "$lib/extension"
cp -R "$here/extension" "$lib/extension"
sed "s|@EXEC@|$bin/byteboost|" "$here/byteboost.desktop" > "$apps/byteboost.desktop"
update-desktop-database "$apps" 2>/dev/null || true
gtk-update-icon-cache "${icons%/256x256/apps}" 2>/dev/null || true
echo "ByteBoost installed. Open it from your app menu, or run: byteboost"
case ":$PATH:" in *":$bin:"*) ;; *) echo "(Add $bin to your PATH to run it from a terminal.)" ;; esac
