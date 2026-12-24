# Phase 16 — Timeline preview, resume and frames

Feature: 001-initial-build
Verification: ui
Complexity: medium
Review focus: performance
Depends on: phase 06, phase 10, phase 15

## Goal

The user sees a small picture of the video while pointing at the timeline, can continue a long video
where they left it, and saves the frame on screen as an image.

## Requirements covered

FR-24, FR-27, FR-31, FR-44 (video history), NFR-03, NFR-08

## Tasks

- [ ] `preview`: a second mpv instance in the media worker, started at the first use, drawing in
  memory; only the latest request is served — `crates/leview-media/src/preview.rs`
- [ ] Picture above the timeline with the time label, and the state before it is ready — per
  `design/html/video-player-timeline-{preview,pending}-*`
- [ ] Video history: rules of FR-27, limit of 200, off and clear — `crates/leview-core/src/history.rs`
- [ ] Offer to continue, for 10 s, without stopping playback — per `video-player-continue-*`
- [ ] "Video history" section in Settings — per `settings-*`, `settings-history-and-check-off-*`
- [ ] `save_frame` without subtitles, "Save frame" (Ctrl+Shift+S) as PNG beside the video, and "Save
  frame as…" in More, with JPEG — per `video-player-frame-saved-*`
- [ ] `cargo xtask bench preview`

## Acceptance criteria

- FR-24/AC-1 — Given a video, when the pointer rests on a point of the timeline, then a small picture
  of the video near that moment appears with the time label.
- FR-24/AC-2 — Given the picture is not ready yet, when the pointer moves, then the time label still
  appears at once and playback does not stutter.
- FR-27/AC-1 — Given a 90-minute video closed at 43:10, when it is opened again, then it starts from
  the beginning and offers "Continue from 43:10" for at least 10 seconds without blocking playback.
- FR-27/AC-2 — Given a video closed in its first 30 seconds or its last 5 %, when it is opened again,
  then nothing is offered.
- FR-27/AC-3 — Given the settings, when the user turns the feature off, then no new positions are
  stored; when they clear the history, then all stored positions are deleted.
- FR-27/AC-4 — Given more than 200 stored videos, when a new one is stored, then the oldest is
  discarded.
- FR-31/AC-1 — Given a video paused or playing, when the user saves the frame, then the picture
  visible at that moment is saved at the video's resolution as PNG or JPEG.
- FR-31/AC-2 — Given subtitles are showing, when the frame is saved, then the image does not include
  them.
- FR-44/AC-1 — Given any window, when the user opens settings, then every option above is available
  and changes apply without a Save button. *(video history)*
- P16/AC-1 — Given a 1080p video of two hours, when the pointer rests on the timeline, then the
  picture appears in under 300 ms (median of twenty points).
- P16/AC-2 — Given a 1080p video at 60 frames per second, when the pointer moves along the timeline
  for 10 s, then under 0.5 % of its frames are dropped.
- P16/AC-3 — Given a video in a folder without write permission, when the frame is saved, then "Save
  frame as…" opens instead of failing.
- P16/AC-4 — Given a name already in use, when the frame is saved, then the new file gets a different
  name and none is overwritten.
- P16/AC-5 — Given history turned off, when a long video is closed, then `history.json` does not
  change.

## Verification

Type: ui

1. `cargo xtask fixtures` creates `target/fixtures/video/long-90min.mkv` (small, with the time drawn
  on the picture) and `counter-1080p60.mp4`.
2. Point at several places of the timeline and read the time in the picture.
3. Close the long video at 43:10, at 0:20 and at 1:28:00, and open it again each time.
4. Save a frame with subtitles showing and read the time drawn on it.
5. `cargo xtask bench preview`.

## Risks and notes

- "Near that moment" allows the closest keyframe, which is faster than the exact frame.
- The preview uses software decoding so that it does not compete for the video hardware.
- Save the position when the window closes, when the file changes and before an update.
- A video of 90 minutes has its last 5 % from 1:25:30.
