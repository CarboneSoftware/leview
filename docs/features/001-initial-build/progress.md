# Progress — Feature 001 Initial build

Status: in progress
Mode: Default · Execution: sequential · Checkpoints: Run to the end · Sessions: One session · Pull requests: None (new local repository)
Base: main · Branch: feature/001-initial-build (phases 01 to 05 are on main)

| Phase | Status | Review | Test | Notes |
| --- | --- | --- | --- | --- |
| 01 Walking skeleton | done | pass | pass | review: general only; 1 review round, 1 test fix round. Dark, English and a live theme change tested on a copy with faked Windows settings |
| 02 Open an image | done | pass | pass | review: general, security, performance; 2 review rounds (1 fix), 1 test round. Bench medians: 718 ms closed (one run over 1 s), 117 ms with a window open, 86 MB |
| 03 Play a video | done | pass | pass | review: general, security, performance; 2 review rounds (1 fix) and 1 review of the test fix; 2 test rounds. Bench medians on mains: video 1065 ms, 0.27 % of frames dropped, 186 MB. |
| 04 Zoom and folder browsing | done | pass | pass | review: general, performance; 2 review rounds (1 fix), 1 test round. Bench medians on mains: next 12-megapixel image 17 ms, image 338 ms closed and 114 ms with a window open, video 789 ms with no frames dropped |
| 05 Music and queue | done | pass | pass | review: general, performance, and security, which the plan did not ask for (tags, covers and a new dependency); 2 review rounds (1 fix), 2 test rounds (1 fix). Bench medians on mains: first sound 571 ms, 59 MB; image 538 ms closed and 117 ms with a window open; video 959 ms |
| 06 Settings | done | self | pass | review: only by its author, no separate reviewer. Whole end-to-end suite once: 69 of 69 in 1166 s. Not checked: FR-39/AC-2 and the accent of Windows changing while Leview is open |
| 07 Installer and Windows integration | done | pass | pass | review: general, security; 1 review round, 2 test rounds (1 fix). Really installed and uninstalled, in Spanish and English, from File Explorer. Installer 112.5 MB; a 12-megapixel JPEG from File Explorer with Leview closed in about 0.5 s. Whole end-to-end suite 69 of 69 in 1162 s, before the fix of the installer |
| 08 Information panel | done | pass | pass | review: general, security; 1 review round, 2 test rounds (no criterion failed; 3 review findings fixed in between, without a new review). Panel visible in 19 to 33 ms. Whole end-to-end suite 75 of 75 in 1142 s; after the fixes only information, play_video and browse, 31 of 31 |
| 09 Remaining formats and sandbox | done | pass | pass | review: general, security; 2 review rounds (1 fix), 1 test round. FR-05/AC-1 not checked on a clean Windows: the user has none. Bench medians: image 377 ms closed, 343 ms with a window open, 159 MB. Installer 115.6 MB. Whole end-to-end suite 78 of 78; two tests added later passed apart |
| 10 File actions | done | pass | pass | review: general only; 2 review rounds (1 fix), and two small fixes after the second without a new review; 1 test round. Whole end-to-end suite 83 of 85: the 2 failures are of other phases, had the window of the Claude app in the way, and passed when run alone |
| 11 Save, convert and resize | done | pass | pass | review: general only; 3 review rounds (2 fixes), then a review of the fix of the dialogs, whose blocking finding was fixed without another review; 2 test rounds (1 fix). A 12-megapixel photo is saved in 0.35 s (JPEG), 1.3 s (WebP) and about 2 s (PNG, TIFF). Bench: image 389 ms closed, 354 ms with a window open, 160 MB. Whole end-to-end suite 95 of 96 in 22 min 45 s; the failure was fixed, and afterwards only the tests that open dialogs ran, 39 of 39 |
| 12 Image editor | done | pass | pass | review: general, performance; 2 review rounds (1 fix), then three small display fixes without a new review; 1 test round, no criterion failed. `bench edit`: slowest of 1,040 slider changes 70 ms, and 75 ms when the tester repeated it; limited to 4 cores, 81 ms, before the last three fixes. Bench: image 385 ms closed, 360 ms with a window open, 160 MB, also before them. Whole end-to-end suite 115 of 115 in about 25 min |
| 13 Draw, text and shapes | done | pass | pass | review: general only; 4 review rounds (3 fixes; the user authorised the third); 1 test round, no criterion failed. `bench edit`: slowest stroke 70 ms, slowest slider change 94 ms, not repeated after the last fixes. From here on the user wants only the tests relevant to each phase: draw_image 10 of 10, edit_image 19 of 19, 2 of settings and 3 of save_image. The whole end-to-end suite did not run |
| 14 Pixelate and print | done | pass | pass | review: general only; 4 reviews, none with blocking findings, and the last small fixes (end of a drag, coarse tone, texts of the waiting printer) without a new review; 2 test rounds (1 fix). Only the relevant end-to-end tests ran; on the final code pixelate_print 7 of 7, draw_image 10 of 10 and 4 of edit_image. A real printer was never used: this computer only has Microsoft Print to PDF |
| 15 Player extras | done | pass | pass | review: general only; 2 reviews, none with blocking findings (the second one of the application identity); 2 test rounds: the first stopped because a panel of Windows stayed open, no criterion failed. Only the relevant end-to-end tests ran: player_extras 5 of 5, 6 of play_video and 3 of play_song. `bench audio`: 103 MB, over the target of 100 |
| 16 Timeline preview, resume and frames | done | pass | pass | review: general, performance; 2 general reviews and 1 of performance, none with blocking findings; 2 test rounds (1 fix: menus and the offer went out of a narrow window in Spanish). In the second round only the known intermittent pointer test of phase 04 failed, 1 of 5; see the notes. `bench preview` on the final code: 39 ms, no frames dropped. Only the relevant end-to-end tests ran: video_moments 12 of 12 and 9 chosen ones of other files |
| 17 Trim, rotate and mute a video | done | pass | pass | review: general, security; 2 review rounds (1 fix: the original could be replaced after a late cancel or by a shortened result, and a false closing question), then small fixes without a new review; 2 test rounds (1 fix: the close button was cut off in the narrowest window). Quick cut of 2.6 GB in 15.4 s; slowest answer of the window during an exact cut 1.2 ms. Only the relevant end-to-end tests ran: edit_video 15 of 15, and 20 and 11 chosen ones of other files |
| 18 Trim audio | done | pass | pass | review: general only; 1 review round without blocking findings, then three small fixes of notices without a new review; 1 test round, no criterion failed. Only the relevant end-to-end tests ran: edit_song 16 of 16, edit_video 15 of 15 and 12 chosen ones of other files |
| 19 Updates | done | pass | pass | review: general, security; 2 review rounds (1 fix: isolation of the trial edition, windows opened while installing, failures hidden by the restart); 1 test round, no criterion failed. Really installed, updated, made to fail and uninstalled, always the separate edition "Leview update trial", because the user has a Leview of their own installed. updates 10 of 10; only the relevant tests of other files. Pending: the real public key, which only the user creates |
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
- 02: unusual TIFF files are shown as unsupported: CCITT compression 2 and 3, old-style JPEG, ZSTD and WebP compression, Lab, subsampled YCbCr without JPEG, 16-bit floating point, 12-bit, colour with fewer than 8 bits per channel, and extra channels that are not shown combined with a predictor. The user decided in phase 09 to leave them out.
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
- 04: xtask uses `uiautomation`, already in the workspace, because `bench browse` presses Next as a screen reader does; leview-image uses `serde`, and leview-win the Windows feature `Win32_UI_Shell` for `StrCmpLogicalW`.
- 04: the protocol of the image worker has one more event, `animation_end`, and the `release` command has no reply.
- 04: animations play as many times as their file says, and then Play starts them again; delays of 10 ms or less become 100 ms, as in browsers.
- 04: a prepared image is used even if the window changed size since then; the exact drawing replaces it.
- 04: the error of a video is shown by the window, with the same bar as the error of an image, and it leaves full screen.
- 04: the volume and mute of a video go on to the next video of the same window.
- 04: a small wrapper announces disabled buttons to screen readers, because GPUI has no way to do it (`crates/leview/src/ui/disabled.rs`).
- 04: one comment of an end-to-end test of phase 02 was corrected, because GIF files now animate.
- 04: an animation is drawn once, to fit at most 2560 x 1440, and zooming does not replace its frames with an exact drawing, also when paused; a larger one looks soft at 100 % and above.
- 04: the image worker has one more command, `close`, which frees the open picture when a video takes its place.
- 04: the worker keeps no file open, so an image prepared in advance is read again from its path at the first zoom; if another program changed the file (length or modification time), the picture on screen stays, stretched, until the file is opened again.
- 04: neighbours are not prepared while an animation plays or is paused, so the image after an animation opens without that advantage.
- 05: `lofty` 0.26.0 (with `lofty_attr`, `ogg_pager` and `data-encoding`; MIT or Apache-2.0) reads the tags in the image worker. WMA tags are read by a small parser of our own; tags of MKA, AC-3, DTS and AMR are not read, and the file name is shown.
- 05: the image worker has a new command, `song`; the media worker has a new kind, `music`, without video, and a file that fails to load no longer ends its process.
- 05: an image worker that nobody needs ends after 30 s and starts again when needed.
- 05: a WAV or MP3 that was cut short ends as if it were complete; cut FLAC and AIFF files are told as damaged.
- 05: compressed ID3 frames are refused, because `lofty` would expand them without a limit; such a song shows without the texts or cover of those frames.
- 05: `flate2` (MIT or Apache-2.0) is a development-only dependency of leview-image, for the tests.
- 05: shuffle and repeat stay in the bar of a narrow window, because the More menu is of phase 06; the Speed button of the design waits for its phase. In a narrow window the queue panel covers most of the cover and titles.
- 05: the dialog about many windows adds a sentence about the songs when there are any, and its count includes their window.
- 05: when several files are opened, those whose names say nothing are looked at for up to 1 s before their windows are chosen.
- 05: `ui/announced.rs` replaces `ui/disabled.rs`. New trace events: `audio_started`, `worker_idle`, `tags_shown`, `queue_stopped`. The benches add the memory of the live processes that Windows reports.
- 05: the APE sample is hand-made silence, because FFmpeg has no APE encoder.
- 05: the pointer that sometimes stayed over a playing video (test note of phase 04) is hidden again while the controls are hidden, because GPUI shows it on every repeated WM_MOUSEMOVE. No unit test covers it.
- 05: files dropped while the question about many windows is open are ignored; the design does not say what should happen.
- 05: the window takes dropped files itself when the button is released, because `on_drop` of GPUI ignores them after a key. Files can also be dropped on the player controls.
- 06: `cargo xtask licences` takes from `cargo tree` what goes into the program and writes `crates/leview/assets/licences.json`, which is in the repository; `cargo xtask check` fails if it is not up to date. The Rust standard library is in the list too. Texts that a crate does not bring are in `native/licences/`: those of `taffy` and `seahash` come from their repositories.
- 06: the More menu has only Open and Settings; it is not there in full screen. Shuffle and repeat stay in the bar of a narrow music window.
- 06: the design has no names for screen readers in the picker, nor a text for the maker: "Saturation and brightness", its value and "Back to settings" were written in both languages. The link to the repository goes under "Made by Servaltek".
- 06: the handle of the hue has the pure hue and not the chosen colour, and the square goes to that hue, so that the rail and the square agree. The design draws both with the chosen colour.
- 06: `unicode-segmentation` 1.14.0 (MIT or Apache-2.0) moves the text cursor by whole characters; it was already used by GPUI.
- 06: a damaged settings file is written again with the default values as soon as it is read.
- 07: `windows-core` 0.62.2 and `windows-registry` 0.6.1 (MIT or Apache-2.0) are direct dependencies; both were already in `Cargo.lock`.
- 07: Settings and the first-run offer explain how to choose one file type at a time ("Establecer predeterminado" / "Set default"), because Windows shows the single button of the design only for browsers. The English wording was read in the resource files of Windows, not on screen.
- 07: the offer has one more result than the design, "Leview opens some of your files", and appears only if Leview is registered. It hides its drawing in windows lower than 600 px, and dialogs scroll when they do not fit.
- 07: the program ends through its own check (`QuitMode::Explicit`) and not `LastWindowClosed` as in architecture section 6, so that files on their way are not lost.
- 07: with `-Embedding`, Leview waits up to 5 s for the first files before GPUI starts. An instance with `LEVIEW_DATA_DIR` does not serve File Explorer unless COM started it.
- 07: a hidden window takes the foreground when File Explorer opens files, so that the real window can come to the front.
- 07: file types are registered as `Leview.<extension>`, with a classic command beside the COM one.
- 07: `cargo xtask release` has `--no-e2e`, only with `--dry-run`; a rehearsal does not ask GitHub whether the tag exists. It already calls `rsign` (decision 0011), and without the public update key it only warns until phase 19.
- 07: `native/SOURCES.md` is not fully exact: the revisions of the mpv build image are inferred from its date, a few libraries have no fixed revision, and eight inside FFmpeg have no published version. To settle before the first public release.
- 07: the installer closes Leview with a normal close message to each window of the copy it installs, and `--unregister` runs from the script of the uninstaller, which can report its exit code.
- 08: `kamadak-exif` 0.6.2 (BSD-2-Clause, with `mutate_once`) instead of `nom-exif`, only for the names and texts of EXIF values; the structure of the files is read by an own reader with limits. `roxmltree` and `flate2` are now direct dependencies of leview-image, and `serde_json` of leview-media.
- 08: the `metadata` command of the image worker carries the handle of the file, and the panel has an image worker of its own, started with the first photo.
- 08: `ImageInfo` has a new field, `pixel_bits`; "Colour depth" is the total of bits of each pixel, as in the design.
- 08: the details and tags of a song in the panel come from ffprobe, not from `lofty`.
- 08: in full screen the panel is hidden and I does nothing (FR-08, FR-21). A music window shows the panel or the queue, not both.
- 08: the Information button is disabled only when the file is not there; with other errors the panel shows name, folder, size and dates.
- 08: the names and values of "All metadata" are in English in both languages. Videos do not have it, as in the design.
- 08: XMP split over several JPEG segments is not read.
- 08: when the file changes, the old details stay up to 200 ms so that nothing blinks.
- 08: no worker has a console window any more (`DETACHED_PROCESS`).
- 09: PSD is not included, and an own reader takes the preview of RAW files instead of `rawler`; both accepted by the user (decisions 0015 and 0005).
- 09: vcpkg stays at tag 2026.10.16, with overlay ports from its commit cc45850c for libheif 1.23.7 with libde265 1.1.3 and dav1d 1.5.5. `vcpkg.exe` is downloaded by SHA-256. `cargo xtask fetch-native` is needed before the first build and needs Git.
- 09: the AppContainer gets read and execute permission only on `leview.exe`, when the first image is opened, not on the installation folder. If the sandbox cannot be prepared, the image worker does not start.
- 09: the sandboxed worker also has process mitigations, user-interface limits and no access to what all packaged applications may read.
- 09: the image worker gets its trace file as an open handle, because it cannot open it from the sandbox.
- 09: new crates `dds`, `jpeg2k`, `jxl-oxide` (with `moxcms`), `jxl-grid`, `libheif-rs`, `memchr` and `resvg`, and in xtask `zune-core` and `zune-jpegxl`. `alloc-stdlib` and `openjp2-ctypes` publish no licence text, so that of a sibling crate is used.
- 09: tests, benches and end-to-end tests run a copy of Leview in `target/<profile>/trial` with a test profile, unless `LEVIEW_E2E_EXE` is set.
- 09: a JPEG XL animation shows only its first picture; an SVG cannot use fonts installed only for the current user; the information panel does not read extra metadata of the new formats.
- 10: the worker in the sandbox returns the pixels of the whole picture, and the UI process encodes the PNG for the clipboard, so that a worker cannot put a crafted file there.
- 10: the bitmap (DIB) on the clipboard has no transparency and is drawn over white; the PNG keeps it.
- 10: Leview compares the size of the file with the limit of the Recycle Bin, because Windows says "Recycle Bin" also for files that do not fit and could then destroy them. The limit is in registry values that Microsoft does not document; if they or the volume are unknown, the deletion is announced as permanent, and is so if the user accepts.
- 10: Leview asks again if the file was replaced or changed since the question.
- 10: the text of the permanent deletion differs from the design ("This drive has no Recycle Bin..."), because it is also shown for a file that is too large or a bin that is turned off.
- 10: texts that the design does not have were written in both languages: "File copied", "... was deleted permanently", and the failures with their reasons.
- 10: a file that cannot be opened has only Show in folder. A video that could not be deleted after it was let go of is opened again at the same point.
- 10: `recycle::TrialFolder` of leview-win is public only for the tests, which remove from the Recycle Bin the items of their own folders and no others.
- 11: `jpeg-encoder` 0.7.1 (MIT or Apache-2.0, and IJG, which the FSF lists as compatible with the GPL) instead of `turbojpeg`, which needs CMake and NASM; `libwebp-sys` 0.14.5 (libwebp 1.6.0), only its encoder; `png` directly. The metadata is written by own code with limits instead of `little_exif` and `img-parts`.
- 11: the user decided that a photo with an attached video or HDR data warns and can be replaced (exception to BR-02). The same was applied to depth maps, and the user was told. Detection was tested with generated samples only, not with real photos of phones.
- 11: replacing is also unavailable for a TIFF with layers, hidden channels or hidden pictures, and when a format other than the original's is chosen (the design leaves it enabled).
- 11: limits of the metadata: EXIF and IPTC up to 65,000 bytes, XMP up to 256 KB, or about 64 KB in a JPEG. The dialog says when some metadata will not be saved. Not said: IPTC lost in PNG and WebP, and the Photoshop resources block of a TIFF (clipping paths and guides).
- 11: small previews are removed from the metadata, and focus-area points are not carried over.
- 11: the image worker has the command `frame`, `export_metadata` also returns the texts of PNG, GIF and JPEG comments, and `ImageInfo` has `unseen` and `attached`. The export worker runs in the same sandbox and gets no EditDoc until phase 12.
- 11: a copy can never be written over its own original, also by another path. If the original changed since it was opened, the question says so.
- 11: if Windows fails halfway while replacing, both files are kept and the dialog names them.
- 11: the close button of every window sends the normal close message, so that it can ask first.
- 11: every dialog scrolls to the control that has the keyboard and shows a slim bar while there is more; a text that does not fit is a Tab stop. Enter does not accept from it if the main button deletes or overwrites. The design has no scroll bar for dialogs.
- 11: WebP is limited to 16,383 px per side, and its progress barely moves while encoding.
- 11: texts that the design does not have were written in both languages.
- 12: Direct2D draws in the unchanged sandbox of the export worker, with the processor (WARP), never the graphics card: the sandbox has no access to it, and two cards do not draw exactly the same.
- 12: straightening is slow when saving, because dynamic code is forbidden in the sandbox: about 0.33 s per megapixel, 4 to 5 s for a 12-megapixel photo (about 9.5 s on 4 cores), against 0.12 to 0.22 s outside. The size estimate repeats it at each change of option. Drawing it once in the UI process would avoid it, but it changes decision 0006 or the export interface; the user has been asked and has not answered.
- 12: without an angle, `compose` copies whole pixels instead of using Direct2D. The adjustments are own integer arithmetic.
- 12: `Geometry` keeps one mirror plus turns instead of two flips, and the crop as a centre in the original and a size in the result, which may not fit after an angle; `kept()` gives the one that fits. It differs from section 4 of the architecture; phases 13 and 14 build on it.
- 12: `History` keeps the pending crop frame and the proportion besides the `EditDoc`. A drag, or a held key, is one step; each separate key press is its own.
- 12: a crop frame that was not applied is applied when another tool is chosen or when saving.
- 12: while editing, Copy is not available, because it would take the unedited file; the More menu has only Open, Show in folder and Settings. Arrows, Delete, I, F11 and E do nothing to the file. Page Up and Page Down change file and ask first. The information panel is hidden.
- 12: after answering Save to the question, the window goes on with what the user wanted: it closes, or goes to the next file. Save is disabled there until the pixels have arrived.
- 12: while something changes, at most 1.5 megapixels are drawn, so in a large window the picture is a little softer until 150 ms after the last change.
- 12: only Crop, Rotate and Adjust are in the bar; the other tools wait for their phases. Keyboard for the frame, which the design lacks: arrows move it, Shift with arrows changes its size, Enter applies it.
- 12: in a narrow window the six proportions are in one row and the captions of Turn and Flip are left out. At 420 px the file name has almost no room in the title bar.
- 12: with an angle, the crop tool also darkens the empty corners around the turned picture. Texts that the design does not have were written in both languages.
- 12: `windows-numerics` 0.3.1 (MIT or Apache-2.0) is a direct dependency; it was already in `Cargo.lock`.
- 12: `export` has the field `edit`; new trace events `edit_ready`, `edit_draw_failed`, `edit_input` and `edit_response`. `chart.png` is a new sample. Tab in the image viewer starts at Edit.
- 13: the user asked to run only the tests relevant to each phase, not the whole suite. The whole suite is left for phase 20, whose rehearsal of the release needs it.
- 13: text is laid out only in the UI process, on background threads, and each letter leaves with its font and place. The export worker chooses no font: it draws those letters with the same function as the preview, from read-only shared memory with a copy of the font files. The sandbox has the same permissions.
- 13: decision 0002 and fonts: installed fonts, also those installed only for the user, are treated as part of Windows. In the UI process only DirectWrite and GPUI look into them. A font inside an image is never used. The user was told.
- 13: the export message differs from section 5.3 of the architecture: `edit` is a block of shared memory, or null, and `fonts` is new. `compose` receives the objects ready to draw as one more argument, one by one, which phase 14 can use. A text keeps its measured size and an optional line width in `EditDoc`.
- 13: everything done in the editor goes through one ordered queue (`editor/turns.rs`). When a key needs the places of letters that are not known yet, it waits, and so does all that follows, Save and Leave included.
- 13: colour adjustments do not affect objects, as section 4 says.
- 13: undo while writing goes by words; each run of deletions, paste and line break is a step, and so is each size, each picked colour and each drag.
- 13: a click selects with any of the three tools; dragging the selected object moves it and dragging elsewhere draws. A new stroke is not left selected. A text changes its letters from a corner, the top or the bottom, and its line width from the sides. While writing, Page Up and Page Down go to its beginning and end.
- 13: additions to the design: a handle to turn, Bring to front, Send to back, keyboard use of objects, and a frame 5 px away from them. Styles are not remembered after leaving the editor. Bold and italic are N and K in Spanish.
- 13: thickness goes from 1 to 50 px, opacity from 10 to 100 %, and letters from 4 to 2000 px. Fonts with a face made of several files are not offered; this computer has none.
- 13: after a cancelled save the text is selected, not in writing mode. Pressing the square of the colour picker with the pointer no longer leaves the focus on it, also in Settings.
- 13: `serde_json` has the feature `float_roundtrip`. The comparison of every font in the sandbox takes 4 minutes, so it is an ignored test (`every_font_is_drawn_in_the_sandbox_as_outside`); it passed with 137 fonts.
- 14: the user decided on 2026-12-28 that the blocks of a hidden area are invented, because a mosaic of averages could be read, first with 8 blocks along the shorter side and then with 4. Section 4 of the architecture says so; the risk notes of the phase document are out of date.
- 14: what comes from the content is one coarse colour (median of the light in 9 steps, and the tint in steps of 32) and one of 3 kinds of variation. The rest comes from a 32-bit seed stored in the object. Strength goes from 1 to 20 and gives 16 to 2 blocks along the shorter side, never under 8 px. Blocks are always opaque; with fewer than 64 visible pixels they are grey. A hidden area has no handle to turn it.
- 14: until a new drawing arrives, what an old one still shows of a hidden area is covered with grey.
- 14: with a hidden area, saving also drops MakerNote, long values of EXIF, XMP, PNG texts and IPTC that are not plain text, and the named streams of a replaced file, except the Internet mark. If a stream stays, the notice says so.
- 14: the user decided on 2026-12-27 that printing runs in a process of its own, outside the sandbox. Decision 0002 and sections 1, 5 and 5.3 of the architecture say so. As every worker, it cannot start other programs, so a driver that opens one of its maker will fail to.
- 14: the window of a driver belongs to an invisible window of the worker, so that Windows never disables one of Leview or of another program. If the user is in another program, the printer waits until they come back. New button "Show" ("Mostrar").
- 14: one job at a time for each printer. A job whose worker crashed or was ended is taken out of the queue of Windows, only if its number, printer and title are the same.
- 14: `ImageInfo` has `density`; what JPEG, PNG or BMP say goes before EXIF. Fit to page leaves 8 mm of white; actual size uses all that the printer reaches. The first orientation follows the picture. Copies go from 1 to 99.
- 14: the doubles for printers are in `leview`, not in `leview-win`. Variables LEVIEW_TRIAL_PRINTER and LEVIEW_TRIAL_NOISE exist only in debug builds. New sample `plate.jpg` (samples version 17).
- 14: every drag of the editor and of the colour picker ends where the button goes up, also if the last movement does not arrive.
- 15: Leview has one identity in Windows, `Servaltek.Leview` (`leview_win::identity::ID`), in the interface process, its file types and the Start menu shortcut. Without it the media controls said "Unknown application". A copy that is not installed can still say so.
- 15: the protocol of the media worker says `track` instead of `id` and has `selected`, the event `tracks` and the command `subtitle_room`, which keeps the subtitles above the bar.
- 15: the speed goes on to the next file of the same window. The delay row is in the menu only while a subtitle is on.
- 15: in a narrow window, Speed is in More; under 480 px the total time is hidden.
- 15: the timeline that Windows shows cannot be dragged. The cover goes to Windows as a PNG in memory.
- 15: samples version 18, with the folder `tracks`.
- 16: `save_frame` has no path nor format. The media worker keeps the frame and answers its size, `frame_pixels` copies it to shared memory and the export worker of the sandbox encodes it, so the rules of phase 11 for names, permission and never overwriting are the same code.
- 16: `preview` answers the size of the picture. The new command `preview_end` drops what waits when the pointer leaves the timeline or the controls hide.
- 16: the second player ends after 3 s without use and adds some 80 MB while it lives. At least 30 ms pass between two pictures, and the one before stays up to 250 ms. While the timeline is dragged only the time is shown.
- 16: the picture is of the nearest key picture before the point: up to 3 s early in MPEG streams, and none if key pictures are too rare. HDR pictures over the timeline are not tone-mapped.
- 16: a video left in its first 30 s or last 5 % also loses the position it had. With the history off nothing is offered, and what was stored stays until it is cleared. If the player crashes, the position is not stored. The offer lasts 10.5 s.
- 16: `history.json` is written again if any entry in it had to be left out, also with the history off. An intact file is not touched.
- 16: "Save frame as…" is the dialog of phase 11 with only PNG and JPEG, and pauses the video while it is open. Videos without square pixels are saved as they are seen. The time in the name has hours only from one hour on.
- 16: every menu now stays whole in its window and shortens long names with an ellipsis; every notice has a maximum width and wraps. This is in the code that all of them share.
- 16: texts that the design does not have were written in both languages. A write-protected drive (error 19) counts as no permission everywhere.
- 16: samples version 19, with `long-90min.mkv` and `counter-1080p60.mp4`. `bench preview` makes its own two-hour film the first time.
- 17: ffmpeg writes to an inherited, write-only handle of the temporary file (`fd:`) and tells its progress on `pipe:2`; section 5.7 says a path and `pipe:1`. MP4 results have no `+faststart`. ffmpeg has a memory limit of 8 GB, which the table of limits does not have.
- 17: the container of a copy can differ from the original's in more cases than FLV: an exact cut of WebM, or 3GP and AVI with codecs that do not fit, gives MP4 or MKV; FLV with subtitles that do not fit gives MKV. It is said before saving, and replacing is not available.
- 17: covers are kept only in MP4, and data tracks (such as those of an iPhone) cannot be kept. They are announced, and replacing is not available (BR-02). An exact cut of a file that keeps its cover seeks only on the input side.
- 17: a result is refused as damaged if ffmpeg reports a demuxing error, or if there are errors and the picture is more than 1 s short. A cut AVI, WMV, FLV or TS that ffmpeg reads without errors is saved as it is.
- 17: if the video is not the one that was probed when the editor opened, the save is refused with its own text.
- 17: sound that a quick cut has to compress again is announced only if it loses quality, and replacing stays available. The panel and the dialog say when turning compresses the picture again. The design has neither text.
- 17: the media worker has the command `Rotate`, and the video surface can take a part of the window.
- 17: the player process ends while the original is replaced. If that is cancelled or fails, the video opens again in the editor, paused and with the same edits. If the media worker crashes while editing, the selection is lost.
- 17: a save that was already in place when the user cancelled it to leave is told, and the window stays open. The closing question now says the truth for a replacement. Both apply to images too.
- 17: the Edit button is disabled, with its reason, when the length is unknown or under 0.1 s.
- 17: when the file name would have less than 72 px, in both editors, Leave is a back arrow before the name and Save an icon. The design draws nothing narrower than 560 px.
- 17: new version of the samples. `leview_win::file::hold` is public only for the tests.
- 18: the editor of videos and songs is one, `editor/trim.rs` and `windows/media/trim.rs`; `video.rs` and `audio.rs` hold only what is their own.
- 18: a quick cut of FLAC, WAV and AIFF is written again without loss instead of copied, because a copied FLAC keeps the old length and checksum. It starts exactly at the mark.
- 18: tags that have no place in M4A or WAV are named in the save dialog and in the confirmation, and replacing stays available: BR-02 is read as not covering tags, as in phase 11. The user was told. A lost cover (WAV, MKA, or several covers in Ogg and Opus) does block replacing.
- 18: formats that Leview does not write give M4A if the resulting sound is AAC or ALAC, and MKA otherwise. WMA, DTS and AMR give MKA with a quick cut and M4A with an exact one; AC-3 and APE always MKA. An MKA itself is only saved as a copy.
- 18: a quick copy of a lossy song looks for its start 50 ms before the mark (80 in Opus, 100 in WMA), because the first packets do not sound right.
- 18: while a song is edited the queue does not advance. The copy goes after the original in the queue and plays, unless the user saved because of going to another song. Previous after 3 s only goes back to the start; otherwise Next and Previous ask about the edits.
- 18: under 900 px the audio editor has a cover of 96 px, which the design does not show.
- 18: the cover of Ogg and Opus reaches ffmpeg by its standard input as a metadata text, at most 64 MB.
- 19: `PUBLIC_KEY` in `crates/leview-core/src/update.rs` is empty: only the user can create the key (`docs/releasing.md`). Without it no build accepts an update and `cargo xtask release` refuses to publish.
- 19: new dependencies: `minisign-verify` (MIT) in the product; `ureq` now also in leview, with `native-tls-no-default`, which trusts the certificates of Windows and brings none; `minisign` only in tests.
- 19: before replacing files, the installer copies the installed version to `previous`, puts it back if it fails, replaces `leview.exe` last and deletes the copy. It needs about 400 MB more for a moment, also when installing by hand over an older version. The installation cannot be cancelled once it copies. The plan has none of this; it serves P19/AC-5.
- 19: the installer starts `leview.exe --after-update` also if the installation fails, so that the windows come back in the version of before.
- 19: `reopen.json` has three optional fields more: maximised, order and repeat. The zoom of an image is not restored. Queues of more than 20,000 songs come back as their folder.
- 19: if another process opens a file just as Leview ends, the update can fail and the windows come back without positions, order nor notice. No file or edit is lost.
- 19: at most one automatic check a day, also when it fails; none if the settings could not be read, nor in normal builds started with `LEVIEW_DATA_DIR`.
- 19: a failure or warning of the work that the user waited for puts the update off, with the notice in sight.
- 19: `--register` gives the workers of the AppContainer their permission on `leview.exe` again, which an update removes (note 09). Not checked with the normal installer.
- 19: the notes of 07 are settled: `doctor` suggests rsign2 with its version and `--locked`, and `release` reads the commit before the checks.
- 19: new `cargo xtask update-trial`, the program `update-server` and the ignored tests of `updates.rs`. The trial edition has its own name, folder, data, identity and uninstaller, and never uses the data of an installed Leview. `cargo xtask check` also lints with the feature `e2e`.
- 19: texts and states that the design does not have were written in both languages. Under 900 px the notice is reduced to its buttons or progress. There is no notice in the title bar while an image, video or song is edited.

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
- 04: `crates/leview/src/viewer/image.rs` (`drawn`) — if an image prepared in advance is moved or deleted before its first zoom, it stays blurred when zoomed and nothing tells the user why.
- 04: `architecture.md:237` says that the worker decodes the full picture for the first `render` after `use_prefetched`; in the code the UI process sends `open` again. The table of the image worker also lacks `close`.
- 04 (performance): one Next from an animation to a 12-megapixel JPEG is not covered by `bench browse`, because nothing is prepared next to an animation.
- 04 (test): `the_controls_and_the_pointer_hide_when_it_is_still_and_come_back_when_it_moves` (`crates/leview-e2e/tests/play_video.rs:386`, FR-21/AC-5) failed once in 8 runs, because the pointer was still shown over the timeline. Cause found after phase 05: the pointer was hidden again only with the news of the video's time, so it could be seen for up to 1 s; now it is hidden again every 50 ms while the controls are hidden. It made the only full `cargo xtask check` of the phase stop; afterwards the whole end-to-end suite passed, 41 of 41.
- 04 (test): not checked: the comparison of the bar with the design by eye in the final build, the speed of `animated.webp` on screen, a touchpad and a second monitor.
- 05: `a_file_that_cannot_be_opened_does_not_stop_the_way` (`crates/leview-e2e/tests/browse.rs:129`) failed once, because a click on Previous never reached the browsing code, and then passed 7 times. The review found no cause in the program or the test. If it returns, look for the `input` event of `browse()` in the trace and record the pointer position after the release; do not add a retry.
- 05: `crates/leview-core/src/queue.rs:214` — if Next is pressed before the first song has played for 1 s and every later song fails, the queue goes to the first playable song of the folder, not back to the one that was opened.
- 05 (security): 200,000 nested CHAP frames end the image worker, because `lofty` has no depth limit; only the tags of that song are lost.
- 05 (test): GPUI loses a click if a key goes down while the mouse button is held. Not changed.
- 05 (test): the pinch zoom after a key was fixed with an interface test only; no real touchpad was tried.
- 05 (test): `each_required_format_really_sounds` and the other sound tests need a sound device. They measure the level at the Windows audio session, not the pitch or the speakers.
- 05 (test): not checked: Escape during a drag from another program, and a drag that leaves over another program.
- 05 (test): the end-to-end test `a_file_opens_once_wherever_it_is_dropped` takes 167 s; its list of places can be shortened.
- 06 (test): not checked, because it changes the settings of the computer: Windows changing its theme or its accent while Leview is open. Interface tests cover what Leview does with the news, not that Windows sends it.
- 06 (test): writing with an input method (IME) in the text field was not tried.
- 06: in a window of 420 px the last colour goes to a second row.
- 07 (security): `xtask/src/doctor.rs:12` — the suggested `cargo install rsign2` has no version and no `--locked`, and that tool reads the update key.
- 07: `xtask/src/release.rs:39` — the commit to publish is read after the checks and the build; a commit made meanwhile would be tagged without having been checked.
- 07: `crates/leview/src/windows/default_app.rs:62` — if Leview is not registered, the section still sends the user to look for it in Windows Settings.
- 07 (test): removing the registration also deletes extension keys that were there before but empty (15 on the test computer). Harmless.
- 07 (test): a format that no application opens is described as "opens with another application".
- 07 (test): if Windows Settings already shows the list of default applications from before the installation, the first click stays on that old list.
- 07 (test): in the installer, "Hecho por Servaltek" has a grey patch behind it on the white page.
- 07 (test): not checked: the dark theme of the offer and the section by eye, a Windows without a page per application, the offer when every format opens with Leview, a start after a reboot, the message for a failed `--unregister`, and groups of JPEG, PNG or video files from File Explorer (tried with `.ico`, `.mp3` and `.ogg`).
- 07 (test): programs started from a packaged application, such as the Claude app, see a private copy of the registry and of AppData. Start a real installation from File Explorer and check it from outside.
- 08 (test): rows outside the visible part of the panel are missing from the accessibility tree until they are scrolled to; Down and End reach them.
- 08 (test): a long folder path wraps right after "C:"; a right click between a name and its value opens no menu; Tab to "All metadata" at the bottom edge does not scroll it fully into view.
- 08 (test): once, "All metadata" still showed as open after the Space that should close it; it did not come back in 240 more toggles.
- 08 (test): not checked: the marker on the map by eye, a Windows region with a decimal comma, the sound while the panel opens, an oversized PNG text (only the unit test), and the button for a file that is not there.
- 09: `crates/leview-win/src/process.rs:190` — two attribute values live only because Rust promotes borrowed constants to static memory; bind them to variables or give `Attributes` a lifetime.
- 09 (test): after installing over Leview the permission of the AppContainer on `leview.exe` is not set again, because the worker starts without it. Images open, but the comment in `process.rs` does not match, and it is unknown whether every Windows allows it.
- 09 (test): Windows lists Leview under "Open with" for `.psd`, which it does not open. Cause unknown.
- 09 (test): the first image ever took 1818 ms in one bench and 428 ms in another; after a real installation, 301 ms.
- 09 (test): not checked: a clean Windows without codecs, the "Open with" menu by hand for the new formats (the list was asked to Windows), the pages of the installer again, an update to a different version, and the network with the real worker (only with a test program).
- 10 (test): not checked: Show in folder in File Explorer itself (Arke replaces it on this computer, and there the file was selected), a real network drive or a USB drive without a bin, the Windows warning for an oversized file, pasting a large photo or into an editor other than Paint, and the deletion of a read-only file on a FAT drive.
- 10 (test): once, More did not show its menu when it was opened through UI Automation; not explained.
- 10 (test): end-to-end tests fail if another window covers Leview. In the whole run, `a_long_animation_takes_no_more_memory_with_each_frame` and `a_file_opens_once_wherever_it_is_dropped` failed for that reason.
- 11: `crates/leview-win/src/save_file.rs` (`put_back`) — if Windows reported an error after both renames were done, the dialog would name a temporary file that does not exist. Nothing would be lost.
- 11: a worker stuck without using the processor (a slow network drive) keeps the save buttons disabled while it lasts; Cancel works.
- 11: at 480 x 400, three long notices about losses do not fit at once; they scroll, and saving stays enabled.
- 11 (test): a picture with a path of about 260 characters, opened through `\\localhost`, could not be deleted: "It is no longer here", although it was. It looks like the path limit of Windows in the deletion of phase 10. Seen once, not investigated.
- 11 (test): not checked: a really full drive (simulated), FAT or exFAT, a real network server, an image near the memory limit, a real screen reader, the folder picker behind "Change…", Show in folder after a save, and the first-run offer on screen after the change of the dialogs.
- 11: for phases 12 and 13, Direct2D and DirectWrite have not been tried in the sandbox of the export worker, where fonts installed only for the user are missing and dynamic code is forbidden.
- 12: for phase 13, Windows gives an empty font list in the sandbox and drawing text with it fails. A font collection built from the files in `C:\Windows\Fonts` drew text and colour emoji there. Automatic fallback to the emoji font did not work and would have to be built.
- 12 (performance): resizing an edited transparent picture near 268 megapixels, to a size within about 2 % of its own, may pass the 3 GB limit of the export worker. Not tried.
- 12 (test): inside the crop frame the pointer stays an arrow; the code asks for an open hand, which GPUI does not seem to map on Windows.
- 12 (test): UI Automation has the crop frame but not its handles, gives the straighten value in tenths of a degree (its text is right), and has no help text on the disabled Edit button of an animated image.
- 12 (test): a debug build showed an empty stage 4 s after saving an edited DNG; the release build did not.
- 12 (test): a 268-megapixel PNG can be edited with under 2 GB of private memory; the slowest response was 1.6 s, and a result of 130 megapixels took 49 s as JPEG.
- 12 (test): not checked: a full disk, a saved result near 268 megapixels, the editor in dark theme, in English or at another scale than 175 %, a real screen reader, two-finger zoom and touch.
- 13: `crates/leview/src/editor/mod.rs` (save, Undo and Redo) — Ctrl+S and then Ctrl+Z within milliseconds, while a layout is pending, saves without the last step.
- 13: a Ctrl+X that waits in a text, followed within milliseconds by a click on the size or colour code field and Ctrl+V there, pastes the old clipboard. Input methods get the selected text as it was before what is waiting.
- 13: when Windows ends the session, unsaved edits are lost without a question, because GPUI always agrees to end it. Not caused by this phase.
- 13: with about 50 strokes across most of the picture, a colour slider redraws them all in about 100 ms. Each shaded emoji adds about 35 ms to a save for each 512-pixel part that it touches.
- 13: `a_jump_ends_where_it_was_asked_in_every_container` (`crates/leview/tests/media.rs`) failed once while another build was running, and passed when repeated.
- 13 (test): cosmetic: the caret covers part of the last letter at low zoom; a sliver of the chosen swatch shows beside the open font list; in a very small window the handles almost cover a short text.
- 13 (test): the handles of objects are not in UI Automation, as those of the crop frame.
- 13 (test): not checked: input methods and the emoji panel of Windows, other scales than 175 %, dark theme in a narrow window, the focus after "Stay" in a real window (it has interface tests), a font on a slow disk, and the first version of Windows 11, which draws flat emoji.
- 14: before the first public release, print on paper with a real printer: margins, copies, offline, paused or without paper, a network one, and a driver of another maker, which may need to open its own program.
- 14: the tone of a hidden area can still split candidate texts in two groups in a noisy photo, or if the letters cover about half of the area.
- 14: with five very large hidden areas that overlap, or four in a picture of 192 megapixels, and an angle, moving one takes 110 to 178 ms.
- 14: selecting text in text fields and in the information panel, and moving the picture in the viewer, still ignore the position where the button goes up.
- 14: if a process ends inside `StartDocW`, or if a shared printer changes its name or title, the job stays in the queue of Windows.
- 14 (test): not checked: a person reading the hidden areas (a model did it), a driver that hangs with its window open, closing with unsaved edits while the printer asks, and printing near 268 megapixels.
- 15: `bench audio` gives 103 MB and the target is 100. The commit before gave 102 and phase 05 gave 59, so it grew between those phases, cause not known. Find it in phase 20 at the latest.
- 15: while paused, going from a delay of +0.5 s to -0.5 s can show no embedded subtitle until playback goes on.
- 15: a press by UI Automation in the same instant in which a menu closes is lost; 60 ms later it works.
- 15: with Quick Settings open, Windows can keep a paused player as the current one when another starts. With it closed, the last one that started is the current one.
- 15 (test): not checked: picture subtitles (PGS, VobSub), a slow network folder, a real screen reader, listening by ear, Leview pinned to the taskbar, and an update from an installation without the identity.
- 16: memory, to settle in phase 20 (NFR-04, 300 MB): a two-hour film of 1080p takes 323 MB before any picture over the timeline and 401 MB with them. By the code, the 323 MB is not from this phase; the version before was not measured. `bench video` gives 281 MB.
- 16 (test): the pointer test of phase 04 (`play_video.rs`, FR-21/AC-5) failed 2 times in 11 runs: once the pointer was still shown over the timeline, as in phase 04, and once it was not shown 1.5 s after it moved. 48 repetitions of only those steps did not fail. Cause not known.
- 16: a saved frame of an HDR video can be a little darker than the screen, because mpv adapts the screen to the brightness of the monitor and not the frame that it gives.
- 16 (test): the picture over the timeline covers subtitles and notices while the pointer is there. Choosing a subtitle while paused exactly where it starts shows nothing until playback goes on.
- 16 (test): not checked: the pending state of the timeline on screen, a slow or network drive, the position when Windows ends the session, "Show in folder" after saving a frame, scales other than 175 %, and a real screen reader.
- 17: if another program holds the temporary file for more than 2 s after a cancel, the file stays and only the trace says so, while the window says that no file was left behind.
- 17: a video deleted or moved while it is edited still gets the question about replacing, and then the general text "Leview couldn't write the file".
- 17 (test): a quick cut can keep one or two pictures after the chosen end, with gaps between them, because of the order in which they are stored. All that was selected is there.
- 17 (test): E pressed in the same instant in which the first picture of an image appears did nothing, once. Not investigated.
- 17 (test): not checked: that the sound goes silent while editing (the tests run at volume 0), the result in another graphical player, scales other than 175 %, the folder picker after a failure, a full disk, camera data tracks and damaged videos on screen, and a real screen reader.
- 18 (test): the player shows an MKA copy, such as that of a quick cut of a WMA, by its file name, although its tags are in the file: Leview does not read the tags of MKA (see phase 05).
- 18: tags without a name in the information panel, such as Composer or Lyrics, are in English in the Spanish dialog, as in that panel.
- 18 (test): "Try again" after a failed save goes back to the name and folder instead of saving at once, also in videos.
- 18 (test): not checked: listening by ear, a global media key while editing, AIFF and ALAC and lost tags or covers on screen, a real APE file, the folder picker after a failure, a full disk, scales other than 175 %, a real screen reader, and the result in another player.
- 19 (test): if the installer is killed by force, two `is-*.tmp` files (50 MB) stay in the program folder, and neither the next update nor the uninstaller removes them.
- 19 (test): with the Updates section, "About" is out of view at the default height of Settings. Focus given by UI Automation does not scroll to it, and its press there does nothing; Tab does scroll.
- 19 (test): in Spanish, the question about unsaved edits puts "Guardar…" on a second line.
- 19 (test): programs started from the packaged Claude app see a private copy of the registry and of new folders in AppData: the ignored tests of `updates.rs` were started from outside it.
- 19 (test): not checked: the real key and a real download from GitHub, the normal installer over an installed Leview, the questions about a save or print in progress on screen, SmartScreen with a downloaded file, a full disk, a power cut half-way, scales other than 175 %, and a real screen reader.
- After 05 (test): on a second computer (3840 x 2160 at 175 %, NVIDIA) 14 of 64 end-to-end tests failed. One failure was the pointer above; the others were a sample song that only `bench audio` made, and tests that read a name too early, assumed 100 % scale or took an ended process for a live one. The whole suite then passed once, 64 of 64, in 1102 s; the three whole runs before it had 2 failures each, not always the same ones.
