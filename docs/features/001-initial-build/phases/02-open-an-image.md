# Phase 02 — Open an image

Feature: 001-initial-build
Verification: ui
Complexity: high
Review focus: security, performance
Depends on: phase 01

## Goal

The user opens a photo or a drawing in a common format and sees it, upright and with its colours, in
its own window. A file that cannot be opened explains why, and no file can close Leview. This phase
builds the worker processes that the rest of the product uses.

## Requirements covered

FR-01 (AC-2, AC-3), FR-04 (AC-1), FR-05 (AC-1 for JPEG, PNG, GIF, WebP, BMP, TIFF and ICO; AC-2, AC-3,
AC-4), FR-06 (AC-1, AC-2, AC-3), FR-08 (AC-1), FR-45 (Ctrl+O), NFR-03, NFR-04, NFR-07, NFR-09, BR-06

## Tasks

- [ ] Format table with signatures for this phase's formats, error kinds, message types and `WidePath`
  — `crates/leview-core/src/{formats,error,ipc}.rs`
- [ ] Start a process with only the chosen handles inherited, job object that ends children, pipes,
  shared memory — `crates/leview-win/src/{process,job,shm}.rs`
- [ ] Single instance: mutex, pipe and hand-over of files (section 5.2) —
  `crates/leview-win/src/instance.rs`
- [ ] Image worker with `open` and `render` (section 5.3): decoders, first frame of animations, first
  page of TIFF, EXIF orientation, ICC to sRGB, limits, high-quality reduction to the size of the stage
  — `crates/leview-image/src/{worker,decode,colour,render}.rs`
- [ ] Client side: requests with numbers, cancelled requests ignored, lengths checked, pixels copied
  out, worker restarted after a crash — `crates/leview/src/workers.rs`
- [ ] Media window with the image view: file name in the title bar, stage, loading state, grid behind
  transparent areas, picture fitted or at 100 % — `crates/leview/src/windows/media.rs`,
  `crates/leview/src/viewer/`, per `design/html/image-viewer-loading-*`, `image-viewer-transparent-*`
- [ ] File error view with its four reasons and "too large" —
  `crates/leview/src/viewer/file_error.rs`, per `design/html/file-error-*`
- [ ] Window rules of BR-06 in `app::open`: reuse a start screen, otherwise a new window —
  `crates/leview/src/app.rs`
- [ ] Cold start: with a file in the command line, start its worker before GPUI —
  `crates/leview/src/main.rs`
- [ ] `cargo xtask fixtures` for these formats, including damaged ones, and `cargo xtask bench image`
  — `xtask/`, `fixtures/manifest.toml`
- [ ] Tests: decoding of each format compared with a reference; 2,000 altered or truncated files that
  must give an error or a picture, never a crash of the UI process or a request without an answer

## Acceptance criteria

- FR-01/AC-2 — Given a Leview window already shows a file, when the user opens another file by any of
  the three methods, then the second file appears in a new window and the first window keeps its file,
  zoom, position and playback state. *(with the Open command, a dropped file and the command line;
  File Explorer is checked in phase 07, zoom and playback in 04 and 03)*
- FR-01/AC-3 — Given the start screen (FR-04) is showing, when the user opens a file from it, then the
  file opens in that same window. *(with the Open command, a dropped file and the command line; File
  Explorer is checked in phase 07, zoom and playback in 04 and 03)*
- FR-05/AC-1 — Given a clean Windows 11 install with no codec extensions, when the user opens a valid
  file of each required format, then the image is displayed. *(JPEG, PNG, GIF, WebP, BMP, TIFF and
  ICO; the rest in phase 09, together with the clean Windows)*
- FR-05/AC-2 — Given a photo whose metadata says it was taken with the camera turned, when it is
  opened, then it is displayed upright.
- FR-05/AC-3 — Given an image with transparency, when it is shown, then transparent areas are
  distinguishable from the image content.
- FR-05/AC-4 — Given an image with an embedded colour profile, when it is shown, then its colours
  follow that profile.
- FR-06/AC-1 — Given a damaged or unsupported file, when it is opened, then the window shows the file
  name and the reason in plain language: unsupported format, damaged file, file not found or no
  permission.
- FR-06/AC-2 — Given a PNG renamed to `.jpg`, when it is opened, then the image is displayed.
- FR-06/AC-3 — Given a file that cannot be opened in one window, when the error appears, then every
  other Leview window keeps working.
- FR-08/AC-1 — Given an image larger than the window, when it is opened, then it is fitted entirely
  inside the window; an image smaller than the window is shown at 100 %.
- P02/AC-1 — Given Leview closed, when a 12-megapixel JPEG is opened with the command line, then it is
  visible in under 1 s; with another window open, in under 500 ms (median of ten runs of `cargo xtask
  bench image`).
- P02/AC-2 — Given one window with a 12-megapixel JPEG, when the private memory of all `leview.exe`
  processes is added, then it is under 200 MB.
- P02/AC-3 — Given two windows with images, when the image worker of one is ended from outside, then
  both windows keep working, and the first shows its picture or a file error.
- P02/AC-4 — Given a file whose header declares a size over the limits, when it is opened, then the
  error screen appears and no memory is reserved for it.
- P02/AC-5 — Given the last window is closed while a file is loading, when the process list is read,
  then no `leview.exe` remains.

## Verification

Type: ui

1. `cargo xtask fixtures`, then `cargo xtask check`.
2. Open each file of `target/fixtures/image/` with `target\release\leview.exe <file>` and compare with
  its reference picture.
3. Open `rotated-exif.jpg`, `profile-adobe-rgb.jpg`, `transparent.png`, `png-named.jpg`,
  `truncated.jpg`, `not-an-image.jpg`, a path that does not exist and a file without read permission.
4. Drop a file on a window that shows another; open two more from the command line.
5. `cargo xtask bench image` and note the numbers in the report.

## Risks and notes

- Budget on the development computer: about 730 ms for the first GPUI frame and 40 ms to decode, in
  parallel. If the cold start is over 1 s, measure where the time goes before changing the design, and
  report it.
- The UI process compares the first 4 KB with the signatures to choose the view. It does nothing else
  with the content.
- `GetFileAttributes` or opening a file on a network drive can block for seconds: never on the UI
  thread.
- GPUI holds images in BGRA and has a 16,384 px limit per texture. The view never sends the whole
  picture, only what the stage shows.
- The worker has no sandbox yet. It arrives in phase 09, with the C decoders.
