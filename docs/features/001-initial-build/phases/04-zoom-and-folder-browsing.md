# Phase 04 — Zoom and folder browsing

Feature: 001-initial-build
Verification: ui
Complexity: medium
Review focus: performance
Depends on: phase 03

## Goal

The user looks closely at any part of an image and moves through the images and videos of its folder
in the same window. Animated images move, and can be paused.

## Requirements covered

FR-03, FR-08, FR-09 (AC-1, AC-2), FR-05 (animated PNG, best effort), FR-45 (image keys and Page Up,
Page Down), NFR-03, BR-05

## Tasks

- [ ] `FolderSequence` with injected order and file checks, fully tested —
  `crates/leview-core/src/sequence.rs`
- [ ] Folder reading in the background: order of `StrCmpLogicalW`, without hidden files or subfolders,
  read again when the window is activated — `crates/leview-win/src/folder.rs`
- [ ] Zoom and position as pure logic: fit, 100 %, zoom on a point, limits from 10 % (or the fitted
  size, if smaller) to 3200 % — `crates/leview-core/src/viewport.rs`
- [ ] Image view: wheel, drag, Ctrl + arrows, `+` and `-`; the current texture scaled at once and
  replaced when the exact one arrives; margin around the visible region for smooth dragging —
  `crates/leview/src/viewer/`
- [ ] Bottom bar of 52 px: Previous, Next, Fit, 100 %, zoom slider and percentage; full screen with
  F11 and Escape — per `design/html/image-viewer-*` (zoomed, first, last, animated, full-screen,
  narrow, tooltip)
- [ ] Change of view inside a window between image, video and file error, keeping one window and
  stopping the player when leaving a video — `crates/leview/src/windows/media.rs`
- [ ] `prefetch` and `use_prefetched` for the previous and next image, keeping only the fitted picture
  — `crates/leview-image/src/worker.rs`
- [ ] `animate`: frames through the ring of shared memory, original delays, pause and resume with
  Space — `crates/leview-image/src/animate.rs`
- [ ] `cargo xtask bench browse`

## Acceptance criteria

- FR-03/AC-1 — Given a folder with `a.jpg`, `b.mp4`, `c.mp3` and `d.png`, when the user opens `a.jpg`
  and presses Next twice, then `b.mp4` plays and then `d.png` is shown, in the same window.
- FR-03/AC-2 — Given the first or last file of the sequence, when it is showing, then the control that
  would go further is disabled.
- FR-03/AC-3 — Given the next file was deleted or moved outside Leview, when the user presses Next,
  then Leview skips it and shows the one after it.
- FR-03/AC-4 — Given the next file cannot be opened, when the user reaches it, then the message of
  FR-06 is shown and Previous and Next still work.
- FR-08/AC-2 — Given an open image, when the user turns the mouse wheel over a point, then the zoom
  changes and that point stays under the pointer.
- FR-08/AC-3 — Given an image larger than the visible area, when the user drags it, then it moves with
  the pointer.
- FR-08/AC-4 — Given any zoom level, when the user chooses "Fit" or "100 %", then that view is
  applied, and the current zoom percentage is visible.
- FR-08/AC-5 — Given any image, when the user zooms, then levels from 10 % to at least 1600 % are
  reachable.
- FR-08/AC-6 — Given an open image, when the user toggles full screen, then only the image is shown
  and Escape returns to the window.
- FR-09/AC-1 — Given an animated GIF or WebP, when it is opened, then it animates at its own speed.
- FR-09/AC-2 — Given an animation, when the user pauses it, then the current frame stays still until
  resumed.
- P04/AC-1 — Given a folder of 12-megapixel JPEGs, when the user presses Next once per second, then
  each picture is visible in under 200 ms (median of twenty changes).
- P04/AC-2 — Given a folder with 10,000 images, when one is opened, then it is shown without waiting
  for the folder to be read, and Next works once it is.
- P04/AC-3 — Given a zoomed image, when it is dragged or Ctrl + arrows are pressed, then the picture
  follows in under 100 ms and never shows an area left blank for more than 200 ms.
- P04/AC-4 — Given a folder with `IMG_2.jpg`, `IMG_10.jpg` and a hidden `IMG_3.jpg`, when the user
  moves through it, then the order is `IMG_2`, `IMG_10`.
- P04/AC-5 — Given an animated image of 500 frames, when it plays for a minute, then the memory of the
  worker does not grow with the number of frames.

## Verification

Type: ui

1. `cargo xtask fixtures` creates `target/fixtures/folder-mixed/` (`a.jpg`, `b.mp4`, `c.mp3`,
  `d.png`), `folder-12mp/` and `folder-10000/`.
2. Walk `folder-mixed` with the buttons and with the keys. Delete the next file from outside and press
  Next. Put a damaged file in the sequence.
3. Zoom with the wheel over a recognisable point and check on a screenshot that it stays under the
  pointer.
4. Open `animated.gif`, `animated.webp` and `animated.png`; pause and resume.
5. `cargo xtask bench browse`.

## Risks and notes

- 100 % means one image pixel per physical pixel, not per design px.
- A wheel or touchpad can send many events per frame: join them and ask the worker only for the last
  state.
- Space pauses an animation only if no control has the keyboard focus (answer 3 of the design
  questions).
- The edit command of FR-09/AC-3 arrives with the editor, in phase 12.
