# Phase 19 — Updates

Feature: 001-initial-build
Verification: ui
Complexity: high
Review focus: security
Depends on: phase 07, phase 18

## Goal

When a newer version exists, Leview says so discreetly and installs it with one click, after checking
that it is authentic. The windows the user had open come back.

## Requirements covered

FR-43, FR-44 (update check), NFR-08, BR-08; the user's request to distribute from GitHub

## Tasks

- [ ] Version comparison, once-a-day rule, dismissed version — `crates/leview-core/src/update.rs`
- [ ] Check and download (section 5.9): only HTTPS, redirects only to GitHub hosts, size limit,
  continues to work without connection — `crates/leview/src/update/`
- [ ] Verification with the embedded public key: signature, signed comment and higher version. The
  file stays open and locked between the check and the start — `crates/leview/src/update/verify.rs`
- [ ] Notice in the title bar and its states — per `design/html/message-update-*`
- [ ] "Updates" section in Settings — per
  `settings-{checking,update-available,check-failed,history-and-check-off}-*`
- [ ] Question for each window with unsaved edits or a save in progress — per
  `message-update-unsaved-*`
- [ ] `reopen.json`, silent installation and `--after-update` (sections 4 and 5.1), and the matching
  option of the installer — `crates/leview/src/app.rs`, `installer/leview.iss`
- [ ] Signing step in `cargo xtask release`, which calls `rsign` and lets it ask for the password; it
  refuses to publish while the public key is missing — `xtask/`
- [ ] Local server and test key for the tests, only in builds with the feature `e2e` —
  `crates/leview-e2e/`
- [ ] Instructions for the maintainer: creating the key, keeping a copy, releasing —
  `docs/releasing.md`

## Acceptance criteria

- FR-43/AC-1 — Given a newer version exists, when Leview is in use, then a discreet notice appears
  that does not cover content or interrupt playback.
- FR-43/AC-2 — Given the notice, when the user accepts, then the new version is downloaded and
  installed with no further steps besides those Windows requires, and unsaved edits are never lost.
- FR-43/AC-3 — Given the notice, when the user dismisses it, then it does not reappear for that
  version; settings still show it.
- FR-43/AC-4 — Given the check is turned off in settings, when Leview runs, then it makes no network
  connection by itself.
- FR-43/AC-5 — Given no connection, when the automatic check fails, then nothing is shown; when the
  user checks manually, then the failure is reported.
- FR-43/AC-6 — Given a downloaded update that is incomplete or not authentic, when it is verified,
  then it is discarded and the current version keeps working.
- FR-44/AC-1 — Given any window, when the user opens settings, then every option above is available
  and changes apply without a Save button. *(complete, with the update check)*
- P19/AC-1 — Given an image zoomed, a video at 4:00 and a queue at its third song, when an update is
  installed, then the three windows come back with their files, the players paused at their position.
- P19/AC-2 — Given an installer with one byte changed, a valid signature of another version, an older
  version or a signature with another key, when it is downloaded, then it is discarded and the notice
  of `message-update-discarded` appears.
- P19/AC-3 — Given the daily check, when its request is inspected, then it carries only the name and
  version of Leview.
- P19/AC-4 — Given a release build, when `LEVIEW_UPDATE_URL` or a test key is set, then they have no
  effect.
- P19/AC-5 — Given the installation is cancelled or fails, when Leview is started, then the previous
  version works.

## Verification

Type: ui

1. Build versions 0.1.0 and 0.1.1 with the feature `e2e` and the test key. Ask the user before
  installing on their account.
2. Serve 0.1.1 from the local server and accept the update with several windows open, one with unsaved
  edits.
3. Repeat with each false installer, without connection, and cutting the download half-way.
4. Turn off the check and start Leview with the local listener on: no request arrives.
5. Compare with `design/screenshots/message-update-*.png`.

## Risks and notes

- **The user creates the signing key** with `rsign generate`, keeps the private file and its password,
  and gives only the public key. No agent creates, opens or types them. If the public key is not
  ready, finish the phase with the test key and list this as pending.
- Nothing is published here. The first release is the user's decision, after phase 20.
- The GitHub API allows 60 requests per hour and address without an account. A refusal is treated as
  "no connection".
- An installer cannot replace files in use: every Leview process must have ended before it starts
  copying.
