# Contributing to ByteBoost

Thanks for your interest in improving ByteBoost.

## Ideas to start with

Known gaps where help is welcome:

- **Testing:** try ByteBoost on a real Linux desktop (Wayland, notifications, ClamAV) or a Mac.
- **Browsers:** try the extension in Firefox, Opera and Vivaldi.
- **macOS:** use the native window buttons instead of ByteBoost's own.
- **File types:** open magnet links and `.torrent` files with ByteBoost on Windows and macOS.
- **Updates:** let auto-update refresh the browser extension's folder too.

Say in an issue that you are working on one, so two people don't do the same work.

## Before you start

For a substantial change, open an issue first to discuss the approach. For small fixes,
you can open a pull request directly. Keep each change focused and explain the user impact.

## Development setup

Install Rust stable (1.89 or newer) and Node.js 18 or newer. See the root
[README](../README.md) and [PROJECT_CONTEXT.md](../PROJECT_CONTEXT.md) for platform-specific
requirements and build commands.

Run the Rust test suite and the project checks before opening a pull request:

```sh
cargo test --manifest-path native/Cargo.toml --locked
node tools/check_release.cjs
```

If you change the browser extension, test it in a supported browser using the instructions in
[`extension/INSTALL.txt`](../extension/INSTALL.txt).

## Pull requests

- Describe the problem and the behavior your change introduces.
- Include relevant test results and note any platform-specific limitations.
- Update documentation when commands or user-visible behavior change.
- Do not include generated build output, release binaries, or local configuration.
