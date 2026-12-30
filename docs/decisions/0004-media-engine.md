# 0004 — libmpv for playback, FFmpeg command line for export

Status: accepted
Date: 2026-12-24
Feature: 001-initial-build

## Context

Every container and codec of FR-20 and FR-32 must work with no codec extensions, with hardware decoding,
HDR shown on standard screens, subtitles including ASS, speed without changing pitch, and tracks. Export
needs cutting with and without compressing again (FR-29, FR-30, FR-37).

## Decision

- Playback: libmpv 0.42.0, official GPL build, in the media worker, drawing in a child window (`wid`).
- Information and export: `ffprobe.exe` and `ffmpeg.exe` 9.1 (GyanD essentials build), one process per
  job, with a progress pipe.
- Both are downloaded by `cargo xtask fetch-native`, pinned by SHA-256.

## Alternatives considered

- Windows Media Foundation — depends on codec extensions, which FR-20 excludes.
- libVLC — comparable, but larger, with many plugin files and less control over tone mapping and frame
  stepping.
- GStreamer — flexible, but a larger set of files and more work for the same result.
- FFmpeg libraries with our own player — audio and video synchronisation, subtitles and tone mapping
  would be ours to write.
- FFmpeg libraries for export — a crash would be in our process, and cancelling is harder than ending a
  process.

## Consequences

- One engine covers video and music, so both players behave alike.
- The GPL builds decide Leview's licence. See 0010.
- They are most of the installer: about 63 MB and 35 MB in their own archives. The limit is 150 MB.
- The media worker is not in the AppContainer sandbox, because it needs graphics, sound and paths. It
  still is a separate process, without administrator rights, with scripts, configuration, network and
  external references off.
- Applied on 2026-12-30: libmpv is our own build of 0.42.0 instead of the official one. See 0017.
