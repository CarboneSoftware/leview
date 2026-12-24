# Phase 18 — Trim audio

Feature: 001-initial-build
Verification: ui
Complexity: low
Review focus: none
Depends on: phase 17

## Goal

The user keeps one part of a song and saves it with its tags and cover, using the editor and the rules
of the video trim.

## Requirements covered

FR-37, FR-45 (editor keys in music), BR-01, BR-02, BR-03, BR-08

## Tasks

- [ ] Rules for songs in `plan_export` (section 5.7), with tests for every audio format —
  `crates/leview-core/src/export_plan.rs`
- [ ] Tags and cover kept in each container, including Opus and Ogg, where the cover is a tag —
  `crates/leview-media/src/export.rs`
- [ ] Audio editor in the music window, with the strip, times and save flow of the video editor —
  `crates/leview/src/editor/audio.rs`, per `design/html/audio-editor-*`
- [ ] After saving, the player plays the copy

## Acceptance criteria

- FR-37/AC-1 — Given a song, when the user sets a start and an end and saves as copy, then the new
  file contains that range and keeps the original's tags and cover.
- FR-37/AC-2 — Given a song, when the user trims it, then the save, cancel and failure behaviour is
  that of FR-29.
- P18/AC-1 — Given an MP3, M4A, FLAC, OGG and Opus with tags and cover, when each is trimmed, then
  title, artist, album and cover are the same in the result.
- P18/AC-2 — Given an exact cut of a FLAC or WAV, when it is saved, then its samples are identical to
  those of the original in that range.
- P18/AC-3 — Given a WMA, when it is trimmed, then only "Save as copy" is available and the resulting
  format is stated beforehand.

## Verification

Type: ui

1. Work on copies of `target/fixtures/music/` in a temporary folder.
2. Trim one song of each format, quick and exact, and read duration and tags with `ffprobe`.
3. Repeat the cancel, close and failure checks of phase 17 with a song.
4. Compare with `design/screenshots/audio-editor-*.png`.

## Risks and notes

- In audio almost every frame is a keyframe, so a quick cut starts within some hundredths of a second.
  Show the notice about the start only when the difference reaches a tenth.
- Reuse the video editor. If a component needs a copy to serve both, change the component.
