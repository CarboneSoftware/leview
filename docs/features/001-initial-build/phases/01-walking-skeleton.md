# Phase 01 — Walking skeleton

Feature: 001-initial-build
Verification: ui
Complexity: medium
Review focus: none
Depends on: —

## Goal

`leview.exe` opens its start screen with the look of the design, in light or dark and in Spanish or
English, following Windows. Choosing or dropping a file runs the real path from the request to a view;
as no format exists yet, that view is the file error screen. One command runs every check, including
an end-to-end test.

## Requirements covered

FR-04 (AC-1, except settings), NFR-01, NFR-02, NFR-07, NFR-10 and NFR-11 (base), NFR-13; the user's
requests to build it in Rust with GPUI and to state that it is made by Servaltek.

## Tasks

- [ ] Workspace with the crates of `architecture.md` section 2, pinned toolchain, static C runtime,
  `cargo xtask` alias, shared lints (`unwrap_used` and `expect_used` denied outside tests,
  `unsafe_code` denied except in `leview-win`, `leview-media` and the Direct2D part of `leview-image`)
  — `Cargo.toml`, `rust-toolchain.toml`, `.cargo/config.toml`, `crates/*`, `xtask/`
- [ ] Copy `gpui_renderer_d3d11` 0.3.0, change the line of decision 0003 and record it —
  `vendor/gpui_renderer_d3d11/`, `vendor/gpui_renderer_d3d11/LEVIEW.md`
- [ ] Design tokens, theme that follows Windows, and the accent rule ported from
  `design/source/src/tokens.mjs`, with a test that compares them with `design/tokens.json` —
  `crates/leview/src/ui/tokens.rs`
- [ ] Icons of `design/source/src/icons.mjs` exported to SVG files, 20 × 20, stroke 1.5 —
  `crates/leview/assets/icons/`
- [ ] Components needed here, with role, name, focus ring and states: window frame with title bar
  (`WindowControlArea`, so Windows snap layouts work), button, icon button, tooltip —
  `crates/leview/src/ui/`
- [ ] Texts in Fluent, language taken from Windows (Spanish, otherwise English), and the test that
  both languages have the same keys — `crates/leview/src/i18n.rs`, `crates/leview/assets/i18n/`
- [ ] Start screen per `design/html/start-screen-*.html` (normal, files held over, narrow), without
  the settings button, which arrives in phase 06 — `crates/leview/src/windows/`
- [ ] `app::open(paths, origin)` with the Open dialog (Ctrl+O) and dropped files, ending in the file
  error screen per `design/html/file-error-light.html` — `crates/leview/src/app.rs`,
  `crates/leview/src/viewer/file_error.rs`
- [ ] Provisional application icon: one SVG in the visual language of the design, and `cargo xtask
  icon`, which makes the `.ico` (16 to 256 px) from it — `crates/leview/assets/icon/leview.svg`
- [ ] File properties (`CompanyName` Servaltek, `ProductName` Leview, `LegalCopyright` "© 2026
  Servaltek. GPL-3.0-or-later", version 0.1.0) and manifest (`asInvoker`, per-monitor DPI v2, long
  paths) — `crates/leview/build.rs`
- [ ] Timing events of `architecture.md` section 6: `process_start`, `window_visible` —
  `crates/leview-core/src/trace.rs`
- [ ] `cargo xtask doctor` (tools, versions, and the command that installs each missing one; it
  installs nothing) and `cargo xtask check` (format, clippy, tests, end-to-end; `--no-e2e` skips the
  last) — `xtask/`
- [ ] End-to-end harness: starts Leview with its own `LEVIEW_DATA_DIR`, finds its window, takes
  screenshots, always ends its process; and a smoke test — `crates/leview-e2e/`
- [ ] `LICENSE` (GPL-3.0), `README.md` (what it is, state, how to build, licence, "Made by
  Servaltek"), `.gitignore`, `.gitattributes`
- [ ] Check that every command listed in `AGENTS.md` for this phase works as written, and correct the
  file if one changed

## Acceptance criteria

- FR-04/AC-1 — Given Leview is started from the Start menu, when the window appears, then it offers an
  Open command, accepts dropped files and gives access to settings. *(settings are added in phase 06)*
- P01/AC-1 — Given a computer where `cargo xtask doctor` reports nothing missing, when `cargo xtask
  check` runs, then format, clippy, tests and the end-to-end smoke test pass.
- P01/AC-2 — Given Windows in light or dark, when Leview starts, then the start screen matches
  `design/screenshots/start-screen-light.png` or `start-screen-dark.png`, except for the settings
  button.
- P01/AC-3 — Given Windows in Spanish, when Leview starts, then every text is in Spanish; in another
  language, in English.
- P01/AC-4 — Given the start screen, when a file is chosen or dropped, then the same window shows the
  file error screen with its name.
- P01/AC-5 — Given the start screen, when Tab is pressed, then each control gets the focus ring in
  turn and UI Automation reports its role and name.
- P01/AC-6 — Given Leview's window is closed, when the process list is read, then no `leview.exe`
  remains.
- P01/AC-7 — Given `leview.exe`, when its properties are read, then the company is Servaltek and the
  product is Leview; the README says "Made by Servaltek".

## Verification

Type: ui

1. `cargo xtask doctor`, then `cargo xtask check`.
2. `cargo run -p leview --release`. Compare with the design in light and in dark (Windows Settings →
  Personalisation → Colours).
3. Press Ctrl+O and choose any file; drop another one on a new start screen.
4. Read the tree with UI Automation and walk it with Tab.
5. Close the window and run `Get-Process leview`: no result. Read `(Get-Item
  target\release\leview.exe).VersionInfo`.
6. Change the Windows display language only if the user agrees; otherwise test the language choice
  with a unit test and say so.

## Risks and notes

- The first release build takes about four minutes on the development computer.
- GPUI 0.3.0 selects DirectWrite text and UI Automation by itself on Windows; no feature is needed.
- The vendored crate is only visible in phase 03. The patch goes in now so that every later build uses
  it.
- Nothing is published in this phase. Creating the repository `CarboneSoftware/leview` on GitHub is
  the user's step.
