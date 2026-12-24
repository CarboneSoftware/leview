# Phase 08 — Information panel

Feature: 001-initial-build
Verification: ui
Complexity: medium
Review focus: security
Depends on: phase 04, phase 05

## Goal

The user presses I and sees the details of the image, video or song they have open, without leaving
it: file, technical data, camera, tags and, when present, where it was taken.

## Requirements covered

FR-05 (AC-5), FR-10, FR-28, FR-36, FR-45 (I), NFR-08, NFR-10 (formats)

## Tasks

- [ ] `metadata` in the image worker: typed fields and the full list (section 5.5) —
  `crates/leview-image/src/metadata.rs`
- [ ] `ffprobe` job with a 10 s limit, at most 4 MB of answer, and conversion to `MediaFacts` —
  `crates/leview-media/src/probe.rs`
- [ ] Clean-up of texts that come from files: control and direction characters removed, 4,096
  characters per value, 2,000 values — `crates/leview-core/src/facts.rs`
- [ ] Dates, numbers, sizes and exposure values in the Windows regional format —
  `crates/leview-win/src/locale.rs`
- [ ] Side panel of 320 px with groups, values that can be selected and copied, "All metadata" that
  opens and closes — `crates/leview/src/info/`, per `design/html/information-panel-*`
- [ ] Panel in the three views, kept open when the file changes
- [ ] Map command: link of section 5.5, opened in the browser only on click
- [ ] Fixtures: photo with capture data and position, TIFF of three pages, video with several tracks,
  phone video with position, songs with extra tags

## Acceptance criteria

- FR-05/AC-5 — Given a TIFF with several pages, when it is opened, then the first page is shown and
  the information panel states the number of pages.
- FR-10/AC-1 — Given an open image, when the user opens the panel, then it shows: name, folder, size
  on disk, width and height in pixels, format, colour depth, file creation date and modification date.
- FR-10/AC-2 — Given a photo with capture metadata, when the panel is open, then it also shows the
  date taken, camera, lens, aperture, exposure time, ISO and focal length, omitting those that are
  missing.
- FR-10/AC-3 — Given a photo with GPS data, when the panel is open, then it shows the coordinates and
  a command to see them on a map, which opens the user's web browser.
- FR-10/AC-4 — Given any other metadata in the file, when the user expands "All metadata", then every
  readable name and value is listed.
- FR-10/AC-5 — Given the panel is open, when the user moves to another file, then the panel stays open
  and shows the new file's details.
- FR-10/AC-6 — Given any value in the panel, when the user selects it, then it can be copied.
- FR-28/AC-1 — Given an open video, when the user opens the information panel, then it shows: name,
  folder, size on disk, duration, container, resolution, frame rate, video codec, total bit rate,
  creation date and modification date.
- FR-28/AC-2 — Given a video with audio or subtitles, when the panel is open, then each audio track
  shows codec, channels, sample rate and language, and each subtitle track shows format and language.
- FR-28/AC-3 — Given a video with recording date, device or location metadata, when the panel is open,
  then those values are shown, with the same map command as FR-10.
- FR-28/AC-4 — Given the panel is open, when the video is playing, then playback is not interrupted.
- FR-36/AC-1 — Given an open song, when the user opens the information panel, then it shows: name,
  folder, size on disk, duration, format, codec, bit rate, sample rate, channels, creation date and
  modification date.
- FR-36/AC-2 — Given a song with tags, when the panel is open, then it shows title, artist, album,
  album artist, track number, year and genre, and lists any other tag under "All metadata".
- P08/AC-1 — Given the panel is opened, when the details take time to read, then the panel appears in
  under 100 ms and fills in as they arrive.
- P08/AC-2 — Given a file with tags of thousands of characters, line breaks or right-to-left marks,
  when the panel is open, then the texts stay in their place and Leview keeps working.
- P08/AC-3 — Given the panel is open, when no map command is clicked, then no connection is made and
  no browser opens.
- P08/AC-4 — Given a file with an impossible position (latitude 200), when the panel is open, then no
  position or map command is shown.

## Verification

Type: ui

1. Open each file of `target/fixtures/info/` and compare the values with those written in
  `target/fixtures/info/expected.json`.
2. Select a value, copy it and paste it into another program.
3. Move through a folder with the panel open. Open it while a video plays.
4. Click the map command once: the browser opens at the expected position.
5. Compare with `design/screenshots/information-panel-*.png`, also in Spanish.

## Risks and notes

- Two libraries read the same EXIF data (display and orientation). The panel must agree with the
  picture.
- The bit rate of a video is that of the whole file; for songs, that of the audio track.
- The creation date of a file changes when it is copied. It is still what FR-10 asks for.
