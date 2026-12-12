# Download behavior

## Recovered from the original

| Rule | Function | Implementation |
| --- | --- | --- |
| Recognize HTTP partial responses and parse byte bounds and full size from `Content-Range`. Read `Accept-Ranges` and distinguish an explicit `none`. | `0x58fb50`, `0x584b40` | Probe with a one-byte range and accept ranged transfers only with HTTP 206 and matching bounds. A whole-file response uses one connection. |
| Read ETag and Last-Modified metadata. The request header parser recognizes `If-Range`. | `0x58fb50`, `0x584b40`, `0x5defe0` | Save a strong ETag or Last-Modified with each partial plan. Resume only after the validator and size match. Send `If-Range` with each segment. |
| Read an optional server-supplied file name from Content-Disposition. | `0x58fb50` | Use the server's name when a URL has no file name. |
| Persist each queue's ordered list by its queue identifier and store its schedule separately. The main queue writes start day and time, stop time, enable flags, and a simultaneous-file setting. | `0x49e3b0`, `0x49ee60`, `0x49df20`, `0x529a90` | Keep named queues, their file order, and individual schedules in the download library. The simultaneous-file setting controls queue dispatch. |
| The scheduler's missing-setting fallbacks are start disabled, stop disabled, weekday mask `0x7f`, start 23:00, and stop 07:30. | `0x529ca0` | Apply those defaults in the local time zone. Overnight stop belongs to the preceding schedule day. |
| Store a speed-limit enable flag and a separate rate. | `0x5bdb20`, `0x5bdba0` | A configurable shared limit of 0 KiB/s selects unlimited speed. |

## Estimates and implementation choices

- The maximum connection setting was visible at `0x730cbc`, but the recovered references did not establish its default. Parcel uses eight connections by default and allows one to sixteen.
- The simultaneous-file setting was present in `0x529a90`, but no verified factory value was recovered from the scheduler loading and queue routines. Parcel uses two active queue transfers by default.
- The original creates or resumes file parts. Its split threshold and segment allocation formula are unverified. Parcel uses `min(max(1, floor(file size / 256 KiB)), configured connections)` parts, divides the file evenly, and adds any remainder to the last part. It preserves the previous partition on a safe resume.
- The original's scheduling loop was not established from the settings routines. Parcel checks the local clock while the window is open and dispatches each configured start or stop once in the matching minute.
- If a server does not confirm safe byte ranges with a usable validator, resuming starts the file again. When the destination name is used, Parcel tries a numbered name and keeps the existing file intact.
