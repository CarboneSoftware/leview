# Phase 15 — Player extras

Feature: 001-initial-build
Verification: ui
Complexity: medium
Review focus: none
Depends on: phase 05

## Goal

The user chooses audio track and subtitles, loads a subtitle file, changes the speed, and controls any
Leview player with the media keys and the Windows media controls.

## Requirements covered

FR-25, FR-26, FR-38, BR-07

## Tasks

- [ ] Commands `audio_track`, `subtitle_track`, `add_subtitle` and `subtitle_delay` —
  `crates/leview-media/src/worker.rs`
- [ ] Tracks menu over the video, with subtitle delay in steps of 0.1 s, and loading from a file —
  `crates/leview/src/player/tracks.rs`, per `design/html/video-player-tracks-*`
- [ ] Speed menu in video and music, from 0.25x to 2x in steps of 0.25x, and the value shown when it
  is not 1x — per `video-player-speed-*`, `music-player-speed-*`
- [ ] Windows media controls per player: state, position, title, artist, cover, and their buttons —
  `crates/leview-win/src/smtc.rs`
- [ ] Track names from language codes, in the language of the interface —
  `crates/leview-win/src/locale.rs`
- [ ] Fixtures: video with two audio and three subtitle tracks; `.srt`, `.ass` and `.vtt` files beside
  a video

## Acceptance criteria

- FR-25/AC-1 — Given a video with several audio tracks, when the user opens the track menu, then the
  tracks are listed with their language or title, and choosing one changes the sound without
  restarting.
- FR-25/AC-2 — Given a video with embedded subtitles, when the user picks one, then it is shown;
  "None" hides it.
- FR-25/AC-3 — Given a subtitle file (SRT, ASS/SSA or VTT) with the same name as the video in the same
  folder, when the video is opened, then it is available in the menu.
- FR-25/AC-4 — Given any subtitle file, when the user loads it from the menu, then it is applied to
  the current video.
- FR-25/AC-5 — Given subtitles that appear early or late, when the user adjusts the delay, then they
  shift by that amount.
- FR-26/AC-1 — Given a video or audio file, when the user chooses a speed between 0.25x and 2x, then
  playback changes at once and the pitch of the sound is preserved.
- FR-26/AC-2 — Given a speed other than 1x, when it is active, then the player shows it; a newly
  opened window starts at 1x.
- FR-38/AC-1 — Given a song playing, when the user opens a video, then both sound until the user
  pauses one.
- FR-38/AC-2 — Given one Leview player, when the user presses the play/pause, next or previous media
  key, then the player responds even if its window is not in front.
- FR-38/AC-3 — Given a song playing, when the user opens the Windows media controls, then its title,
  artist and cover are shown.
- FR-38/AC-4 — Given several Leview players, when a media key is pressed, then only the one shown as
  current by Windows responds.
- P15/AC-1 — Given subtitles or a menu over a video, when both are shown, then the menu is above and
  the controls do not cover the subtitles for longer than they are visible.
- P15/AC-2 — Given a subtitle file that refers to fonts or images outside it, when it is loaded, then
  no connection is made.
- P15/AC-3 — Given a song playing in one window and a video paused in another, when Next is pressed on
  the keyboard, then only the player shown by Windows changes.

## Verification

Type: ui

1. Open `target/fixtures/tracks/two-audio.mkv`; change tracks while it plays and check with the mpv
  properties and by ear with the user if possible.
2. Load each subtitle format and shift it by ±0.5 s, comparing screenshots.
3. Change the speed and check the pitch on a 440 Hz tone.
4. With two players open, send media keys with `SendInput` and read the sessions of the Windows media
  controls.

## Risks and notes

- Two sets of media controls in one process have not been tested. If Windows joins them, move them to
  the media worker, which is one process per player, with a hidden window.
- mpv's own media controls stay off, or each player would appear twice.
- Media keys go to the session Windows considers current. Do not register global shortcuts.
