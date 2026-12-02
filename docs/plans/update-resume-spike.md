# Update download resume — spike

Status: research only, nothing implemented.

## Current behaviour

`electron-updater@6.8.11` `AppUpdater.executeDownload` creates
`temp-<installer-name>` in the updater cache with a random suffix
(`createTempUpdateFile`), runs the download into it, and on any failure calls
`removeFileIfAny()` — `downloadedUpdateHelper.clear()` plus `unlink(updateFile)`.
A failed attempt therefore leaves no partial file, and a process restart always
starts from zero. The range-parallel downloader added in 1.6.8 retries failed
2 MiB ranges three times *within one attempt*; it inherits the no-resume
behaviour across attempts because it writes to the path electron-updater hands
it.

## Options

1. **Stable partial + copy (recommended).**
   Override `httpExecutor.download` so it writes to
   `<cache>/omnicode-updates/<basename>.part` instead of the provided temp path.
   On entry: `stat` the partial; if non-empty, probe the remote with a 1-byte
   `Range` and resume from `size` when the total matches, otherwise truncate.
   After the last byte, verify size and `copyFile` to the destination path;
   keep the partial until the update is installed, delete it when the version
   changes or the sha check fails. Cost: one extra 115 MB copy (~1 s on SSD).
   Risks: a stale partial from a different build with the same name — key by
   basename plus remote total, discard on mismatch; never trust the partial for
   integrity (electron-updater's sha512 still decides).
2. **Fork `DebUpdater`.** Own the download and install path; more control and a
   natural place for resume, but duplicates updater internals and must track
   electron-updater changes.
3. **Do nothing.** Per-range retries cover transient drops; a crash or quit
   during a 115 MB download restarts it. Acceptable while the downloader makes
   the file arrive in minutes.

## Recommendation

Option 1 behind the existing `OMNICODE_DESKTOP_UPDATE_PARALLEL` switch (or a new
`OMNICODE_DESKTOP_UPDATE_RESUME=0` kill switch), with unit tests for the resume
planning (existing partial, mismatched total, sha failure cleanup). Do it only
if users report repeated restarts; the current per-range retry already removes
the common single-drop failure.
