# Leview

<!-- software-factory:begin -->
## Project essentials

Free Windows 11 application, made by Servaltek, that opens images, videos and music and does basic edits.

Stack: Rust 1.100.1, GPUI 0.3.0 (renderer vendored with one change), libmpv 0.42, FFmpeg 9.1, libheif.
Windows 11 x64 only.

### Commands

Run them from the repository root. Phase 01 creates them unless another phase is named.

| Purpose | Command |
| --- | --- |
| Check that the tools are installed | `cargo xtask doctor` |
| Download mpv and FFmpeg, build libheif | `cargo xtask fetch-native` (needed before building Leview) |
| Build libmpv without zvbi and LCEVCdec, in `target/libmpv` (decision 0017) | `powershell -ExecutionPolicy Bypass -File native/libmpv/build.ps1` (needs Docker Desktop; about ten minutes) |
| Create the sample files for tests | `cargo xtask fixtures` |
| Run | `cargo run -p leview --release -- <file>` |
| Format | `cargo fmt --all` |
| Lint | `cargo clippy --workspace --all-targets -- -D warnings` |
| Unit, interface and integration tests | `cargo test --workspace --exclude leview-e2e` (needs the sample files) |
| End-to-end tests | `cargo test -p leview-e2e -- --test-threads=1` |
| Sample files and all of the above checks | `cargo xtask check` (`--no-e2e` skips the end-to-end tests) |
| Measure speed and memory | `cargo xtask bench <scenario>`: `image`, `video`, `audio`, `browse`, `edit`, `preview`, `controls`, `background`. Opens windows |
| Compare everything with the limits of NFR-03 to NFR-06 | `cargo xtask bench all` (also builds the installer; about ten minutes) |
| Take the pictures of the README | `cargo test -p leview-e2e --test pictures -- --ignored` (opens windows) |
| Make the icon after changing `leview.svg` | `cargo xtask icon` |
| List the licences after changing a dependency | `cargo xtask licences` |
| Build the installer in `target/dist` | `cargo xtask dist` (needs Inno Setup 6; installs nothing) |
| Build two versions to test the updates, in `target/update-trial` | `cargo xtask update-trial` (needs Inno Setup 6; installs nothing) |
| Test the updates with them: installs, updates and uninstalls the trial | `cargo test -p leview-e2e --test updates -- --ignored --test-threads=1` |
| Offer the second one from this computer | `cargo run --release -p leview-e2e --bin update-server -- <case>` (see `docs/releasing.md`) |
| Rehearse a release | `cargo xtask release <version> --dry-run` (`--no-e2e` skips the end-to-end tests) |

### Conventions

- Do not add GitHub Actions workflows. Checks and releases run locally (decision 0011).
- The UI process never parses a user's file. Files are read only in workers or FFmpeg (decision 0002).
- No file, network, registry or process wait on the UI thread.
- GPUI is used only in `crates/leview`; Windows calls live in `crates/leview-win`; `crates/leview-core`
  has neither.
- Every visible text is a Fluent key in Spanish and English. Colours and sizes come from the design
  tokens.
- Every control has a role, a name, a visible focus and, if it has one, its shortcut in the tooltip. No
  phase ships a control that does nothing.
- Formats are declared once, in `crates/leview-core/src/formats.rs`.
- "Made by Servaltek" / "Hecho por Servaltek" stays in About, the README, the installer and the file
  properties.
- `vendor/gpui_renderer_d3d11` has one changed line. Read `LEVIEW.md` there before touching it or
  upgrading GPUI (decision 0003).
- Dependencies must be compatible with GPL-3.0.
- Never create, open or type the update signing key or its password, and never publish a release or
  create the GitHub repository unless the user asks for it.
- End-to-end tests open real windows and move the pointer: tell the user before running them. Use a
  separate `LEVIEW_DATA_DIR` and copies of files, never the user's own.

### Documents

- System summary: `docs/summary.md` — read it before any task.
- Features, plans and progress: `docs/features/`
- Decisions: `docs/decisions/`
- Documents language: English
<!-- software-factory:end -->
