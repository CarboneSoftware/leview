# Phase 17 — Trim, rotate and mute a video

Feature: 001-initial-build
Verification: ui
Complexity: high
Review focus: security
Depends on: phase 11, phase 16

## Goal

The user marks the part of a video to keep, checks it, and saves it in seconds or with an exact cut.
The same editor turns a video and removes its sound.

## Requirements covered

FR-29, FR-30, FR-45 (E, Ctrl+Z, Ctrl+Y, Ctrl+S in the video editor), NFR-09, BR-01, BR-02, BR-03,
BR-08

## Tasks

- [ ] `VideoEdit` with undo and redo, and `plan_export` (section 5.7), with tests for every container
  and for tracks that cannot be kept — `crates/leview-core/src/export_plan.rs`
- [ ] Real start of a quick cut with `ffprobe` — `crates/leview-media/src/probe.rs`
- [ ] ffmpeg job: argument list, progress, cancel, clear reasons for a full disk, no permission and
  file in use — `crates/leview-media/src/export.rs`
- [ ] Video editor: strip with two handles, times with tenths, "Start here", "End here", "Play
  selection", quick or exact, turn, remove sound — `crates/leview/src/editor/video.rs`, per
  `design/html/video-editor-*`
- [ ] Turn and mute shown in the player while editing, with the mpv options
- [ ] Save dialog for video, with its notices, and replacing after confirming; the player releases the
  file first — `crates/leview/src/editor/save_dialog.rs`
- [ ] Progress, cancel, closing during a save, failure, and the result shown in the player
- [ ] Fixtures: keyframes every 10 s, several tracks, FLV, 10-bit, variable frame rate

## Acceptance criteria

- FR-29/AC-1 — Given the trim tool, when the user drags the start and end handles or sets them at the
  current position, then the selected range and its duration are shown, and it can be played before
  saving.
- FR-29/AC-2 — Given a quick cut, when it is saved, then the result contains the whole selected range,
  its quality is the original's, and the user was told before saving the actual start time.
- FR-29/AC-3 — Given an exact cut, when it is saved, then the result starts and ends within one frame
  of the chosen points.
- FR-29/AC-4 — Given a save in progress, when it runs, then progress is visible and it can be
  cancelled; cancelling leaves no partial file.
- FR-29/AC-5 — Given a video with several audio and subtitle tracks, when it is trimmed, then the
  result keeps them; any track that cannot be kept is announced before saving.
- FR-29/AC-6 — Given a format Leview cannot write, when the user saves, then only "Save as copy" is
  available and the format of the result is stated beforehand.
- FR-29/AC-7 — Given a save in progress, when the user closes the window, then Leview asks whether to
  wait or cancel.
- FR-29/AC-8 — Given a save that fails, when it happens, then the reason is shown and the original is
  intact.
- FR-30/AC-1 — Given a video recorded sideways, when the user rotates it by 90° steps and saves, then
  the result plays in the chosen orientation.
- FR-30/AC-2 — Given a video with sound, when the user removes the sound and saves, then the result
  has no audio tracks and the picture keeps its quality.
- P17/AC-1 — Given any save, when it ends, fails or is cancelled, then the SHA-256 of the original is
  the same unless "Replace original" was confirmed.
- P17/AC-2 — Given a quick cut of a 2 GB video, when it is saved on an SSD, then it takes under 30 s.
- P17/AC-3 — Given a file name with quotes, `%`, `&`, a leading `-` or emoji, when the video is saved,
  then it works and nothing else is executed.
- P17/AC-4 — Given a video turned 90° in MP4 without other changes, when it is saved, then its picture
  is not compressed again.
- P17/AC-5 — Given a playlist renamed as a video, when it is opened in the editor, then neither
  ffprobe nor ffmpeg reads the files it names.
- P17/AC-6 — Given a user who opens a video, trims it and saves a copy, when the steps are counted,
  then they are at most eight clicks or keys, without instructions.

## Verification

Type: ui

1. Work on copies in a temporary folder and write down their SHA-256.
2. On `target/fixtures/video/keyframes-10s.mp4`, which shows its frame number: a quick cut and an
  exact cut from 0:12 to 0:25. Read the first and last frame of each result.
3. Read the tracks of the results with `ffprobe`. Trim an FLV and read the notices.
4. Cancel a save, close the window during another, and end `ffmpeg.exe` from outside. No temporary
  file remains.
5. Turn and mute a video, alone and with a cut, and open the result in another player.

## Risks and notes

- With a quick cut the start moves to the previous keyframe. The panel shows that time before saving,
  and it must be the same in the file.
- Sound frames do not end on video frames. "Within one frame" refers to the picture.
- Check the free space before starting: the quick cut needs about the size of the selection.
- x264 and x265 use every core. Start ffmpeg with below-normal priority so that Leview keeps answering
  in under 100 ms.
