# Phase 13 — Draw, text and shapes

Feature: 001-initial-build
Verification: ui
Complexity: high
Review focus: none
Depends on: phase 12

## Goal

The user draws freehand, writes text and adds shapes on the image. Everything placed can be selected,
moved, resized, restyled or deleted until the image is saved.

## Requirements covered

FR-11 (AC-4), FR-13, FR-14, FR-15, FR-45 (AC-2)

## Tasks

- [ ] Objects `stroke`, `text` and `shape` in `EditDoc`, with their placement, hit test and Shift
  rules — `crates/leview-core/src/edit/objects.rs`
- [ ] Their drawing in `compose` with Direct2D and DirectWrite, including colour emoji —
  `crates/leview-image/src/compose/objects.rs`
- [ ] Selection shared by all objects: frame, handles, turn, order, delete; also with the keyboard —
  `crates/leview/src/editor/selection.rs`, per `design/html/image-editor-selected-*`
- [ ] Draw: smooth stroke, colour, thickness, opacity — per `image-editor-draw-*`
- [ ] Text written on the image: caret, selection, line breaks, input methods, font, size, colour,
  bold, italic — `crates/leview/src/editor/text.rs`, per `image-editor-text-*`
- [ ] Shapes: rectangle, ellipse, triangle, line and arrow; solid or outline — per
  `image-editor-shapes-*`
- [ ] List of installed fonts, each name in its own font — `crates/leview-win/src/fonts.rs`

## Acceptance criteria

- FR-11/AC-4 — Given text, a shape or a stroke already placed, when the user selects it, then it can
  be moved, resized, restyled or deleted.
- FR-13/AC-1 — Given the drawing tool, when the user drags over the image, then a freehand stroke
  follows the pointer.
- FR-13/AC-2 — Given the drawing tool, when the user changes colour, thickness or opacity, then the
  next strokes use those values.
- FR-14/AC-1 — Given the text tool, when the user clicks on the image and types, then the text appears
  there, including accented characters, emoji and line breaks.
- FR-14/AC-2 — Given a text, when the user changes font, size, colour, bold or italic, then it updates
  at once.
- FR-14/AC-3 — Given a text already placed, when the user double-clicks it, then its content can be
  edited.
- FR-15/AC-1 — Given a shape tool, when the user drags on the image, then the shape is drawn between
  the two points.
- FR-15/AC-2 — Given a rectangle, ellipse or triangle, when the user chooses solid or outline, then it
  is drawn filled or as an outline only.
- FR-15/AC-3 — Given any shape, when the user changes colour, opacity or outline thickness, then it
  updates at once.
- FR-15/AC-4 — Given the Shift key held while drawing, when the shape is a rectangle or ellipse, then
  it is a square or circle; when it is a line or arrow, then it snaps to 45° steps.
- FR-45/AC-2 — Given a text being typed in the editor, when the user presses single-letter keys,
  Space, Delete or arrows, then they act on the text and not as shortcuts.
- P13/AC-1 — Given text with accents, emoji and two lines, a stroke and an arrow, when the image is
  saved, then the file shows them as in the preview.
- P13/AC-2 — Given objects placed, when the image is then turned, flipped or cropped, then they stay
  on the same point of the picture and can still be edited.
- P13/AC-3 — Given an image turned 90°, when a text is added, then it is written upright for the user.
- P13/AC-4 — Given a stroke in progress, when the pointer moves, then the line follows in under 100 ms
  on a 12-megapixel image.
- P13/AC-5 — Given each change of an object (place, move, resize, restyle, delete), when the user
  undoes, then exactly that change is reverted.

## Verification

Type: ui

1. On `chart.png`, place one object of each kind, select and change each one, then undo and redo
  everything.
2. Type `Ñandú, ¿qué tal? 🙂` with a line break; use Space, Delete, arrows, `I`, `F` and `M` inside
  the text: none acts as a shortcut.
3. Draw with Shift held: square, circle, line at 45°.
4. Zoom to 400 % and to "Fit" and check that objects stay aligned.
5. Save as PNG and compare with the preview.

## Risks and notes

- The text core comes from the text field of phase 06. Here it draws through DirectWrite so that the
  caret matches the saved text.
- Moving a slider or dragging makes one undo step, not one per movement.
- A font may disappear between sessions only while the editor is open; DirectWrite then substitutes
  it. No handling is needed.
