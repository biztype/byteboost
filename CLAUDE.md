# ByteBoost: notes for AI coding assistants

Read `PROJECT_CONTEXT.md` first. It is the full guide: what the app does, the repo map,
architecture, security boundaries, tests, status and gotchas.

## Quick facts
- Rust desktop download manager (`native/`): the screens are one web page, `native/ui/index.html`, shown
  by the system's own web view (tao + wry), plus a browser extension (`extension/`).
- Version lives in `native/Cargo.toml`. Builds: `node build.cjs` (Windows), `node build.cjs linux`
  (Docker), `macos/build.sh` (on a Mac). CI release workflow: `.github/workflows/release.yml`.
- Tests: `cargo test --manifest-path native/Cargo.toml`. Ignored tests need the network or real tools.
- Data folder: `%LOCALAPPDATA%\ByteBoost` (Windows), `~/.local/share/ByteBoost` (Linux),
  `~/Library/Application Support/ByteBoost` (macOS).

## Rules of the house
- Keep the extension bridge on 127.0.0.1:52817 limited to extension origins; never widen it.
- Respect third-party limits: MEGA's transfer quota is waited out, never bypassed. Video sites go
  through yt-dlp; torrents through aria2.
- Files must stay UTF-8; `.sh`, `.desktop`, `.plist` and `.yml` must stay LF.
- The release exe is locked while ByteBoost runs; close it before `node build.cjs`.
