# Phase 14 — Pixelate and print

Feature: 001-initial-build
Verification: ui
Complexity: medium
Review focus: none
Depends on: phase 13

## Goal

The user hides faces, plates or data so that nobody can recover them from the saved file, and prints
an image with a preview.

## Requirements covered

FR-17, FR-19, FR-45 (Ctrl+P), BR-04

## Tasks

- [ ] `pixelate` object (section 4) and its drawing over everything below —
  `crates/leview-core/src/edit/objects.rs`, `crates/leview-image/src/compose/pixelate.rs`
- [ ] Tool with area and strength — per `design/html/image-editor-pixelate-*`
- [ ] Test that no trace of the hidden area remains: pixels, embedded preview, metadata and data after
  the end of the image
- [ ] Printers, their state and options (copies, orientation), and printing in bands —
  `crates/leview-win/src/print.rs`
- [ ] Print dialog with preview, "Fit to page" and "Actual size", no printer, sent, failure —
  `crates/leview/src/print/`, per `design/html/print-*`
- [ ] Print from the viewer and from the editor, with unsaved edits, through the same `compose`

## Acceptance criteria

- FR-17/AC-1 — Given the pixelate tool, when the user marks an area, then its content becomes
  unreadable and the strength can be changed.
- FR-17/AC-2 — Given an image saved with pixelated areas, when the saved file is inspected with
  another program, then neither the picture nor its embedded preview contains the hidden content
  (BR-04).
- FR-19/AC-1 — Given an open image, when the user prints it, then a preview is shown and they can
  choose printer, copies, orientation, and between fitting the page or using the actual size.
- FR-19/AC-2 — Given unsaved edits, when the user prints, then the printed image includes them.
- FR-19/AC-3 — Given no printer is available, when the user prints, then a message says so.
- P14/AC-1 — Given a pixelated area over a text object, when the image is saved, then the text cannot
  be read either.
- P14/AC-2 — Given a printed line of text 20 px high, when it is pixelated with the lowest strength,
  then a person cannot read it.
- P14/AC-3 — Given an image of 300 dots per inch and 1,200 px wide, when it is printed at actual size,
  then it measures 101.6 mm; without resolution data, 96 dots per inch are used.
- P14/AC-4 — Given a print that fails, when it happens, then a notice gives the reason.

## Verification

Type: ui

1. Pixelate a plate in `target/fixtures/image/plate.jpg`, which has an embedded preview; save and
  inspect the file with an EXIF reader and as raw bytes.
2. Print to "Microsoft Print to PDF" and measure the result. Ask the user before using a real printer.
3. For "no printer", use the test double of `leview-win`; do not remove the user's printers.
4. Print with unsaved edits.

## Risks and notes

- A mosaic can sometimes be reversed when blocks are small and the text is known. The minimum of 8 px
  per block and at most 8 blocks along the shorter side come from there: do not lower them.
- Blocks are calculated from the final pixels, not from a reduced preview, so that the preview and the
  file agree.
- Paper size is the printer's own setting (answer 9 of the design questions).
