<p align="center">
  <img src="native/assets/byteboost.png" alt="ByteBoost logo" width="112" height="112">
</p>

<h1 align="center">ByteBoost: free, open-source download manager and IDM alternative</h1>

<p align="center">
  <a href="https://github.com/biztype/byteboost/releases/latest"><img src="https://img.shields.io/github/v/release/biztype/byteboost?label=release" alt="Latest release"></a>
  <a href="https://github.com/biztype/byteboost/actions/workflows/ci.yml"><img src="https://github.com/biztype/byteboost/actions/workflows/ci.yml/badge.svg?branch=main" alt="Test status"></a>
  <a href="./LICENSE"><img src="https://img.shields.io/badge/license-MIT-blue" alt="MIT license"></a>
  <img src="https://img.shields.io/badge/platforms-Windows%20%7C%20Linux%20%7C%20macOS-2563eb" alt="Windows, Linux and macOS">
</p>

**ByteBoost is a free, open-source download manager for Windows, Linux and macOS, and an alternative
to Internet Download Manager (IDM).** It splits
files into parts to download them faster, resumes interrupted downloads, and takes over downloads
from Chrome, Edge, Brave and other browsers. It also handles video sites, torrents and MEGA links.
It is written in Rust and has no ads and no account.

[**Download**](#download) · [Features](#features) · [ByteBoost and IDM](#byteboost-and-internet-download-manager-idm) · [Questions](#questions-and-answers) · [Contribute](#contribute)

![ByteBoost main window: the chosen download as a wall of blocks that fill up, with the list below](docs/images/byteboost-downloads.png)

## Download

These links always give you the latest version:

| System | File |
| --- | --- |
| Windows 10 and 11 | [Installer (.exe)](https://github.com/biztype/byteboost/releases/latest/download/ByteBoost-Setup.exe) or [portable app (.zip)](https://github.com/biztype/byteboost/releases/latest/download/ByteBoost-windows-x64.zip) |
| Linux, 64-bit | [Archive (.tar.gz)](https://github.com/biztype/byteboost/releases/latest/download/ByteBoost-linux-x86_64.tar.gz), then run `./install.sh`. Needs [WebKitGTK 4.1](./linux/README.txt) |
| macOS 11 or newer | [Disk image (.dmg)](https://github.com/biztype/byteboost/releases/latest/download/ByteBoost-macos.dmg) for Apple silicon and Intel |
| Browser extension | Included with the app. Also as a [.zip](https://github.com/biztype/byteboost/releases/latest/download/ByteBoost-extension.zip), or [for Firefox](https://github.com/biztype/byteboost/releases/latest/download/ByteBoost-extension-firefox.zip) |

Checksums, release notes and older versions are on the [releases page](https://github.com/biztype/byteboost/releases).
The builds are not signed yet, so Windows or macOS may warn you the first time. See the
[Windows](./release/README.txt), [Linux](./linux/README.txt) and [macOS](./macos/README.txt) notes.

**Add it to your browser:** open ByteBoost and click **Browser** on the left.

![Choosing a browser to add ByteBoost to](docs/images/add-to-browser.png)

## Features

- **Faster downloads:** splits a file into up to 32 parts and can use several mirrors.
- **Resume and retry:** continues after a lost connection, pause or restart when the server allows it.
- **Browser extension:** catches downloads and shows a small button on videos.
- **Video sites:** YouTube, Instagram, Pinterest, TikTok and more, through [yt-dlp](https://github.com/yt-dlp/yt-dlp).
- **Instagram photos:** a download button beside Save on every post, for one photo or the whole set at full size.
- **Torrents and magnet links:** through [aria2](https://aria2.github.io).
- **MEGA links:** public files and folders, respecting MEGA's transfer limits.
- **Queues and schedules:** set start and stop times, priorities and speed limits.
- **Site grabber and batch links:** list a site's files, or use patterns like `file[01-20].zip`.
- **Safety checks:** MD5 and SHA checksums, and virus scans with Windows Defender or ClamAV.
- **Phone remote:** send links from your phone over your home Wi-Fi (off by default).

On Windows, ByteBoost fetches `yt-dlp` from its official releases the first time a video needs it.
Other optional tools (Deno, FFmpeg, `aria2`, and `yt-dlp` on Linux and macOS) are not bundled; the
app explains when they are needed.

## ByteBoost and Internet Download Manager (IDM)

Looking for a free IDM alternative? This is how the two differ:

| | ByteBoost | Internet Download Manager |
| --- | --- | --- |
| Price | Free, with no trial period | Paid, after a free trial |
| Source code | Open (MIT License) | Closed |
| Systems | Windows, Linux and macOS | Windows |

ByteBoost does the same main jobs: faster downloads in parts, pause and resume, queues, schedules, and
catching downloads from the browser. It also handles torrents and MEGA links. IDM has been around
much longer and has been tried on more websites.

ByteBoost is a separate project. It is not connected to IDM or its maker, Tonec.

## Questions and answers

### Is ByteBoost free?

Yes. It is free to use, has no ads, and its source code is open under the MIT License.

### Is ByteBoost an alternative to Internet Download Manager (IDM)?

Yes, a free one that also runs on Linux and macOS. See
[ByteBoost and IDM](#byteboost-and-internet-download-manager-idm) for the differences.

### Which browsers does it work with?

Chrome, Edge and Brave are tested. Opera, Vivaldi and Firefox should work but need more testing.
Firefox needs a few extra steps, explained in [`extension/INSTALL.txt`](./extension/INSTALL.txt).
Safari is not supported.

### Can it download videos?

Yes, from sites that yt-dlp supports, and from many HLS and DASH streams. Copy-protected (DRM)
services such as Netflix do not work. Download only what you have the right to download.

### Does it collect my data?

ByteBoost has no analytics and no account. Your download list and settings stay on your computer.
The extension talks only to the app on the same computer. The app checks
GitHub for a new version of itself every three hours, and lets yt-dlp update itself once a week; you
can turn that off in Settings.

### How ready is it on Linux and macOS?

Windows is the most tested. Linux and macOS have had less real-world use, so
[reports from those systems](https://github.com/biztype/byteboost/issues) help a lot.

## Contribute

You don't need to be a Rust expert. Useful ways to help:

- Try it on Linux, macOS, Firefox, Opera or Vivaldi and report what happens.
- Report a site or file that does not download.
- Improve the documents or the browser extension (plain JavaScript).
- Pick something from the [ideas list](./.github/CONTRIBUTING.md#ideas-to-start-with).

Please follow the [code of conduct](./.github/CODE_OF_CONDUCT.md). What changed in each version is in the
[changelog](./CHANGELOG.md).

Start with the [contributing guide](./.github/CONTRIBUTING.md). If ByteBoost is useful to you, a
star helps other people find it.

## Build from source

Install Rust stable (1.89 or newer) and Node.js 18 or newer. Platform-specific build
requirements are listed in [PROJECT_CONTEXT.md](./PROJECT_CONTEXT.md).

Run the app during development:

```sh
cargo run --manifest-path native/Cargo.toml
```

Run the test suite:

```sh
cargo test --manifest-path native/Cargo.toml --locked
```

Check versions, document links and the extension's code:

```sh
node tools/check_release.cjs
```

Build commands:

| Platform | Command |
| --- | --- |
| Windows | `node build.cjs`, then `installer/build.ps1` for the setup file (needs Inno Setup 6) |
| Linux | `sh linux/build.sh` |
| macOS | `sh macos/build.sh` |

For the Homebrew tools and troubleshooting missing yt-dlp on Mac, see the
[macOS setup guide](./macos/README.txt).

## Project documentation

- [Project context and setup](./PROJECT_CONTEXT.md)
- [Download-engine mechanics](./MECHANICS.md)
- [Contributing](./.github/CONTRIBUTING.md)
- [Security policy](./.github/SECURITY.md)

## License

ByteBoost is licensed under the [MIT License](./LICENSE).
