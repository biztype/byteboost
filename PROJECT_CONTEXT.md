# ByteBoost: project context

Start here if you're picking this project up. This file explains what ByteBoost is, how the
code is organised, how to build and test it, and the decisions and traps that aren't obvious
from the code. It's written for people and for AI coding assistants alike.

---

## 1. What ByteBoost is

A desktop **download manager** (in the spirit of IDM and Motrix) for **Windows**, **Linux** and
**macOS**, plus a **browser extension** that hands downloads to it.

| | |
|---|---|
| Version | 2.0.0 (`native/Cargo.toml`) |
| Language | Rust (2021 edition), single native executable. The window needs WebView2 (part of Windows 11, and of updated Windows 10) or WebKitGTK 4.1 (Linux) |
| UI | One web page (`native/ui/index.html`, inside the program) in the system's own web view, through tao 0.38 + wry 0.58 |
| Extension | Plain JavaScript, Manifest V3, one folder; `build.cjs` makes the Firefox package from it |
| Data folder | Windows `%LOCALAPPDATA%\ByteBoost`, Linux `~/.local/share/ByteBoost`, macOS `~/Library/Application Support/ByteBoost` |
| Earlier names | "Parcel Downloads", then "Grabbit IDM". Old data folders are migrated automatically; the Cargo package and some internal names still say `parcel` (see section 9). |

### Features

- **Fast downloads**: splits a file into up to 32 parts fetched at once, resumes safely
  (ETag / Last-Modified validators with `If-Range`), retries failures.
- **IDM-style progress bar** showing each part, and a per-connection details panel.
- **Queues and schedules**: named queues, start/stop times, files at once, speed-limit schedule.
- **Speed limits**: overall, per download (changes live), and on a schedule. **Priority** High/Normal/Low.
- **Mirrors**: other links to the same file share its parts.
- **Videos** from YouTube, Instagram, Pinterest and HLS/DASH streams via **yt-dlp** (+ Deno, ffmpeg).
- **Torrents and magnet links** via **aria2**.
- **MEGA links** (`mega.rs`): public file and shared-folder links. MEGA's API gives a temporary
  address for the encrypted file; parts are fetched in parallel (`<url>/<start>-<end>`), then
  decrypted with AES-128-CTR while the parts are joined, and MEGA's CBC-MAC is checked before the
  file is saved. The key after `#` never leaves the PC. A shared folder becomes one task per file
  (`TransferError::Folder`). MEGA's transfer quota is respected, not bypassed: HTTP 509 / error -17
  becomes `TransferError::Quota`, and the manager waits (MEGA's `X-MEGA-Time-Left`, else 30 min)
  and retries automatically, keeping the parts. The extension's `mega.js` adds a button on mega.nz pages.
- Instagram: `extension/instagram.js` adds a button beside Save on each post. It reads the post's full-size files from
  the same address Instagram's website uses (`/api/v1/media/<id>/info/`), and falls back to the photo on the page.
- **Browser extension**: catches browser downloads, adds a "Download video" button on pages.
- **Site grabber**: crawls a site and lists its files to pick from.
- **Batch links** with patterns (`file[01-20].zip`), **duplicate check**, **checksum** check (MD5/SHA-1/SHA-256/SHA-512).
- **Virus scan** of finished files (Windows Defender / ClamAV).
- **Notifications**, **phone remote** (web page on the LAN, 6-digit code pairing), **auto-update** from GitHub releases.
- Dark and light themes, cobalt-and-slate design.

---

## 2. Repository map

```
.
├─ native/                    The desktop app (Rust crate "parcel-downloads")
│  ├─ Cargo.toml, Cargo.lock  Dependencies; release profile (LTO, stripped)
│  ├─ build.rs                Windows: embeds icon, version info and app manifest via rc.exe
│  ├─ ui/index.html           ALL screens: styles, page and script in one file; preview.js holds sample data for a browser
│  ├─ assets/                 Logo (svg/png/ico), Windows app manifest
│  └─ src/
│     ├─ main.rs              Start-up: crash reporter, single instance, window, bridge, notifier
│     ├─ app.rs               Between the page and the engine: carries out what the page asks, makes its state (JSON), updates, phone, browser
│     ├─ window.rs            The windows (main, browser-download form, browser steps) and their web views
│     ├─ manager.rs           The download manager: queue, workers, retries, events, scans
│     ├─ transfer.rs          HTTP engine: probing, segment plan, ranged parts, resume, mirrors, rate limit
│     ├─ transfer_tests.rs    Engine tests against a local fake HTTP server
│     ├─ model.rs             Data types (Download, Settings, Library...), storage folder, helpers
│     ├─ video.rs             yt-dlp integration and tool lookup (`find`)
│     ├─ ytdlp_setup.rs       Windows: fetches yt-dlp when missing, checked against its SHA-256
│     ├─ torrent.rs           aria2 integration
│     ├─ mega.rs              MEGA links: API, AES decryption, integrity check
│     ├─ bridge.rs            Local HTTP bridge for the browser extension (127.0.0.1:52817)
│     ├─ browsers.rs          Finds installed browsers for the "Add to browser" window
│     ├─ remote.rs            Phone remote web server (0.0.0.0:52818) with code pairing
│     ├─ icons.rs             The icon Windows has for a type of file (the page asks for icon/pdf)
│     ├─ grabber.rs           Site grabber (link extraction and same-host crawl)
│     ├─ checksum.rs          Hashing (MD5 hand-written, SHA via ring)
│     ├─ scan.rs              Virus scanning (MpCmdRun / clamdscan / clamscan)
│     ├─ extension.rs         Refreshes an older browser extension beside the app
│     ├─ wake.rs              Lets the extension start a closed ByteBoost (native messaging, Windows)
│     ├─ notify.rs            Windows tray icon (open, quit, keeps a closed window working), notifications (tray balloon, notify-send, osascript)
│     ├─ instance.rs          Single instance + crash reports + error dialogs
│     └─ update.rs            GitHub release check, self-update, yt-dlp update
├─ extension/                 Browser extension (manifest.json, background.js, content.js,
│                             media.js, parcel.js = bridge client, update.js = loads new versions, popup.*, INSTALL.txt)
├─ extension-tests/           video-button.html: a test page for the "Download video" button
├─ build.cjs                  Windows build + packaging (Build/, Build/release/); `node build.cjs linux`
├─ linux/                     build.sh, install.sh, .desktop entry, README
├─ macos/                     build.sh (universal .app + .dmg, signing), Info.plist, icon, README
├─ release/README.txt         README shipped inside the Windows zip
├─ tools/make_logo.py         Draws the logo everywhere it is used: icons, setup window, browser buttons, phone page
├─ tools/check_release.cjs    Checks versions, document links and extension code; `--set 1.2.3` bumps the version
├─ tools/release_notes.cjs    Prints the "What's new" text of a release page from CHANGELOG.md; `release.yml` uses it
├─ installer/                 Windows setup file (Inno Setup): ByteBoost.iss, build.ps1
├─ .github/workflows/ci.yml   Tests on all three systems, project checks, weekly check of public links
├─ .github/workflows/release.yml  Builds all three systems on a `v*` tag, makes a GitHub release
├─ .github/CONTRIBUTING.md    Contribution guidelines
├─ .github/SECURITY.md        Security reporting policy
├─ MECHANICS.md               Download-engine rules and the reasoning behind them
├─ README.md                  Public page: what it is, downloads, questions and answers
├─ llms.txt                   Short facts about the project for AI assistants; keep it true to README.md
├─ docs/images/               Pictures for README.md and the GitHub social preview
└─ PROJECT_CONTEXT.md         This file
```

Ignored (not in git): `Build/` (outputs), `target*/` (compiler caches), `.tooling/` (local
Rust toolchain on the original PC), `shots/`.

---

## 3. Building and running

### Prerequisites
- **Rust** stable (https://rustup.rs). The code uses `File::try_lock`, so Rust **1.89+**.
- **Windows**: Visual Studio Build Tools (C++ workload, Windows SDK) for linking and `rc.exe`.
- **Node.js** 18+ for `build.cjs`.
- **Linux**: a C compiler and `libwebkit2gtk-4.1-dev libgtk-3-dev libxdo-dev`; to *run*, X11 or Wayland with `libwebkit2gtk-4.1-0`. **macOS**: Xcode command-line tools.

### Commands (run from the repository root)

| Task | Command |
|---|---|
| Run while developing | `cargo run --manifest-path native/Cargo.toml` |
| Tests | `cargo test --manifest-path native/Cargo.toml` |
| Windows release + package | `node build.cjs` → `Build/ByteBoost.exe`, `Build/release/*` |
| Linux release (on Linux) | `sh linux/build.sh` → `Build/linux/*` |
| Linux release (on Windows with Docker) | `node build.cjs linux` |
| macOS release (on a Mac) | `sh macos/build.sh` → `Build/macos/*.dmg` |
| All three via GitHub | push a tag `v1.2.3`; see `.github/workflows/release.yml` |
| Try the extension | Load `extension/` unpacked in Chrome/Edge, open `extension-tests/video-button.html` |

On the original Windows PC there is a portable toolchain: `.tooling\cargo-local.cmd test --offline --locked ...`.
`build.cjs` uses it automatically when present, otherwise plain `cargo`.

**Release builds use LTO** and take a few minutes; debug builds take seconds.
If `ByteBoost.exe` is open, Windows refuses to replace it: close the app before `node build.cjs`.

### Releasing a new version
1. Run `node tools/check_release.cjs --set X.Y.Z`. It writes the version everywhere it is repeated.
   Describe the version in `CHANGELOG.md`; the check fails without an entry.
2. Get that onto `main`, then open Actions > Release > Run workflow and tick Publish. It creates the
   tag `vX.Y.Z`. (Pushing the tag yourself also works; a tag that doesn't match the version is refused.)
3. Windows and Linux are published once both build. `macos.yml` then builds the Mac app and adds it to
   the same release; until then the Mac link gives the previous version. GitHub often has no free Mac
   ("not acquired by Runner"), so it asks for four kinds at once and tries again every two hours.
   A cancelled macOS run only means there was no free Mac. A red one means the app did not build.
4. README links use `releases/latest/download/<name without version>`; the workflow publishes
   those copies and then checks that every link opens. Never link to a fixed version.
5. The app's auto-update reads `releases/latest` of `biztype/byteboost`, or of the repo set
   in Settings → Updates, and checks the file against the SHA-256 GitHub lists for it.
   Windows picks the `.exe` asset, Linux `ByteBoost-linux-x86_64`, macOS opens the release page.

---

## 4. Architecture

```
          ┌───── ui/index.html (web view) ⇄ JSON ⇄ app.rs ────┐
 user ──▶ │ pages, dialogs, menus │ App: commands, state      │
          └──────────────┬────────────────────────────────────┘
                         │ calls / polls 5 times a second (tick)
                 ┌───────▼────────┐   mpsc channels   ┌────────────────────┐
                 │  manager.rs    │◀──────────────────│ worker threads     │
                 │  Library state │──── spawns ──────▶│ transfer / video / │
                 │  queue, events │                   │ torrent / scan     │
                 └───────┬────────┘                   └────────────────────┘
                         │ saves library.json (atomic write, file lock)
 browser ext ──HTTP──▶ bridge.rs ──▶ (taken on the next tick)
 phone ───────HTTP──▶ remote.rs ──▶ (same)
```

- **One source of truth**: `Library` (downloads, queues, settings, events, daily stats) in
  `model.rs`, owned by `Manager`, saved to `library.json` in the data folder.
- **Workers** run on their own threads and report through `mpsc` channels and shared
  `Arc<Progress>` atomics. The main loop never blocks: `App::tick()` runs 5 times a second, once a second
  when idle by the clock, and at once when a thread wakes it.
- **transfer.rs** probes with `Range: bytes=0-0`, builds a `SegmentPlan`
  (`min(max(1, size / 256 KiB), connections)` parts), writes parts to a `.part` file, and
  resumes only if the validator and size still match. `RateLimit` is a token bucket
  (0 = unlimited); each download has its own limit plus the shared one.
- **Too many connections** (HTTP 429 / 503): a refused part waits until another part is done (`Turns`),
  so the website's limit is kept instead of failing the download.
- **External tools** (yt-dlp, aria2, MpCmdRun, ClamAV) run as child processes; their output is
  parsed line by line (`progress_line`, `verdict`, ...). Each parser has unit tests.
- **Platform code** is behind `cfg(windows)`, `cfg(target_os = "macos")` etc. in
  `notify.rs`, `instance.rs`, `scan.rs`, `update.rs` and `video.rs::find`.

### Security boundaries (keep them)
- The **bridge** listens on 127.0.0.1 only and accepts only extension origins
  (`chrome-extension://`, `moz-extension://`, `extension://`, `safari-web-extension://`).
- The **phone remote** is off by default. Pairing uses a 6-digit code valid 10 minutes, single
  use, locked after 5 wrong tries; paired keys are stored as SHA-256 hashes.
- Virus scanning never disables Defender's own remediation.

---

## 5. UI conventions

- The page talks to the program with `send(name, values)` (`App::obey`) and gets everything it shows
  through `window.state(...)` (`App::state`). Answers to a question come through `Do::Tell`.
- Names, links and notes come from websites: put them in as text (`textContent`), never as HTML. The
  page may not load anything from the internet (see the Content-Security-Policy in `window.rs`).
- The look: ByteBoost and Sound Player are from the same house (dark room, grain, white for what is
  chosen). ByteBoost's own part is the block: a file is a wall of blocks that light up as they arrive.
- **Preview**: open the page with `preview.js` added after its script to see it with sample data.
- **Testing the real window**: build with `--features test-port`. It uses other ports and another
  "already open" marker, so it runs beside an installed ByteBoost, and listens on port 9343 for the
  Chrome DevTools protocol. Set `LOCALAPPDATA` to a test folder.
- Wording: plain, friendly, no jargon; buttons say what they do.

---

## 6. Tests

- `cargo test` runs about 60 tests: the engine against a fake HTTP server
  (ranges, resume, If-Range, mirrors, headers, rate limits), manager retries and events, parsers
  for yt-dlp / aria2 / Defender / ClamAV output, update checks, patterns, and what each command of the page does.
- Ignored tests need the network or real tools: real torrent, real Defender scan, real MEGA link (`MEGA_TEST_LINK`).
  Run with `cargo test -- --ignored <name> --nocapture`.

---

## 7. Status (December 2026)

| Platform | State |
|---|---|
| Windows 10/11 | Tested end to end (downloads, YouTube, Instagram, Pinterest, HLS, torrent pause/resume, Defender scan, single instance). |
| Linux x86_64 | Builds and runs (tested in Debian under a virtual display, installer tested). Not yet tried on a real desktop (notifications, Wayland, ClamAV). |
| macOS | Code compiles for Apple silicon and Intel; app/dmg must be built on a Mac or by CI. Not run on a real Mac yet. |
| MEGA links | Built in (`mega.rs`): decryption, integrity check, folders and quota wait are unit-tested and MEGA's live API format was checked, but no real MEGA file has been downloaded end to end yet. Test with `MEGA_TEST_LINK` before release. |
| Extension | Chrome, Edge, Brave tested; Firefox, Opera, Vivaldi untested live. Safari not supported. |

### Known gaps / ideas
- **Code signing**: Windows (SmartScreen warning) and macOS (Gatekeeper) builds are unsigned.
- The Windows installer (`installer/ByteBoost.iss`, built by `installer/build.ps1` after `node build.cjs`) is unsigned.
- macOS uses ByteBoost's own window buttons (right side) instead of the native traffic lights.
- Auto-update replaces the program only, not the `extension` folder beside it; the setup file updates both.
- Magnet-link and `.torrent` file association is set on Linux only.

---

## 8. Gotchas

- **Editing files on Windows**: keep UTF-8. Windows PowerShell 5's `Get-Content`/`Set-Content`
  re-encode files and garble characters like "…" and "·"; use an editor or Python.
- **Line endings**: `.sh`, `.desktop`, `.plist`, `.yml` must stay LF (enforced in `.gitattributes`);
  a CRLF version string once broke the Linux tarball name.
- **A closed window is gone**: closing to the tray destroys the web view, which frees about 250 MB. Nothing
  the app needs may live only in the page.
- **WebKitGTK** takes our `app://` address only once per `WebContext`, so each window has its own.
- **aria2** reports a tiny metadata transfer first; totals under 256 KiB are ignored to avoid a fake "100%".
- **yt-dlp on YouTube** needs Deno; HD needs ffmpeg to merge video+audio.
- **Release exe in use**: `build.cjs` fails with EPERM if ByteBoost is running.
- Apps opened from the macOS Dock / Linux menu don't get the shell PATH; `video::find` also
  searches Homebrew, `~/.local/bin`, `~/.deno/bin` and the WinGet folders.

---

## 9. Naming leftovers

The app was renamed twice. User-visible text says **ByteBoost** everywhere, but these internal
names remain on purpose (renaming them would break existing installs or caches):
the Cargo package `parcel-downloads`, `extension/parcel.js`, the `.parcel-*` temporary files.
Old data folders `ParcelDownloads` and `GrabbitIDM` are migrated to `ByteBoost` on first run.
