# Phase 07 — Installer and Windows integration

Feature: 001-initial-build
Verification: ui
Complexity: high
Review focus: security
Depends on: phase 05, phase 06

## Goal

The user downloads one installer, installs Leview without administrator rights, and opens files with a
double click or from "Open with". Leview helps them make it the default application. The maintainer
has the commands to build and publish a release.

## Requirements covered

FR-01 (AC-1), FR-02 (from File Explorer), FR-41, FR-44 (default application), NFR-03, NFR-05, NFR-07,
NFR-08 (removal), NFR-10 (installer), NFR-12; the user's requests about GitHub and Servaltek

## Tasks

- [ ] `--register` and `--unregister` from the format table (section 5.6) —
  `crates/leview-win/src/registration.rs`
- [ ] COM object: `IExecuteCommand`, `IObjectWithSelection` and `IInitializeCommand`; registered
  before GPUI; `-Embedding` start; correct end when the last window closes while a request arrives —
  `crates/leview-win/src/activation.rs`, `crates/leview/src/main.rs`
- [ ] State of each format, and opening the right page of Windows Settings —
  `crates/leview-win/src/default_app.rs`
- [ ] "Default application" section, refreshed when Leview is activated — per `design/html/settings-*`
  (light, windows-accent, default-everything)
- [ ] First-run offer on the first start screen, once — per
  `design/html/default-application-suggestion-*` (four states)
- [ ] Installer script, Spanish and English, publisher Servaltek, closing a running Leview only after
  asking, removing the program, its registration and `%LOCALAPPDATA%\Leview` — `installer/leview.iss`
- [ ] `cargo xtask dist`: release build, native files, licences, installer; fails above 150 MB —
  `xtask/`
- [ ] `cargo xtask release <version>` as in decision 0011, with `--dry-run` that does everything
  except signing and publishing — `xtask/`
- [ ] List of exact source addresses of mpv, FFmpeg and the libraries inside them, included in the
  installer and in the release text — `native/SOURCES.md`
- [ ] Check in Windows Settings, in Spanish and English, the wording of the button that sets the
  default application, and correct the texts of Leview — `crates/leview/assets/i18n/`

## Acceptance criteria

- FR-01/AC-1 — Given Leview is not running, when the user opens a supported file from File Explorer,
  then one window appears showing that file.
- FR-02/AC-1 — Given ten selected songs, when they are opened together, then one music window opens
  with a queue of exactly those ten songs and plays the first. *(selected in File Explorer, also with
  more than fifteen files)*
- FR-02/AC-2 — Given three selected images, when they are opened together, then three windows open.
  *(selected in File Explorer, also with more than fifteen files)*
- FR-02/AC-3 — Given a selection of two images and four songs, when it is opened, then two media
  windows and one music window open. *(selected in File Explorer, also with more than fifteen files)*
- FR-02/AC-4 — Given a selection with more than ten images and videos, when it is opened, then Leview
  asks for confirmation, stating how many windows will open, before opening them. *(selected in File
  Explorer, also with more than fifteen files)*
- FR-41/AC-1 — Given Leview is installed, when the user opens "Open with" for a supported file, then
  Leview is listed.
- FR-41/AC-2 — Given the settings, when the user views the default-application section, then it shows
  for images, video and audio which formats already open with Leview and which do not.
- FR-41/AC-3 — Given that section, when the user chooses to set Leview as default, then Windows
  Settings opens at Leview's own page when Windows allows it, or at the general default-applications
  page otherwise, with a short explanation of what to select.
- FR-41/AC-4 — Given the user returns from Windows Settings, when Leview is shown again, then the
  state of each format is up to date.
- FR-41/AC-5 — Given a first run, when the suggestion is dismissed, then it does not appear again.
- FR-41/AC-6 — Given Leview is uninstalled, when the user opens "Open with", then Leview is no longer
  listed.
- FR-44/AC-1 — Given any window, when the user opens settings, then every option above is available
  and changes apply without a Save button. *(default application)*
- P07/AC-1 — Given the installer, when a user without administrator rights runs it, then Leview is
  installed for that user with no elevation request, in Spanish or English.
- P07/AC-2 — Given the installer built by `cargo xtask dist`, when its size is read, then it is at
  most 150 MB and its publisher is Servaltek.
- P07/AC-3 — Given Leview is uninstalled, when the registry and the user's folders are inspected, then
  nothing written by Leview remains.
- P07/AC-4 — Given a Leview window is open behind others, when a file is opened from File Explorer,
  then the new window comes to the front.
- P07/AC-5 — Given Leview closed, when a 12-megapixel JPEG is opened from File Explorer, then it is
  visible in under 1 s.
- P07/AC-6 — Given `leview.exe -Embedding` started without a request, when 10 s pass, then the process
  ends.
- P07/AC-7 — Given `cargo xtask release 0.1.0 --dry-run`, when it ends, then it lists the files it
  would publish and nothing has left the computer.

## Verification

Type: ui

1. Ask the user before installing: these steps write to their own Windows account. Agree also on
  removing it at the end.
2. `cargo xtask dist`, then run the installer and choose Spanish; repeat in English.
3. In File Explorer: double click, "Open with", one selection of ten songs, one of twenty images, one
  of two images and four songs.
4. Choose Leview as default in Windows Settings only with the user's agreement, go back to Leview and
  read the states.
5. Uninstall and search `HKCU\Software\Classes` and `HKCU\Software\RegisteredApplications` for
  "Leview".
6. `cargo xtask release 0.1.0 --dry-run`.

## Risks and notes

- Inno Setup 6 must be installed by the user. `cargo xtask doctor` gives the command.
- The GUID of the COM object is created once here and never changes.
- Windows reserves the choice of default application to the user. Never write the `UserChoice` keys.
- COM starts the program with the window behind others unless the caller's permission is used at once:
  take the foreground when the request arrives, not when the picture is ready.
- Creating the GitHub repository and publishing the first release are the user's steps. The first
  public release must include the update key of phase 19.
- Expected size: about 63 MB of mpv and 35 MB of FFmpeg in their own archives, plus Leview.
