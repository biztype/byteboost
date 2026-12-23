# Changelog

Notable changes in each ByteBoost version. Downloads are on the
[releases page](https://github.com/biztype/byteboost/releases).

## 1.0.3

### Added

- **Instagram**: a download button beside Save on every post, for one photo, the whole set or a video.

## 1.0.2

### Added

- **Add to browser**: a window that lists your browsers and shows Install or Installed for each.
- A Windows installer, with an option to start ByteBoost when you sign in.
- On Windows, yt-dlp is fetched from its official releases the first time a video needs it, and
  checked against its published SHA-256.
- A new logo.

### Changed

- The video button is smaller, and can be brought back after closing it.

### Fixed

- App updates never found a new version. They now read this project's releases, and check the file's
  SHA-256 when GitHub lists one.
- The extension's popup said "not running" while ByteBoost was open.
- The Linux installer left out the browser extension's folder.
- Download links in the README no longer depend on one version, or on a Mac being free to build.

## 1.0.1

Not published: its macOS build could not run. Its changes are part of 1.0.2.

## 1.0.0

First public version for Windows, Linux and macOS, with the browser extension.
