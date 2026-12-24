# Phase 06 — Settings

Feature: 001-initial-build
Verification: ui
Complexity: medium
Review focus: none
Depends on: phase 02

## Goal

The user changes theme, accent colour and language in one place, and every open window follows at
once. The About section says what Leview is, who made it and which components it includes.

## Requirements covered

FR-39, FR-40, FR-42, FR-44 (theme, accent, language, About; AC-2), FR-04 (settings from the start
screen), NFR-10, NFR-11, NFR-12 (licence list); the user's request to state that it is made by
Servaltek

## Tasks

- [ ] Rest of the settings file (section 4): defaults for missing or invalid fields, damaged file
  replaced — `crates/leview-core/src/settings.rs`
- [ ] Settings window, only one at a time, with sections Theme, Accent colour, Language and About —
  `crates/leview/src/windows/settings.rs`, per `design/html/settings-*` (custom-colour,
  windows-accent, licences, narrow)
- [ ] Theme and accent applied live to every window; Windows theme and accent followed as they change
  — `crates/leview/src/ui/tokens.rs`, `crates/leview-win/src/appearance.rs`
- [ ] Language applied live to every window — `crates/leview/src/i18n.rs`
- [ ] Settings button on the start screen, and a More menu in every view with Open and Settings — per
  `design/html/{image-viewer,video-player,music-player}-more-*`
- [ ] Shared components: menu, segmented choice, switch, text field with the text-editing core, colour
  picker — `crates/leview/src/ui/`
- [ ] About: name, version, "Made by Servaltek" / "Hecho por Servaltek", link to the repository,
  "Third-party licences"
- [ ] `cargo xtask licences`: list of crates, vendored code and native components with their texts,
  built into the program; fails on a licence outside the allowed list — `xtask/`, `native/licences/`

## Acceptance criteria

- FR-39/AC-1 — Given the settings, when the user chooses Light, Dark or System, then every open window
  changes at once, and the choice is kept after restarting.
- FR-39/AC-2 — Given System is selected, when Windows changes between light and dark, then Leview
  follows without restarting.
- FR-39/AC-3 — Given a first run, when Leview starts, then System is selected.
- FR-40/AC-1 — Given the settings, when the user picks one of the preset colours, a custom colour or
  "Use Windows accent colour", then buttons, sliders and selections change at once in every window,
  and the choice is kept after restarting.
- FR-40/AC-2 — Given any accent colour, including very light or very dark ones, when it is applied in
  either theme, then text and icons over it remain legible (NFR-11).
- FR-42/AC-1 — Given a first run on Windows in Spanish, when Leview starts, then it is in Spanish; in
  any other language, it is in English.
- FR-42/AC-2 — Given the settings, when the user chooses Spanish, English or System, then the
  interface uses it, and the choice is kept after restarting.
- FR-44/AC-1 — Given any window, when the user opens settings, then every option above is available
  and changes apply without a Save button. *(theme, accent, language and About; default application,
  video history and update check arrive in phases 07, 16 and 19)*
- FR-44/AC-2 — Given stored settings that are damaged or unreadable, when Leview starts, then it uses
  the defaults and still opens.
- P06/AC-1 — Given the About section, when it is shown, then it reads "Leview <version>" and "Made by
  Servaltek", or "Hecho por Servaltek" in Spanish.
- P06/AC-2 — Given the licences view, when a component is chosen, then its licence is shown; GPUI,
  mpv, FFmpeg and every Rust crate in use are listed.
- P06/AC-3 — Given the accents white, black, pale yellow and the nine presets, when each is applied in
  both themes, then text over the accent reaches 4.5:1 and `accent-ui` 3:1.
- P06/AC-4 — Given a settings window is open, when Settings is chosen in any window, then that same
  window comes to the front.

## Verification

Type: ui

1. Open an image, a video and a song. Open Settings and change theme, accent and language while
  looking at all of them.
2. Change the theme and accent in Windows while Leview is set to follow it; put them back afterwards.
3. Close and open Leview: the choices are kept.
4. Write invalid text in `settings.json` of the test folder and start Leview.
5. Compare with `design/screenshots/settings-*.png`, also in Spanish.

## Risks and notes

- "Made by Servaltek" is not in the design: place it under the version, in the `caption` style.
- The design's Settings shows sections that do not work yet. Leave them out until their phase.
- Texts that depend on numbers (sizes, dates) must be formatted again when the language changes.
