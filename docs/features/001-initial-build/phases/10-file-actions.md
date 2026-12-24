# Phase 10 — File actions

Feature: 001-initial-build
Verification: ui
Complexity: low
Review focus: none
Depends on: phase 04, phase 05

## Goal

From any window the user copies the file or its picture, finds it in File Explorer, or deletes it and
goes on with the next one.

## Requirements covered

FR-07, FR-45 (Delete), and answers 4 and 11 of the design questions

## Tasks

- [ ] Copy: for images, the picture (PNG and DIB) and the file; for videos and songs, the file —
  `crates/leview-win/src/clipboard.rs`
- [ ] Show in folder with the file selected — `crates/leview-win/src/shell.rs`
- [ ] Delete to the Recycle Bin, and detection of places that have none before asking —
  `crates/leview-win/src/recycle.rs`
- [ ] Actions in the title bar and in More below 640 px — per
  `design/html/{image-viewer,video-player,music-player}-more-*`, `image-viewer-narrow-*`
- [ ] Dialogs and notices: `message-delete`, `message-delete-permanent`, `message-deleted`,
  `image-viewer-copied`, and failure notices with the reason
- [ ] After deleting: next file, previous if it was the last, start screen if none is left; in music,
  the next song of the queue — `crates/leview/src/windows/`
- [ ] Shortcuts Delete and Ctrl+C, with Ctrl+C left to selected text in the information panel

## Acceptance criteria

- FR-07/AC-1 — Given an open file, when the user chooses "Show in folder", then File Explorer opens
  with that file selected.
- FR-07/AC-2 — Given an open image, when the user chooses Copy, then the picture can be pasted both
  into an image editor and, as a file, into a folder.
- FR-07/AC-3 — Given an open file, when the user deletes it and confirms, then it goes to the Recycle
  Bin and the window moves to the next file, or the previous one if it was the last, or to the start
  screen if none are left.
- FR-07/AC-4 — Given a location without a Recycle Bin, such as some network drives, when the user
  deletes a file, then the confirmation says the deletion is permanent.
- P10/AC-1 — Given a video or song playing, when it is deleted, then the player releases it first and
  the deletion works.
- P10/AC-2 — Given a file that another program keeps locked, when it is deleted, then a notice gives
  the reason and the file stays open in Leview.
- P10/AC-3 — Given a value selected in the information panel, when Ctrl+C is pressed, then the value
  is copied and not the picture.

## Verification

Type: ui

1. Work on copies of fixtures in a new temporary folder, never on the user's files.
2. Copy an image and paste it into Paint and into a folder. Do the same with a transparent PNG.
3. Delete files until the folder is empty, and look at the window each time. Restore them from the
  Recycle Bin.
4. For a place without a Recycle Bin, use a network path such as `\\localhost\…` on a temporary
  folder; if the computer does not allow it, use the unit test and say so.
5. Lock a file with another process and try to delete it.

## Risks and notes

- Whether an item goes to the Recycle Bin depends on the drive, its size and the user's settings. Ask
  Windows (`IFileOperation` with a progress sink that reads the flags of `PreDeleteItem`), never guess
  from the drive letter.
- Never delete permanently after a confirmation that spoke of the Recycle Bin: stop and ask again.
