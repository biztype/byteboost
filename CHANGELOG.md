# Changelog

Notable changes in each ByteBoost version. Downloads are on the
[releases page](https://github.com/biztype/byteboost/releases).

## 2.0.0

### Changed

- A completely new look. A download is a wall of blocks that light up as each part arrives, and one
  big button does what fits now: pause, continue, open.
- Every file shows the icon your computer has for its type (Word, PDF, zip...). Types without one get
  a coloured sheet with the type on it.
- One blue everywhere, the same in the dark and the light look: solid for the main button and what is on,
  soft for what is chosen.
- The logo has the new look too: the same B and blue, with light, depth and fine grain.
- The words are simpler, and every setting says what it is for.
- Closing the window to the clock now frees nearly all memory.
- Linux needs WebKitGTK 4.1 for the window (`libwebkit2gtk-4.1-0`).

### Fixed

- Websites that allow only a few connections at once ("too many requests") no longer make a download
  fail. The parts take turns.
- A damaged proxy address is refused when you type it.

## 1.0.6

### Fixed

- Downloads from GitHub releases, and other sites that send you on to an address ending in a code, are
  saved under their real name again (`Setup.exe` instead of `8f31156f-11b4-...`). A name you typed
  yourself is still kept.

## 1.0.5

### Added

- ByteBoost updates itself from its GitHub releases (Windows and Linux). It looks after a start and every
  three hours, and installs while it waits by the clock with nothing to do, or when it is closed. It
  never interrupts a download. Settings can turn this off.
- The browser extension updates itself along with ByteBoost (Windows and Linux). This works from this
  version on: reload the extension by hand once to get it.
- Tick several downloads to resume, pause or remove them together, move them to a queue, or set their
  priority or speed limit. Right-clicking one of them offers the same. Downloads resumed together
  start only as many at a time as Settings allows.

### Changed

- Settings has a side menu, and every setting opens on the page itself instead of in a small window.
  Changes save themselves.
- The empty Downloads page says how to begin and has buttons for it, instead of a pattern of squares.
- "Add to browser" lists every step, and keeps them in a small window above the browser. Its Install
  button only opened the browser, which then covered the steps. (Browsers let only you add an extension.)

### Fixed

- "Install and restart" waits for ByteBoost to close, and starts it again even when the update fails.
- The New Task form no longer grows past the screen with long links, such as Instagram photos, which
  hid its Download button. Each link now takes one row, in a box that scrolls.
- Instagram's Save stays inside the post even when another extension adds a button to the same row.
- The Instagram button stays beside Save on opened posts too; it goes below only when there is no room.
- The texts in the four cards at the top no longer overlap in a small window.
- Small videos from a link such as `clip.webm` keep that file type instead of being named `.mp4`.
- Chrome no longer shows a "Warnings" label for the extension. Firefox has its own package now.

## 1.0.4

### Added

- On Windows, a download from the browser starts ByteBoost when it is closed, instead of an error.

### Changed

- On Windows, closing the window keeps ByteBoost running by the clock, so downloads and the browser
  button go on. Click its icon to open it, or right-click it to quit. Settings can turn this off.
- Downloads from the browser open only the small New Task form, not the whole ByteBoost window.

### Fixed

- Photos from an Instagram set are named after the account and post, in order, instead of a long number.
- The Instagram button no longer pushes Save out of a narrow post; it moves under Save instead.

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
