# Phase 05 — Music and queue

Feature: 001-initial-build
Verification: ui
Complexity: medium
Review focus: performance
Depends on: phase 03

## Goal

Opening one song plays its folder in order; opening several plays exactly those. The music window
shows cover, title, artist and album, with shuffle, repeat and the queue. Several files of any kind
can be opened together.

## Requirements covered

FR-01 (AC-4, audio), FR-02, FR-04 (AC-2), FR-21, FR-22 and FR-23 (music), FR-32, FR-33, FR-34, FR-35,
FR-45 (music keys), NFR-03, NFR-04, BR-05, BR-06, BR-07

## Tasks

- [ ] `Queue` (order, shuffle, repeat, failed songs) and `OpenPlan`, fully tested —
  `crates/leview-core/src/{queue,open_plan}.rs`
- [ ] Audio formats in the format table; ID3 before MP3 data, and MP4, MKV or WebM files without
  picture — `crates/leview-core/src/formats.rs`
- [ ] Command `song` in the image worker: tags, duration and cover — `crates/leview-image/src/song.rs`
- [ ] Media worker without video for songs; next song started when one ends —
  `crates/leview-media/src/worker.rs`
- [ ] Music window: cover or neutral picture, texts, player bar shared with video, shuffle, repeat,
  Previous and Next — `crates/leview/src/windows/music.rs`, per `design/html/music-player-*` (paused,
  loading, no-tags, shuffle-repeat, skipped, ended, total-time, muted, narrow)
- [ ] Queue panel that only draws visible rows and reads their tags as they appear — per
  `design/html/music-player-queue-*`
- [ ] `OpenPlan` in `app::open`: one music window for the songs, one window per image or video, dialog
  above ten — per `design/html/message-open-many-*`
- [ ] Shared component: dialog, with focus kept inside and Escape to cancel — `crates/leview/src/ui/`
- [ ] Audio fixtures for every required and best-effort format, with and without tags; `cargo xtask
  bench audio`

## Acceptance criteria

- FR-01/AC-4 — Given a video or audio file, when it is opened, then playback starts without further
  action. *(audio)*
- FR-02/AC-1 — Given ten selected songs, when they are opened together, then one music window opens
  with a queue of exactly those ten songs and plays the first. *(with the Open command, dropped files
  and the command line; File Explorer in phase 07)*
- FR-02/AC-2 — Given three selected images, when they are opened together, then three windows open.
  *(with the Open command, dropped files and the command line; File Explorer in phase 07)*
- FR-02/AC-3 — Given a selection of two images and four songs, when it is opened, then two media
  windows and one music window open. *(with the Open command, dropped files and the command line; File
  Explorer in phase 07)*
- FR-02/AC-4 — Given a selection with more than ten images and videos, when it is opened, then Leview
  asks for confirmation, stating how many windows will open, before opening them. *(with the Open
  command, dropped files and the command line; File Explorer in phase 07)*
- FR-04/AC-2 — Given the start screen, when several files are chosen or dropped, then they open
  following FR-02 and the start screen window is used for one of them.
- FR-32/AC-1 — Given a clean Windows 11 install with no codec extensions, when the user opens a valid
  file of each required format, then it plays. *(on this computer; the clean Windows is checked in
  phase 20)*
- FR-33/AC-1 — Given a song with tags and cover, when it plays, then the window shows cover, title,
  artist and album.
- FR-33/AC-2 — Given a song without tags or cover, when it plays, then the window shows the file name
  and a neutral image.
- FR-33/AC-3 — Given a music window, when it is minimised, then playback continues; when it is closed,
  then playback stops.
- FR-34/AC-1 — Given a folder of twelve songs, when the user opens the fourth, then it plays and the
  fifth follows without action.
- FR-34/AC-2 — Given a queue, when the user presses Next or Previous, then the corresponding song
  plays; Previous after the first 3 seconds of a song restarts it.
- FR-34/AC-3 — Given shuffle is on, when songs advance, then every song plays once before any repeats.
- FR-34/AC-4 — Given repeat is off, one or all, when the last song ends, then playback stops, repeats
  that song or restarts the queue respectively.
- FR-34/AC-5 — Given a song in the queue cannot be played, when its turn comes, then it is skipped and
  the user is told.
- FR-35/AC-1 — Given a music window, when the user opens the queue, then the songs are listed in
  playing order with the current one highlighted.
- FR-35/AC-2 — Given the queue is open, when the user picks a song, then it plays.
- P05/AC-1 — Given a song, when it is opened with Leview closed, then it sounds in under 1 s (event
  `audio_started`, median of ten runs).
- P05/AC-2 — Given one music window playing, when the private memory of all Leview processes is added,
  then it is under 100 MB.
- P05/AC-3 — Given a queue where no song can be played, when it is opened, then Leview says so and
  stops, without going round the queue forever.
- P05/AC-4 — Given a folder with 5,000 songs, when one is opened and the queue is shown, then the
  window answers in under 100 ms.
- P05/AC-5 — Given a music window, when the controls of FR-21, FR-22 and FR-23 that apply to sound are
  used, then they behave as in the video player.

## Verification

Type: ui

1. `cargo xtask fixtures` creates `target/fixtures/music/` (twelve short songs with tags, two
  without), `music-broken/` and one file per format.
2. Open the fourth song of `music/` and let it reach the fifth. Test Previous before and after 3 s,
  shuffle over a whole round, and the three repeat modes.
3. Open ten songs together, three images together, two images with four songs, and fourteen images.
4. Minimise the window while playing, then close it.
5. `cargo xtask bench audio`.

## Risks and notes

- The memory limit is tight with three processes. End the image worker after 30 s without requests and
  release the cover pixels once drawn.
- The first song must not wait for the folder to be read: play it, then complete the queue around it.
- A folder queue follows the order of BR-05, not the track number of the tags.
