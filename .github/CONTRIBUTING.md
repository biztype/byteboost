# Contributing to ByteBoost

Thanks for your interest in improving ByteBoost.

## Before you start

For a substantial change, open an issue first to discuss the approach. For small fixes,
you can open a pull request directly. Keep each change focused and explain the user impact.

## Development setup

Install Rust stable (1.89 or newer) and Node.js 18 or newer. See the root
[README](../README.md) and [PROJECT_CONTEXT.md](../PROJECT_CONTEXT.md) for platform-specific
requirements and build commands.

Run the Rust test suite before opening a pull request:

```sh
cargo test --manifest-path native/Cargo.toml --locked
```

If you change the browser extension, test it in a supported browser using the instructions in
[`extension/INSTALL.txt`](../extension/INSTALL.txt).

## Pull requests

- Describe the problem and the behavior your change introduces.
- Include relevant test results and note any platform-specific limitations.
- Update documentation when commands or user-visible behavior change.
- Do not include generated build output, release binaries, or local configuration.
