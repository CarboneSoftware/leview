# Leview

Leview is a free Windows 11 application, made by Servaltek, that opens images, videos and music without
extra codecs and offers the edits people use most: crop, rotate, draw, write and trim. It is a file
opener, not a library: it indexes nothing. It stays in the background and starts with Windows until
the user turns that off. It is written in Rust with GPUI and distributed from the GitHub repository
`CarboneSoftware/leview`.

Documents language: English

State: version 1.0.0 is built and tested, but not published. Publishing waits for the public key of the
updates and for the upload of our build of libmpv to GitHub: see [releasing](releasing.md).

## Repositories

| Repository | Path | Role |
| --- | --- | --- |
| leview | .. | The application, its installer and these documents |

## Architecture at a glance

- One UI process owns every window and never parses a user's file.
- Files are read by separate processes: an image worker per media window (sandboxed; in the background,
  one more waits for the next image), a media worker per player window (libmpv), an export worker per image
  save, a process for each print, and FFmpeg for video and audio cuts.
- Messages are JSON lines over pipes; pixels go through shared memory.
- mpv draws the video on a child window. GPUI draws the controls above it, which needs one changed line
  in a vendored crate.

Decisions that shaped it: [0001 stack](decisions/0001-stack.md),
[0002 process model](decisions/0002-process-model.md),
[0003 vendored renderer](decisions/0003-vendored-gpui-renderer.md),
[0004 media engine](decisions/0004-media-engine.md),
[0005 image decoding](decisions/0005-image-decoding.md),
[0011 local checks and releases](decisions/0011-local-checks-and-releases.md),
[0016 background](decisions/0016-background.md),
[0017 our own build of libmpv](decisions/0017-own-libmpv-build.md).

## Stack

- Language and interface: Rust 1.100.1, GPUI 0.3.0.
- Media: libmpv 0.42 (our own build), FFmpeg 9.1, libheif, Rust image decoders.
- Editor drawing: Direct2D and DirectWrite.
- Storage: JSON files in `%LOCALAPPDATA%\Leview`.
- Tests: `cargo test`, GPUI test windows, UI Automation for end-to-end.
- Distribution: Inno Setup installer, GitHub Releases, minisign signature. No GitHub Actions.
- Licence: GPL-3.0-or-later.

## Features

| Feature | Status | Folder |
| --- | --- | --- |
| 001 Initial build | done | features/001-initial-build/ |

## Where things are

- Requirements and plans: `features/NNN-<slug>/`
- Design of the interface: `features/001-initial-build/design/`
- Decisions: `decisions/`
- Deviations from the plan and known limits: `features/001-initial-build/progress.md`
- How to release: `releasing.md`
- Commands, conventions: `AGENTS.md` at the root, imported by `CLAUDE.md`
