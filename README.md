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

Find packaged builds on the [GitHub Releases page](https://github.com/biztype/download-manager/releases).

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

For browser-extension installation, see [`extension/INSTALL.txt`](./extension/INSTALL.txt).

## Project documentation

- [Project context and setup](./PROJECT_CONTEXT.md)
- [Download-engine mechanics](./MECHANICS.md)
- [Contributing](./.github/CONTRIBUTING.md)
- [Security policy](./.github/SECURITY.md)

## License

ByteBoost is licensed under the [MIT License](./LICENSE).
