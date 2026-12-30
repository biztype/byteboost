ByteBoost for Linux
===================

Install (for your user, no sudo):
  ./install.sh
Then open ByteBoost from your app menu. To remove it: ./install.sh --uninstall
Or run it straight from this folder: ./byteboost

Works on x86_64 distributions with X11 or Wayland (Ubuntu 22.04+, Debian 12+,
Fedora 38+, Linux Mint 21+ and similar).

Needed for the window: WebKitGTK 4.1. Many desktops have it already.
  Ubuntu / Debian:  sudo apt install libwebkit2gtk-4.1-0
  Fedora:           sudo dnf install webkit2gtk4.1

Optional extras (install with your package manager):
  yt-dlp, ffmpeg      videos from YouTube, Instagram and other sites
                        (YouTube also needs Deno: curl -fsSL https://deno.land/install.sh | sh)
  aria2               torrents and magnet links
  clamav              virus scans of finished downloads
  libnotify-bin       desktop notifications (notify-send; most desktops have it)
  wmctrl              lets a second launch bring the open window forward

  Ubuntu / Debian:  sudo apt install yt-dlp ffmpeg aria2 clamav libnotify-bin wmctrl
  Fedora:           sudo dnf install yt-dlp ffmpeg aria2 clamav libnotify wmctrl

Browser extension: click "Browser" on the left in ByteBoost, or see
extension/INSTALL.txt (Chrome, Edge, Brave, Opera,
Vivaldi and Firefox all work on Linux).

Settings and the download list live in ~/.local/share/ByteBoost.
Crash reports go to ~/.local/share/ByteBoost/crash-reports.
