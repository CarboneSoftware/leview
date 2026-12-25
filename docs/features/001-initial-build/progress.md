# Progress — Feature 001 Initial build

Status: in progress
Mode: Default · Checkpoints: Run to the end · Sessions: One session · Pull requests: None (new local repository)
Base: main · Branch: main

| Phase | Status | Review | Test | Notes |
| --- | --- | --- | --- | --- |
| 01 Walking skeleton | done | pass | pass | review: general only; 1 review round, 1 test fix round. Dark, English and a live theme change tested on a copy with faked Windows settings |
| 02 Open an image | done | pass | pass | review: general, security, performance; 2 review rounds (1 fix), 1 test round. Bench medians: 718 ms closed (one run over 1 s), 117 ms with a window open, 86 MB |
| 03 Play a video | done | pass | pass | review: general, security, performance; 2 review rounds (1 fix) and 1 review of the test fix; 2 test rounds. Bench medians on mains: video 1065 ms, 0.27 % of frames dropped, 186 MB. |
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
- 02: `moxcms` is 0.8.2 instead of 0.9, to share the version `image` uses; added `fast_image_resize`, `futures-channel`, `serde`, `gif`, `tiff`, `zune-jpeg`, and in xtask `sha2`, `toml`, `ureq`.
- 02: unusual TIFF files are shown as unsupported: CCITT compression 2 and 3, old-style JPEG, ZSTD and WebP compression, Lab, subsampled YCbCr without JPEG, 16-bit floating point, 12-bit, colour with fewer than 8 bits per channel, and extra channels that are not shown combined with a predictor. Decision pending: whether phase 09 covers them.
- 02: a worker that uses 60 s of processor time on one request, or sends a reply that makes no sense, is ended and its file reported as damaged (architecture 5.3 names only a closed pipe).
- 02: the error screen has a generic text for other failures (`error-failed-*`).
- 02: windows are brought forward with an own function, because GPUI's `activate_window` injects an Alt key press.
- 02: `cargo xtask check` makes the sample files first, and `cargo xtask bench image` fails when a target is missed. The bench measures with the files already in the disk cache.
- 02: the single instance refuses a request 1.5 s after the connection, so that a file is not opened twice when the later process gives up at 2 s.
- 02: `leview-win` is a normal dependency of `leview-e2e`, whose failed waits report the pointer, the program in front and the trace.
- 03: worker protocol: `load` has one more field, `window`; `load` is answered when the file is open and `seek` when the point is on screen.
- 03: in MPEG transport and program streams every jump is exact and reads from 3 s earlier, also while dragging, because mpv otherwise lands late or without a picture. A stream whose key frames are further apart could still land late.
- 03: libmpv is loaded through own run-time bindings, with its full path and only in the media worker, instead of the `libmpv2` crate.
- 03: extra mpv options close off web addresses, playlists, scripts and referenced files; the worker refuses paths that are not absolute.
- 03: the limit of 60 s of processor time applies in the media worker only to a command without an answer, not to playback.
- 03: the kind of file is recognised by its first bytes on a background thread, before choosing the worker.
- 03: the media worker loads the graphics driver at start, and mpv keeps its compiled shaders in `<data folder>\shaders`, which the architecture's list of files does not have. The first video ever opened takes 1779 ms, because the shaders are compiled that one time.
- 03: a playback failure that closes the file shows the file error screen; a video cut short stops where it is, with a notice.
- 03: `native/cache` files go beside the program as hard links, or copies if that fails.
- 03: xtask uses the `windows` crate, because the VC-1 sample is made with Windows' own transcoder. The WMV3 sample is a NASA video pinned by SHA-256 whose address has no fixed version. Downloads check certificates against the Windows store.
- 03: texts that the design lacks were written in both languages: play again, unmute, exit full screen, total time, dismiss and the two notices.
- 03: the end-to-end harness always starts Leview with volume 0; trace events such as `first_frame` and `frames_dropped` were added for the bench.
- 03: the media worker has a memory limit of 4 GB; architecture section 4 has one only for the image worker.
- 03: `FormatInfo` has a new field, `demuxers`: mpv may open only those demuxers and `srt`, `ass` and `webvtt`, because an ffconcat text could otherwise lead it to other files or to a remote server. A disguised file shows the "damaged" error, not "unsupported". `formats::demuxers()` gives the list for the `-format_whitelist` of ffmpeg.
- 03: mpv reads at most 80 MiB ahead and keeps 16 MiB behind. Not measured with a file on a network drive.
- 03: a file that ends more than 2 s early is reported as damaged only if the demuxer reported a fault or no unplayed track explains the length. The faults are recognised by mpv's text: check them when libmpv is upgraded.
- 03: the settings file is applied when it arrives; until then the default values are used, and the user's changes are merged with it.
- 03: when playback ends, the media worker reads the header of an AVI or WMV file itself (`crates/leview-media/src/length.rs`), because neither FFmpeg nor mpv says that these files are cut. A cut file is one smaller than its header says that ended more than 2 s before its declared length.
- 03: while an accessibility tool is connected, the hidden controls are redrawn at most once per second, so that the timeline value stays current.

## Non-blocking review notes

- 01: `crates/leview/src/ui/icon.rs:142` — the icon tests do not compare the drawing (`d`) with `icons.mjs`.
- 01 (test): the focus ring can be missing if Tab is pressed right after the window opens under the pointer, or while the pointer rests on a title bar button.
- 01 (test): the drop screen has no automation identifier (`drop` lacks `accessibility_id`).
- 02: `crates/leview-image/src/decode/tests.rs:147` — several samples (`planes.tif`, `jpeg-tiles.tif`, the icons, `run-length.bmp`) are decoded without comparing their pixels, and no sample is a YCCK JPEG.
- 02 (performance): for phase 04, `fast_image_resize` premultiplies the whole source on every render of a transparent picture, even for a small region (`crates/leview-image/src/render.rs:90`).
- 02 (test): the cold start went from 373 ms in the first measure to about 700 ms, near the 730 ms budget; the time goes to the first GPUI window, and the cause of the difference is unknown. A start after a reboot was not measured.
- 02 (test): `the_window_buttons_answer_to_the_pointer_and_without_it` timed out once, and the drop onto a window with an image failed twice while the end-to-end tests of another project were starting on the same desktop. Neither came back in later runs; the cause is not confirmed.
- 03 (security): for phase 05, each audio demuxer added to the list needs the question "does it open files that its content names?".
- 03 (test): the image cold start depends on the computer, not on Leview's code: phase 02 and phase 03 builds take the same time in turns. About 680 of 800 ms are one call, `D3D11CreateDevice` on the AMD adapter, which takes as long in a program that does nothing else. Bench median 671 ms on mains; 1555 to 1726 ms in 6 starts on battery, over the 1 s target.
- 03 (test): cut `.ts`, `.mpg` and `.ogv` files still end as if they were complete; their length is worked out from what is left and no fault is logged.
- 03: `crates/leview-media/src/worker.rs:498` — a whole file with one picture and one sound track whose header declares a length more than 2 s too long is still called damaged. For AVI and WMV, `length.rs` could decide when the demuxer reported no fault.
