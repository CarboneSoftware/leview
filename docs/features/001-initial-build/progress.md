# Progress — Feature 001 Initial build

Status: in progress
Mode: Default · Checkpoints: Run to the end · Sessions: One session · Pull requests: None (new local repository)
Base: main · Branch: main

| Phase | Status | Review | Test | Notes |
| --- | --- | --- | --- | --- |
| 01 Walking skeleton | done | pass | pass | review: general only; 1 review round, 1 test fix round. Dark, English and a live theme change tested on a copy with faked Windows settings |
| 02 Open an image | pending | — | — | |
| 03 Play a video | pending | — | — | |
| 04 Zoom and folder browsing | pending | — | — | |
| 05 Music and queue | pending | — | — | |
| 06 Settings | pending | — | — | |
| 07 Installer and Windows integration | pending | — | — | |
| 08 Information panel | pending | — | — | |
| 09 Remaining formats and sandbox | pending | — | — | |
| 10 File actions | pending | — | — | |
| 11 Save, convert and resize | pending | — | — | |
| 12 Image editor | pending | — | — | |
| 13 Draw, text and shapes | pending | — | — | |
| 14 Pixelate and print | pending | — | — | |
| 15 Player extras | pending | — | — | |
| 16 Timeline preview, resume and frames | pending | — | — | |
| 17 Trim, rotate and mute a video | pending | — | — | |
| 18 Trim audio | pending | — | — | |
| 19 Updates | pending | — | — | |
| 20 Release 1.0 readiness | pending | — | — | |

## Deviations

- 01: `gpui_platform_windows` is used directly instead of `gpui_platform`, whose embedded manifest conflicts with Leview's.
- 01: extra small dependencies: `anyhow`, `serde_json`, `raw-window-handle`, and `image` (xtask only).
- 01: `cargo xtask` builds in `target/xtask`, because Windows cannot replace a running program during `check`.
- 01: trace lines also carry `pid` and an optional `detail`.
- 01: the file error screen leaves out the bottom bar and the Information, More, Previous and Next buttons until the phases that make them work.
- 01: Tab reaches the window buttons after the content; only the title part of the title bar moves the window.
- 01: part of BR-06 is already in `app::open`; the confirmation for many files arrives in phase 05.
- 01: tooltips appear with the pointer only, not with keyboard focus.
- 01: `AGENTS.md` has a row for `cargo xtask icon`; the end-to-end harness accepts `LEVIEW_E2E_EXE`.

## Non-blocking review notes

- 01: `crates/leview/src/ui/icon.rs:142` — the icon tests do not compare the drawing (`d`) with `icons.mjs`.
- 01 (test): the focus ring can be missing if Tab is pressed right after the window opens under the pointer, or while the pointer rests on a title bar button.
- 01 (test): the drop screen has no automation identifier (`drop` lacks `accessibility_id`).
