ByteBoost
=========

A fast download manager for Windows 10 and 11.

Getting started
  For a standard installation, download and run ByteBoost-<version>-Setup.exe
  from the GitHub release. The installer adds ByteBoost to your Start menu
  and, unless you untick them, a desktop shortcut and a minimized start when
  you sign in, so the browser button always works. It installs for your Windows account
  and does not require administrator permission.

  ByteBoost keeps its settings and download list in:
    %LOCALAPPDATA%\ByteBoost

  To use the portable build instead, extract this ZIP folder anywhere and run
  ByteBoost.exe.

Browser extension
  The "extension" folder works in Chrome, Edge, Brave, Opera, Vivaldi and
  Firefox. Click "Browser" on the left in the app, or see extension\INSTALL.txt.

Videos and torrents (optional)
  YouTube, Instagram and other video sites use yt-dlp; torrents and magnet
  links use aria2. ByteBoost gets yt-dlp by itself with your first video. Settings
  shows how to get the others if they're missing:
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
