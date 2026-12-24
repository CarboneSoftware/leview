# Phase 03 — Play a video

Feature: 001-initial-build
Verification: ui
Complexity: high
Review focus: security, performance
Depends on: phase 02

## Goal

The user opens a video in any promised format and it plays with picture and sound, with the full set
of controls over it: play, timeline, times, volume and full screen.

## Requirements covered

FR-01 (AC-4), FR-06 (AC-4), FR-20, FR-21, FR-22, FR-23, FR-45 (player keys), NFR-03, NFR-04, NFR-06,
NFR-08, NFR-09, BR-07

## Tasks

- [ ] **First, the check that decides the approach:** real mpv in a child window under GPUI, with
  controls drawn over it, while resizing, in full screen and after ending the media worker. If it
  fails, stop and report before going on — `crates/leview/src/player/surface.rs`
- [ ] `cargo xtask fetch-native`: download by manifest, verify SHA-256, extract, and place the files
  next to the built executable — `native/manifest.toml`, `xtask/`
- [ ] libmpv bindings and media worker: commands `load` to `speed` and events of section 5.3, with the
  fixed options of section 5.4. Load the DLL only in the media worker —
  `crates/leview-media/src/{mpv,worker}.rs`
- [ ] Video formats in the format table, with signatures — `crates/leview-core/src/formats.rs`
- [ ] Player view: 72 px bar over the picture, play, timeline with time label, elapsed and remaining
  or total time, volume and mute, full screen, controls and pointer hidden after 3 s, last frame with
  "Play again" — `crates/leview/src/player/`, per `design/html/video-player-*` (paused, loading,
  muted, ended, total-time, full-screen, narrow, controls-hidden, sound-unsupported, damaged)
- [ ] Shared components: slider, notice — `crates/leview/src/ui/`
- [ ] Settings file with `volume` and `time_display` (section 4) —
  `crates/leview-core/src/settings.rs`
- [ ] Keep the screen on only while a video plays
- [ ] Player keys: Space, Left, Right, Up, Down, M, F, F11, Escape
- [ ] Video fixtures: every required container and codec, HDR, rotated, damaged part-way, sound that
  cannot be decoded; `cargo xtask bench video` (first frame, dropped frames, memory)
- [ ] Tests: a pixel test that fails if the renderer patch is lost; a local HTTP listener that must
  receive no connection when files with remote references are opened

## Acceptance criteria

- FR-01/AC-4 — Given a video or audio file, when it is opened, then playback starts without further
  action. *(video; audio in phase 05)*
- FR-06/AC-4 — Given a video that is damaged part-way, when playback reaches the damage, then playback
  continues past it when possible, or stops with a message.
- FR-20/AC-1 — Given a clean Windows 11 install with no codec extensions, when the user opens a valid
  file of each required container and codec, then it plays with picture and sound. *(on this computer;
  the clean Windows is checked in phases 09 and 20)*
- FR-20/AC-2 — Given an HDR video on a standard screen, when it plays, then its colours look natural
  rather than washed out.
- FR-20/AC-3 — Given a video recorded with a turned phone, when it is opened, then it is displayed
  upright.
- FR-20/AC-4 — Given a video whose sound cannot be decoded, when it is opened, then the picture plays
  and a message says the sound is not supported.
- FR-21/AC-1 — Given a file playing, when the user presses the play/pause control or the space bar,
  then playback pauses or resumes at the same point.
- FR-21/AC-2 — Given a file playing, when the user jumps back or forward with the keyboard, then the
  position moves by 5 seconds.
- FR-21/AC-3 — Given the volume control, when the user changes it or mutes, then only that window
  changes, and the next window opened starts with the last volume used.
- FR-21/AC-4 — Given a video, when the user double-clicks the picture or uses the full-screen control,
  then the video fills the screen; Escape returns to the window.
- FR-21/AC-5 — Given a video playing, when the pointer is still for 3 seconds, then the controls and
  the pointer hide; they return when the pointer moves.
- FR-21/AC-6 — Given a video playing, when the user does not touch the computer, then the screen does
  not turn off; when it is paused, then the normal Windows behaviour applies.
- FR-21/AC-7 — Given a video that reaches its end, when it finishes, then it stops on the last frame
  and offers to play it again; it does not advance to the next file.
- FR-22/AC-1 — Given a file open in a player, when the user clicks a point of the timeline or drags
  the handle, then playback continues from that point.
- FR-22/AC-2 — Given the pointer over the timeline, when it moves, then a label shows the time at that
  point, without changing playback.
- FR-22/AC-3 — Given a file one hour long or more, when times are shown, then they use `h:mm:ss`;
  shorter files use `m:ss`.
- FR-23/AC-1 — Given a 10:00 file at 4:00, when remaining time is selected, then the player shows
  `4:00` and `-6:00`.
- FR-23/AC-2 — Given the same file, when the user clicks the second value, then it shows `10:00`.
- FR-23/AC-3 — Given the user switched the value, when another file is opened later, then the last
  choice is kept.
- P03/AC-1 — Given a 1080p H.264 video, when it is opened, then its first frame is visible in under
  1.5 s with Leview closed (median of ten runs).
- P03/AC-2 — Given a 1080p video at 60 frames per second, when it plays for 60 s, then under 0.5 % of
  its frames are dropped.
- P03/AC-3 — Given one window playing a 1080p video, when the private memory of all Leview processes
  is added, then it is under 300 MB.
- P03/AC-4 — Given a video playing, when its media worker is ended from outside, then the window shows
  a file error and other windows keep playing.
- P03/AC-5 — Given a video or playlist that refers to a web address, when it is opened, then no
  connection is made.
- P03/AC-6 — Given a playing video, when the window is resized, moved to full screen and back, then
  the picture follows without covering the controls.

## Verification

Type: ui

1. `cargo xtask fetch-native`, `cargo xtask fixtures`, `cargo xtask check`.
2. Open each file of `target/fixtures/video/`; look at a screenshot and the reported tracks.
3. Drive the controls with mouse and keyboard; leave the pointer still for 3 s; double-click the
  picture.
4. Open `damaged-middle.mpg` and `unknown-sound.avi`, and compare with the design states.
5. Run `powercfg /requests` in an administrator console if the user agrees, while playing and while
  paused; otherwise read the mpv property and say so.
6. `cargo xtask bench video`.

## Risks and notes

- Composition was tested with a simulated video window: resizing took 21 ms for ten changes with the
  video process hung. The first task repeats it with mpv.
- Fallback if composition fails: mpv's software renderer through shared memory. It costs memory
  bandwidth and may miss NFR-06 at 4K; that would be a deviation to report.
- mpv creates its own window inside the one it is given and disables it. Leview's child window must be
  disabled too, so the mouse reaches GPUI.
- `libmpv` comes from MinGW. Either create an import library for the MSVC linker and delay-load it, or
  load it at run time with its full path.
- FFmpeg cannot create VC-1 or WMV3 samples: download them with a licence that allows it.
