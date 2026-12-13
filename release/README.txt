ByteBoost
=========

A fast download manager for Windows 10 and 11.

Getting started
  For a standard installation, download and run ByteBoost-<version>-Setup.exe
  from the GitHub release. The installer adds ByteBoost to your Start menu and
  can optionally add a desktop shortcut. It installs for your Windows account
  and does not require administrator permission.

  ByteBoost keeps its settings and download list in:
    %LOCALAPPDATA%\ByteBoost

  To use the portable build instead, extract this ZIP folder anywhere and run
  ByteBoost.exe.

Browser extension
  The "extension" folder works in Chrome, Edge, Brave, Opera, Vivaldi and
  Firefox. extension\INSTALL.txt has the steps for each browser.

Videos and torrents (optional)
  YouTube, Instagram and other video sites use yt-dlp; torrents and magnet
  links use aria2. ByteBoost shows how to get them in Options if they're missing:
    winget install yt-dlp.yt-dlp
    winget install DenoLand.Deno      (needed for YouTube)
    winget install Gyan.FFmpeg        (for HD videos)
    winget install aria2.aria2        (for torrents)

"Windows protected your PC"
  This release isn't signed with a paid code-signing certificate yet, so
  Windows SmartScreen may warn the first time. Click "More info", then
  "Run anyway". You can check the file matches the published one with
  SHA256SUMS.txt:
    Get-FileHash ByteBoost.exe -Algorithm SHA256

If something goes wrong
  ByteBoost saves crash reports in %LOCALAPPDATA%\ByteBoost\crash-reports.

Uninstalling
  Remove ByteBoost from Windows Settings > Apps. Your settings and download
  list in %LOCALAPPDATA%\ByteBoost are kept; delete that folder separately if
  you also want to remove your ByteBoost data.
