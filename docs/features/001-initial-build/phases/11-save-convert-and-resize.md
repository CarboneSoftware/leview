# Phase 11 — Save, convert and resize

Feature: 001-initial-build
Verification: ui
Complexity: high
Review focus: none
Depends on: phase 09, phase 10

## Goal

The user saves an image as a copy, in another format or size if they want, or replaces the original
after confirming. A save that fails or is cancelled changes nothing. The editors of later phases save
through this.

## Requirements covered

FR-18, FR-45 (Ctrl+S), BR-01, BR-02, BR-03, BR-04, BR-08 (save in progress)

## Tasks

- [ ] Rules as pure logic: suggested name ("IMG_2043 (edited)", "IMG_2043 (1600)"), names not allowed
  by Windows, when replacing is possible and the reason when it is not, notices to show —
  `crates/leview-core/src/save.rs`
- [ ] Files written through a temporary one (section 5.8) — `crates/leview-win/src/save_file.rs`
- [ ] Export worker (section 5.3): resizing, JPEG, PNG, WebP, TIFF and BMP, white behind transparency,
  metadata blocks, progress — `crates/leview-image/src/{export,encode}.rs`
- [ ] `export_metadata` in the image worker: orientation, size, embedded preview removed —
  `crates/leview-image/src/metadata.rs`
- [ ] Save dialog: name, folder, format, quality with real size estimate, width and height linked or
  not, notices — `crates/leview/src/editor/save_dialog.rs`, per `design/html/save-image-*` (all
  states)
- [ ] Results: progress with cancel, copy shown in the viewer with "Copy saved" and "Show in folder",
  error dialog — per `save-image-saved`, `image-editor-save-error`
- [ ] "Save as" in the viewer, with Ctrl+S; closing the window during a save asks whether to wait or
  cancel
- [ ] Shared components: number field, progress — `crates/leview/src/ui/`

## Acceptance criteria

- FR-18/AC-1 — Given an edited image, when the user saves as copy, then a new file is created with the
  edits, the suggested name differs from the original's and the original is unchanged. *(with a
  resized image; edits are checked again in phase 12)*
- FR-18/AC-2 — Given an existing file with the chosen name, when the user saves as copy, then Leview
  asks before overwriting it.
- FR-18/AC-3 — Given an edited JPEG, PNG, WebP, TIFF or BMP, when the user chooses "Replace original"
  and confirms, then the file holds the edited image under the same name.
- FR-18/AC-4 — Given a HEIC, RAW, SVG or multi-page file, when the user saves, then "Replace original"
  is not available and the reason is stated.
- FR-18/AC-5 — Given the save options, when the user sets a new width or height, then the other
  follows the proportion unless unlocked.
- FR-18/AC-6 — Given JPEG or WebP as output, when the user changes the quality, then the estimated
  file size is shown.
- FR-18/AC-7 — Given an image with transparency saved as JPEG or BMP, when it is saved, then
  transparent areas become white and the user is told beforehand.
- FR-18/AC-8 — Given a save that fails — disk full, no permission, file in use — when it happens, then
  the reason is shown, the edits are kept in the session and the original is intact.
- P11/AC-1 — Given a JPEG with EXIF, position and embedded preview, when it is saved smaller, then the
  copy keeps date, camera and position, has orientation 1, its new size and no old preview.
- P11/AC-2 — Given a save in progress, when it is cancelled or the export worker is ended, then no new
  or temporary file remains and the original has the same SHA-256.
- P11/AC-3 — Given an animated image, when "Save as" is chosen, then the dialog says that only the
  frame shown is saved, and replacing is not available.
- P11/AC-4 — Given an image with more than 8 bits per channel, when it is saved, then the dialog says
  beforehand that the copy has 8.
- P11/AC-5 — Given a save in progress, when the window is closed, then Leview asks whether to wait or
  cancel.

## Verification

Type: ui

1. Work on copies of fixtures in a temporary folder and write down their SHA-256.
2. Convert a JPEG to each format, resize with and without the proportion, and open each result in
  another program.
3. Save a transparent PNG as JPEG; a HEIC, a RAW, an SVG and a TIFF with pages; a name with `?`; a
  name that exists.
4. Failures: a folder without write permission, a file locked by another process, and a full drive (a
  small virtual disk, if the user agrees to create one).
5. Read the metadata of the results with `ffprobe` or an EXIF reader.

## Risks and notes

- Pixels are converted to sRGB when the image is opened, so results are sRGB and carry that profile,
  not the original one.
- `ReplaceFileW` keeps the permissions and the creation date of the original. Use it for "Replace
  original" and for overwriting.
- Compare the estimate with the real size: it must come from encoding, not from a formula.
