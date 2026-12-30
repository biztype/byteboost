ByteBoost for Mac
=================

Install: drag ByteBoost onto the Applications folder, then open it from
Applications or Launchpad. Works on macOS 11 Big Sur or newer, on Apple
silicon and Intel Macs.

If macOS says it "can't be opened" (a build without an Apple Developer
signature): in Applications, right-click ByteBoost > Open > Open. You only
need to do this once. On macOS 15 and newer: System Settings > Privacy &
Security > "Open Anyway".

Optional extras (with Homebrew, https://brew.sh):
  brew install yt-dlp ffmpeg       video downloads and merging audio with video
  brew install aria2                torrents and magnet links
  brew install clamav               virus scans of finished downloads

Homebrew installs Deno with yt-dlp. If FFmpeg is already installed, run
brew install yt-dlp. ByteBoost checks the standard Apple Silicon and Intel
Homebrew locations even when opened from the Dock. After installing a
missing tool, choose Retry on the failed download. No restart is needed.
WinGet is a Windows package manager; do not use it on macOS.

Browser extension: click "Browser" on the left in ByteBoost. Or in Finder, right-click the installed ByteBoost app,
then choose Show Package Contents > Contents > Resources > extension.
Follow INSTALL.txt in that folder for Comet and other supported browsers.
Keep the desktop app running. Safari isn't supported.

Settings and the download list: ~/Library/Application Support/ByteBoost
Uninstall: drag ByteBoost from Applications to the Trash.
