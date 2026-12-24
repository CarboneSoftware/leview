# Phase 20 — Release 1.0 readiness

Feature: 001-initial-build
Verification: ui
Complexity: medium
Review focus: performance
Depends on: phase 19

## Goal

Leview 1.0.0 is ready to publish: it meets its limits of speed, memory and size, works on a clean
Windows, can be used with the keyboard and a screen reader, and carries every licence it must.

## Requirements covered

FR-45 (complete), NFR-03, NFR-04, NFR-05, NFR-06, NFR-11, NFR-12, NFR-13; final check of FR-05, FR-20
and FR-32 on a clean Windows

## Tasks

- [ ] `cargo xtask bench all`: every limit of NFR-03 to NFR-06 in one report, with the computer's data
  — `xtask/`
- [ ] Fix what does not meet a limit. If a limit cannot be met, report the number and the cause, do
  not change the limit
- [ ] Shortcut audit: every row of the table of FR-45, in each view, and its tooltip —
  `crates/leview-e2e/`
- [ ] Accessibility audit with Narrator and UI Automation: names, roles, states, focus order, dialogs,
  notices announced
- [ ] Display scale audit at 100, 125, 150, 200 and 300 %, and moving windows between screens with
  different scales
- [ ] Text audit in both languages: nothing cut at the smallest window or at 300 %
- [ ] Licence audit: list of components against the installed files, source addresses of
  `native/SOURCES.md` that respond, and libheif, mpv and FFmpeg at versions without known serious
  notices
- [ ] README with pictures, formats, installation and the Windows notice for unknown publishers;
  `CHANGELOG.md`
- [ ] Version 1.0.0 and `cargo xtask release 1.0.0 --dry-run`

## Acceptance criteria

- FR-45/AC-1 — Given the matching window is in front, when the user presses a shortcut of the table,
  then the action happens. *(every row of the table)*
- FR-45/AC-3 — Given a control with a shortcut, when the pointer rests on it, then its tooltip shows
  the shortcut.
- P20/AC-1 — Given `cargo xtask bench all`, when it ends, then every limit of NFR-03, NFR-04, NFR-05
  and NFR-06 is met on the computer used, which the report describes.
- P20/AC-2 — Given a clean Windows 11, when Leview is installed and one file of each required format
  of FR-05, FR-20 and FR-32 is opened, then all of them work.
- P20/AC-3 — Given only the keyboard, when each flow of section 8 of the analysis is followed, then it
  can be completed, with the focus always visible.
- P20/AC-4 — Given Narrator, when each screen is visited, then every control is announced with its
  name, role and state.
- P20/AC-5 — Given each display scale from 100 % to 300 %, when each screen is shown, then no text or
  control is cut and pictures stay sharp.
- P20/AC-6 — Given the installed program, when its files are listed, then each third-party component
  appears in the licences view with its text.
- P20/AC-7 — Given `cargo xtask release 1.0.0 --dry-run`, when it ends, then every check passes and
  nothing has left the computer.

## Verification

Type: ui

1. Close other programs and run `cargo xtask bench all` three times.
2. Ask the user for the clean Windows (virtual machine or second computer), a computer like the
  reference one, and a second screen. Report as not checked whatever is not available.
3. Follow the ten flows of the analysis with the keyboard and Narrator, in light and dark, in Spanish
  and English.
4. Change the display scale with the user's agreement and put it back.
5. `cargo xtask release 1.0.0 --dry-run`.

## Risks and notes

- The reference computer has 4 cores, 8 GB and integrated graphics, less than the development one (8
  cores, 15 GB). Numbers from the second do not prove the first.
- This phase finds and fixes; it adds no functions.
- Publishing 1.0.0 is the user's step: `cargo xtask release 1.0.0`, with the signing key.
