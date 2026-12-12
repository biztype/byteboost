ByteBoost
=========

A fast download manager for Windows 10 and 11.

Getting started
  1. Put the ByteBoost folder wherever you like (for example in Documents) and
     run ByteBoost.exe. Nothing needs installing.
  2. Click "New" and paste a link, or use the browser extension (below).

  ByteBoost keeps its settings and download list in:
    %LOCALAPPDATA%\ByteBoost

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
  Delete the ByteBoost folder and %LOCALAPPDATA%\ByteBoost.
