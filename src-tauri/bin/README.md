# Sidecar binaries (ffmpeg, yt-dlp, Deno)

This directory must contain the programs bundled as **Tauri sidecars**
(declared as `"externalBin": ["bin/ffmpeg", "bin/yt-dlp", "bin/deno"]` in `tauri.conf.json`).

## Required files

Tauri resolves a sidecar named `bin/<name>` to a platform-specific file
`<name>-<host-target-triple>[.exe]`. On Windows:

```
src-tauri/bin/ffmpeg-x86_64-pc-windows-msvc.exe
src-tauri/bin/yt-dlp-x86_64-pc-windows-msvc.exe
src-tauri/bin/deno-x86_64-pc-windows-msvc.exe
```

(On other platforms, name them `<name>-<triple>` matching `rustc -Vv` `host:`.
The Linux build fetches its own in `scripts/linux/build.sh`.)

## Getting them on Windows

Run, from the repository root:

```powershell
powershell -ExecutionPolicy Bypass -File scripts/windows/fetch-binaries.ps1
```

The script downloads the programs, checks their SHA-256 and copies them here under
the names above. Add `-Force` to download them again.

- **ffmpeg** is a **pinned** gyan.dev build (9.1 "full_build"), checked against a fixed
  SHA-256. This exact file is allowed by Windows 11 **Smart App Control**; the
  previously bundled ffmpeg was blocked by it, so every conversion (e.g. to MP3) failed
  with `ffmpeg not found`. Before switching to another build, check that it runs on a PC
  where Smart App Control is on, then update the URL and hash in the script.
- **yt-dlp** is the latest release, checked against its `SHA2-256SUMS`.
- **Deno** is a pinned release, signed by Deno Land. yt-dlp needs a JavaScript runtime
  for YouTube.

## Notes

- The binaries are **large** and **git-ignored** (see `src-tauri/.gitignore`):
  only this `README.md` is committed.
- To run the Rust tests without them, empty files with the names above are enough
  (see `.github/workflows/ci.yml`).
- The gyan.dev "full_build" is licensed under the **GPL v3** (it is built with
  `--enable-gpl`), unlike the LGPL build used on Linux.
