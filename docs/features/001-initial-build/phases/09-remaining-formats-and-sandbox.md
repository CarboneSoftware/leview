# Phase 09 — Remaining formats and sandbox

Feature: 001-initial-build
Verification: ui
Complexity: high
Review focus: security
Depends on: phase 07, phase 08

## Goal

Every image format of the analysis opens, including iPhone photos, vector drawings and camera RAW
files, on a Windows with no extra codecs. The process that reads images can no longer reach the user's
files or the network.

## Requirements covered

FR-05 (complete), NFR-08, NFR-09, NFR-12

## Tasks

- [ ] Sandbox: AppContainer without capabilities for the image worker, created on first use, with read
  and execute permission on the installation folder; removed on uninstall —
  `crates/leview-win/src/sandbox.rs`, `installer/leview.iss`
- [ ] vcpkg at its pinned tag, prepared by `cargo xtask fetch-native`; libheif with libde265 and dav1d
  only — `native/manifest.toml`, `xtask/`
- [ ] HEIC, HEIF and AVIF, with rotation, grids, 10 bits and alpha —
  `crates/leview-image/src/decode/heif.rs`
- [ ] SVG drawn again at each zoom level, with no external files, addresses or scripts, and system
  fonts loaded only if there is text — `crates/leview-image/src/decode/svg.rs`
- [ ] RAW (embedded preview), JPEG XL, JPEG 2000, PSD, TGA, DDS, EXR, HDR, QOI and PNM —
  `crates/leview-image/src/decode/`
- [ ] New formats in the format table, so that opening, registration and Settings include them —
  `crates/leview-core/src/formats.rs`
- [ ] Fixtures for each format, with a licence that allows it, and altered copies of each

## Acceptance criteria

- FR-05/AC-1 — Given a clean Windows 11 install with no codec extensions, when the user opens a valid
  file of each required format, then the image is displayed. *(every required format, on a clean
  Windows)*
- FR-05/AC-2 — Given a photo whose metadata says it was taken with the camera turned, when it is
  opened, then it is displayed upright. *(HEIC and AVIF)*
- FR-05/AC-3 — Given an image with transparency, when it is shown, then transparent areas are
  distinguishable from the image content. *(HEIC and AVIF)*
- FR-05/AC-4 — Given an image with an embedded colour profile, when it is shown, then its colours
  follow that profile. *(HEIC and AVIF)*
- P09/AC-1 — Given a valid file of each best-effort format of decision 0015, when it is opened, then
  the image is displayed.
- P09/AC-2 — Given the image worker in its sandbox, when a test build asks it to open a file of the
  user's folder by path or to connect to a local port, then both fail.
- P09/AC-3 — Given an SVG that refers to an image on the web, on the disk and to a script, when it is
  opened, then it is drawn without them and no connection or file access happens.
- P09/AC-4 — Given 1,000 altered copies of each new format, when they are opened, then each one gives
  a picture or an error and the UI process keeps running.
- P09/AC-5 — Given the sandbox is active, when `cargo xtask bench image` runs, then the limits of
  NFR-03 and NFR-04 are still met.
- P09/AC-6 — Given Leview is uninstalled, when the AppContainer profiles of the user are listed, then
  Leview's is gone.

## Verification

Type: ui

1. `cargo xtask fetch-native` (the first build of vcpkg takes several minutes), `cargo xtask
  fixtures`, `cargo xtask check`.
2. Open each new fixture, compare it with its reference picture and zoom an SVG to 1600 %.
3. Look at the image worker in Process Explorer or with a test: integrity level "AppContainer".
4. Install on a clean Windows 11 and open one file of each required format of FR-05, FR-20 and FR-32.
5. `cargo xtask bench image`.

## Risks and notes

- The Windows Home edition of this computer has no Windows Sandbox. The clean Windows is a virtual
  machine or a second computer: ask the user, and if there is none, report step 4 as not checked.
- A program inside `%LOCALAPPDATA%` is not readable by AppContainers by default: without the
  permission of the first task, the worker does not start.
- Fallback if AppContainer does not work: a restricted token at low integrity, with P09/AC-2 checked
  against it. Report it as a deviation.
- libheif is the component with the most security notices. Use the newest version available in vcpkg
  and note it in the report.
- `psd` is an old crate. If it fails on real files, PSD leaves the table of decision 0015.
