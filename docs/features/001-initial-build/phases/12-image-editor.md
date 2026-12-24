# Phase 12 — Image editor

Feature: 001-initial-build
Verification: ui
Complexity: high
Review focus: performance
Depends on: phase 11

## Goal

The user presses E, crops, turns, straightens and adjusts the image, undoes and redoes each step, and
saves with the dialog of phase 11. Nothing is lost by leaving without saving.

## Requirements covered

FR-09 (AC-3), FR-11 (AC-1, AC-2, AC-3, AC-5), FR-12, FR-16, FR-18 (with edits), FR-45 (E, Ctrl+Z,
Ctrl+Y), NFR-03, BR-08

## Tasks

- [ ] `EditDoc`, its transform T and `History` (section 4), with tests of every combination of turn,
  flip, angle and crop — `crates/leview-core/src/edit/`
- [ ] `compose` with geometry and adjustments, from smaller versions of the picture when zoomed out —
  `crates/leview-image/src/compose/`
- [ ] The export worker uses the same `compose`; test that preview and result are equal within
  rounding
- [ ] Edit mode in the media window: tools, options panel at the right, or below in a narrow window;
  undo, redo, "Not saved", Leave, Save — `crates/leview/src/editor/`, per `design/html/image-editor-*`
  (light, crop, rotate, adjust, narrow)
- [ ] Crop: frame with handles, proportions, size in pixels while adjusting; also with the keyboard
- [ ] Rotate, flip and straighten with grid and no empty corners
- [ ] Brightness, contrast and saturation with reset for each one
- [ ] Question on leaving, closing or changing file with unsaved edits — per `image-editor-leave-*`
- [ ] Edit disabled with its explanation for animated images — per `image-viewer-animated-paused-*`
- [ ] `cargo xtask bench edit`

## Acceptance criteria

- FR-09/AC-3 — Given an animated image, when the user looks for the edit command, then it is disabled
  with an explanation that animated images cannot be edited.
- FR-11/AC-1 — Given an edit session, when the user undoes and redoes, then every change since the
  session began can be reverted and reapplied one step at a time.
- FR-11/AC-2 — Given unsaved changes, when the user closes the window, moves to another file or leaves
  edit mode, then Leview asks whether to save, discard or stay.
- FR-11/AC-3 — Given an edit session, when the user zooms or pans, then edits stay aligned with the
  image.
- FR-11/AC-5 — Given a file whose format can be viewed but not written (BR-02), when the user edits
  it, then all tools work and saving offers only a copy.
- FR-12/AC-1 — Given the crop tool, when the user adjusts the frame and applies it, then only the area
  inside remains, and the resulting size in pixels is visible while adjusting.
- FR-12/AC-2 — Given the crop tool, when the user picks a proportion — free, original, 1:1, 4:3, 3:2
  or 16:9 — then the frame keeps it.
- FR-12/AC-3 — Given an image, when the user rotates it, then it turns 90° left or right; when they
  flip it, then it mirrors horizontally or vertically.
- FR-12/AC-4 — Given the straighten control, when the user sets an angle between -45° and 45°, then
  the image turns by that angle, a grid helps align it, and the result has no empty corners.
- FR-16/AC-1 — Given the adjustment controls, when the user moves brightness, contrast or saturation,
  then the image previews the change immediately.
- FR-16/AC-2 — Given adjusted values, when the user resets a control, then the image returns to its
  original value for that control.
- FR-18/AC-1 — Given an edited image, when the user saves as copy, then a new file is created with the
  edits, the suggested name differs from the original's and the original is unchanged. *(with edits)*
- FR-18/AC-3 — Given an edited JPEG, PNG, WebP, TIFF or BMP, when the user chooses "Replace original"
  and confirms, then the file holds the edited image under the same name. *(with edits)*
- FR-18/AC-8 — Given a save that fails — disk full, no permission, file in use — when it happens, then
  the reason is shown, the edits are kept in the session and the original is intact. *(with edits)*
- P12/AC-1 — Given a 12-megapixel image, when a slider of adjustments or the angle moves, then the
  picture follows in under 100 ms.
- P12/AC-2 — Given an image cropped, turned, flipped and straightened, when it is saved as PNG, then
  the file equals the preview at 100 %, with at most 2 levels of difference per channel.
- P12/AC-3 — Given a crop applied, when the user goes back to the crop tool, then the whole picture is
  available again.
- P12/AC-4 — Given the editor, when it is used only with the keyboard, then every tool can be chosen,
  applied and undone.
- P12/AC-5 — Given a user who opens a photo, crops it and saves a copy, when the steps are counted,
  then they are at most six clicks or keys, without instructions.

## Verification

Type: ui

1. Edit `target/fixtures/image/chart.png`, a test card with marked corners, so that every turn and
  flip can be read in the result.
2. Undo to the start and redo to the end; the result is the same as without undoing.
3. Close, press Next and leave with unsaved edits, and test the three answers each time.
4. Edit a HEIC and a RAW and save.
5. `cargo xtask bench edit`.

## Risks and notes

- Keep one full copy of the pixels in the UI process while editing, not one per step.
- A 268-megapixel image cannot follow in 100 ms at full size. Compose at the size of the screen.
- Straightening reduces the largest possible crop; keep the user's proportion when it is adjusted.
- Shortcuts of the viewer (arrows, Delete) must not act on the file while editing.
