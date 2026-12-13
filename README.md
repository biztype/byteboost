# ByteBoost

ByteBoost is a desktop download manager for Windows and Linux, with macOS
support in the source and a companion browser extension.

## Features

- Split downloads into parallel parts, resume interrupted transfers, and retry failures.
- Organize downloads into queues and schedules, with speed limits and priorities.
- Hand browser downloads to the desktop app through the companion extension.
- Use optional `yt-dlp` for supported video sites and `aria2` for torrents.
- Download MEGA public files and folders while respecting MEGA transfer limits.

Optional tools such as `yt-dlp`, Deno, FFmpeg, and `aria2` are not bundled; the app explains
when they are needed.

## Downloads

Download ByteBoost v1.0.1:

- [Windows installer (.exe)](https://github.com/biztype/download-manager/releases/download/v1.0.1/ByteBoost-1.0.1-Setup.exe)
- [Windows portable app (.zip)](https://github.com/biztype/download-manager/releases/download/v1.0.1/ByteBoost-1.0.1-windows-x64.zip)
- [Linux 64-bit (.tar.gz)](https://github.com/biztype/download-manager/releases/download/v1.0.1/ByteBoost-1.0.1-linux-x86_64.tar.gz)
- [macOS (.dmg)](https://github.com/biztype/download-manager/releases/download/v1.0.1/ByteBoost-1.0.1-macos.dmg)
- [Browser extension (.zip)](https://github.com/biztype/download-manager/releases/download/v1.0.1/ByteBoost-extension-1.0.1.zip)

See the [GitHub Releases page](https://github.com/biztype/download-manager/releases) for checksums and future versions.

## Build and test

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

Build commands:

| Platform | Command |
| --- | --- |
| Windows | `node build.cjs` |
| Linux | `sh linux/build.sh` |
| macOS | `sh macos/build.sh` |

For browser-extension installation, including Comet, see [`extension/INSTALL.txt`](./extension/INSTALL.txt).
For the Homebrew tools and troubleshooting missing yt-dlp on Mac, see the
[macOS setup guide](./macos/README.txt).

## Project documentation

- [Project context and setup](./PROJECT_CONTEXT.md)
- [Download-engine mechanics](./MECHANICS.md)
- [Contributing](./.github/CONTRIBUTING.md)
- [Security policy](./.github/SECURITY.md)

## License

ByteBoost is licensed under the [MIT License](./LICENSE).
