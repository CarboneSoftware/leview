# Feature 001 — Initial build: architecture

Status: confirmed on 2026-12-24
Requirements: functional-analysis.md

## 1. Overview

Leview is one Windows program, `leview.exe`, written in Rust with GPUI. All its windows live in a
single **UI process**, which never parses a user's file: it only compares the first 4 KB with the
known signatures to choose the view. Files are read by **worker processes**: the same executable
started with `--worker <kind>`, or FFmpeg. A damaged or hostile file can end a worker, not a window.
Video is drawn by mpv in its own process, on a child window placed under the controls that GPUI draws.
The program is built, checked and released from the maintainer's computer and published on GitHub
Releases of `CarboneSoftware/leview`.

```mermaid
flowchart LR
  EX[File Explorer] -- COM activation --> UI
  CLI[leview.exe files] -- named pipe --> UI
  UI["UI process<br/>GPUI, all windows, editor preview"]
  UI -- "JSON + shared memory" --> IMG["Image worker<br/>one per media window, sandboxed"]
  UI -- JSON --> MED["Media worker<br/>one per player window, libmpv"]
  MED -. draws video in .-> UI
  UI -- "JSON + shared memory" --> EXP["Export worker<br/>one per image save"]
  UI -- "JSON + shared memory" --> PRN["Print worker<br/>one per question or job"]
  UI -- "arguments + progress pipe" --> FF["ffmpeg / ffprobe<br/>one per job"]
  UI -- HTTPS, daily check --> GH[GitHub Releases]
```

**Terms**

| Term | Meaning here |
| --- | --- |
| HWND | The Windows handle of a window. A *child window* is drawn inside its parent |
| DirectComposition | The Windows service that stacks the layers of a window |
| COM | The Windows mechanism that lets File Explorer call into a running program |
| ProgID | The registry name of a file type an application opens, such as `Leview.jpeg` |
| Job object | A group of processes that Windows ends together |
| AppContainer | A Windows sandbox: the process has no access to files or network unless granted |
| Shared memory | A block of memory two processes can see. Used for pixels, too large for JSON |
| UI Automation | The Windows interface used by screen readers, and by our end-to-end tests |
| SMTC | System Media Transport Controls, the Windows media controls and media keys |
| Stage | The area behind the image, video or cover (term from the design) |
| Physical pixels | Real screen pixels. At 150 % scale, 100 design px are 150 physical pixels |

## 2. Components

One repository, one app (`leview`), a Cargo workspace.

| Component | Location | Responsibility | Talks to |
| --- | --- | --- | --- |
| `leview` | `crates/leview` | The executable: process entry, windows, views, UI components, sessions. Only crate that depends on GPUI | All crates below |
| `leview-core` | `crates/leview-core` | Pure logic with no Windows or GPUI calls: format table, open plan, folder sequence, queue, edit document, export plans, settings and history types, worker message types | — |
| `leview-image` | `crates/leview-image` | Decoders, colour, metadata, image worker loop, editor composition, encoders, export worker loop | core, win |
| `leview-media` | `crates/leview-media` | libmpv bindings, media worker loop, ffprobe and ffmpeg jobs | core, win |
| `leview-win` | `crates/leview-win` | Windows services: process launch, sandbox, job object, shared memory, single instance, COM activation, registration, default-app state, clipboard, recycle bin, printing, SMTC, regional formats | core |
| `leview-e2e` | `crates/leview-e2e` | End-to-end tests that drive the real program through UI Automation | the built `leview.exe` |
| `xtask` | `xtask` | Developer commands: `doctor`, `fetch-native`, `fixtures`, `icon`, `check`, `bench`, `licences`, `dist`, `release` | cargo, vcpkg, Inno Setup, gh |

Other folders: `vendor/gpui_renderer_d3d11` (decision 0003), `native/manifest.toml` (pinned binaries),
`installer/leview.iss`, `crates/leview/assets` (icons, application icon, texts).

**Layout of `crates/leview/src`**: `main.rs` (entry and worker dispatch), `app.rs` (lifecycle, open
requests), `ui/` (tokens, icons, components, text input), `windows/` (`media`, `music`, `settings`),
`viewer/`, `player/`, `editor/`, `info/`, `print/`, `update/`, `i18n.rs`.

## 3. Stack

| Concern | Choice | Decision |
| --- | --- | --- |
| Language | Rust 1.100.1, edition 2024, target `x86_64-pc-windows-msvc` with the C runtime linked in (`+crt-static`), because a clean Windows may not have it; pinned in `rust-toolchain.toml` | 0001 |
| Interface | GPUI 0.3.0 (`gpui`, `gpui_platform`), exact versions, renderer patched | 0001, 0003 |
| Interface components | Own, from `design/` | 0007 |
| Processes | One UI process and isolated workers | 0002 |
| Video and audio playback | libmpv 0.42.0, GPL build | 0004 |
| Probe, trim, rotate, mute | FFmpeg 9.1 command line (`ffmpeg.exe`, `ffprobe.exe`) | 0004 |
| Image decoding | Rust decoders; libheif with libde265 and dav1d for HEIC and AVIF | 0005, 0015 |
| Editor drawing | Direct2D and DirectWrite, off screen | 0006 |
| Persistence | JSON files in `%LOCALAPPDATA%\Leview` | 0008 |
| Opening from Windows | Named pipe for the command line, COM `DelegateExecute` for File Explorer | 0009 |
| Authentication | None. There are no accounts | — |
| Licence | GPL-3.0-or-later, copyright Servaltek | 0010 |
| Checks and releases | Local commands; no GitHub Actions | 0011 |
| Installer | Inno Setup 6, per user, Spanish and English | 0012 |
| Updates | GitHub Releases, verified with a minisign signature | 0013 |
| Background | On by default. `Run` entry of the user, a process without windows and a spare image worker | 0016 |
| End-to-end tests | UI Automation from Rust | 0014 |
| Texts | Fluent files, `es` and `en` | — |

**Crates to start from.** Pin exact versions in the workspace `Cargo.toml`. A phase may replace a crate
other than GPUI, libmpv or libheif if it does not meet an acceptance criterion; report it as a
deviation.

`windows` 0.62 (the version GPUI uses, so types match), `image` 0.25, `resvg` 0.51, `moxcms` 0.9,
`libheif-rs` 3.1, `rawler` 0.8, `jxl-oxide` 0.12, `jpeg2k` 0.11, `psd` 0.3, `fast_image_resize` 6.2,
`nom-exif` 3.8 (photo and video metadata), `little_exif` 0.6 and `img-parts` 0.4 (metadata when
saving), `turbojpeg` 1.6 and `webp` 0.3 (encoding), `lofty` 0.26 (tags and covers), `libmpv2` 7.0,
`serde`/`serde_json`, `fluent-bundle` 0.16, `ureq` 3.6 with `native-tls`, `minisign-verify` 0.3,
`uiautomation` 0.26, `winresource` 0.1.

**Native binaries.** Pinned by URL and SHA-256 in `native/manifest.toml`, downloaded to `native/cache/`
(ignored by git) by `cargo xtask fetch-native`:

| Component | Source | SHA-256 |
| --- | --- | --- |
| libmpv 0.42.0 GPL | `github.com/mpv-player/mpv/releases/download/v0.42.0/libmpv-v0.42.0-x86_64-w64-mingw32-gpl.zip` | `b99e0d183024ae479d1b36a93fa262c0297dfb025b99715b98da377ffb6c2913` |
| FFmpeg 9.1 essentials | `github.com/GyanD/codexffmpeg/releases/download/9.1/ffmpeg-9.1-essentials_build.7z` | `835b9a733445ba7a56a37a26cf7bde84e2f3ce7da2a8ec984276bb2abb1b922c` |
| libheif, libde265, dav1d | Built by vcpkg, tag `2026.10.16`, triplet `x64-windows-static` | Pinned by the tag |

## 4. Data model

### Files on disk

All in `%LOCALAPPDATA%\Leview\`, or in the folder given by `LEVIEW_DATA_DIR` (used by tests).

`settings.json`

| Field | Values | Default |
| --- | --- | --- |
| `version` | `1` | `1` |
| `theme` | `system`, `light`, `dark` | `system` |
| `accent` | `{"kind":"preset","name":"teal"}`, `{"kind":"custom","hex":"#RRGGBB"}`, `{"kind":"windows"}` | preset `teal` |
| `language` | `system`, `es`, `en` | `system` |
| `volume` | 0–100, last volume used | `100` |
| `time_display` | `remaining`, `total` | `remaining` |
| `video_history` | bool | `true` |
| `update_check` | bool | `true` |
| `last_update_check` | UTC time or null | null |
| `available_update`, `dismissed_update` | version or null | null |
| `default_app_offer_done` | bool | `false` |
| `background` | bool: start with Windows and stay without windows | `true` |

`history.json`: `{"version":1,"entries":[{"path","size","position_ms","duration_ms","saved_at"}]}`. At
most 200 entries, oldest `saved_at` removed first. A video is recognised by path (case-insensitive) and
size.

`reopen.json`: written just before an update, read and deleted by the first start after it:
`{"version":1,"windows":[{"kind":"media|music|settings","files":[…],"current":0,"position_ms":0,"bounds":[x,y,w,h]}]}`.

`updates/`: downloaded installers, deleted after use.

Rules: files are written to a temporary file and renamed. Unknown fields are ignored; a missing or
invalid field takes its default; an unreadable file is replaced by the defaults (FR-44/AC-2).

### In memory (`leview-core`)

| Type | Content and invariants |
| --- | --- |
| `FormatInfo` | Id, family (`image`, `video`, `audio`), extensions, signature check, `writable`, `level` (`required`, `best_effort`), name shown. One static table, the only list of formats: opening, Open dialog, registration and Settings read it |
| `OpenPlan` | Result of `plan_open(paths)`: media windows (one file each), at most one music window with its queue, `needs_confirmation` when media windows exceed 10 |
| `FolderSequence` | Images and videos of a folder ordered by BR-05 (comparison injected, `StrCmpLogicalW` in production), current item, `next`/`previous` skipping files that no longer exist |
| `Queue` | Songs in order, current, `shuffle` (each once before any repeats), `repeat` (`off`, `one`, `all`), songs that failed |
| `EditDoc` | See below. Value type, cheap to clone. `History` keeps one `EditDoc` per step for undo and redo |
| `VideoEdit` | `start_ms`, `end_ms`, `cut` (`quick`, `exact`), `rotation` (0, 90, 180, 270), `mute` |
| `ExportPlan` | Result of `plan_export(probe, edit)`: container, per-track action (copy, encode, drop), real start, notices to show, whether replacing is allowed, ffmpeg arguments |

`EditDoc`:

- **Source space**: pixels of the original after applying its EXIF orientation. Every coordinate is
  stored in this space, so undoing a crop never moves an object.
- `geometry`: quarter turns, horizontal and vertical flip, straighten angle (-45° to 45°), crop
  rectangle. It defines one affine transform **T** from source space to the output image. The crop is
  always inside the turned picture, so there are no empty corners.
- `adjust`: brightness, contrast, saturation, each -100 to 100, applied to the picture before objects.
- `objects`: ordered from bottom to top. Each has an id, a placement (affine from its own space to
  source space) and a kind: `stroke`, `text`, `shape` or `pixelate`. A new object is placed with the
  inverse of T, so it looks upright when created; later turns and flips move it with the picture.
- A `pixelate` object covers what is below it, including other objects, with blocks that look like a
  mosaic but are invented: random variations, from a seed stored in the object, of one general colour of
  the area. Chosen by the user on 2026-12-28: in tests, a mosaic of averages could be read with 4 blocks
  along the shorter side, and mostly with 3. No block depends on what is under it. Strength gives the size
  of the blocks, and none is smaller than 8 output pixels.

### Limits

| Limit | Value |
| --- | --- |
| Image file size | 1 GB |
| Decoded image | 65,535 px per side and 268 megapixels |
| Memory of an image worker | 3 GB (job object) |
| Worker message | 1 MB per line |

Beyond a limit the file error screen uses the layout of `file-error` with the text "This file is too
large for Leview".

## 5. Interfaces

### 5.1 Command line

| Form | Effect |
| --- | --- |
| `leview.exe` | Start screen, in a new window |
| `leview.exe <file>…` | Opens the files following `OpenPlan`; hands them to the running instance if there is one |
| `leview.exe -Embedding` | Started by COM. Waits for an activation; exits after 10 s without one |
| `leview.exe --register` / `--unregister` | Writes or removes the file-type registration of 5.6, and the start with Windows. The first one leaves that out if `background` is off |
| `leview.exe --after-update` | Reopens the windows of `reopen.json`. Without any, and with `background` on, it is as `--background` |
| `leview.exe --background` | Started by Windows. Stays without windows; ends without showing anything if `background` is off or another instance is running |
| `leview.exe --worker image\|media\|export\|print` | Internal. Runs before any GPUI code |

Environment variables: `LEVIEW_DATA_DIR` (data folder; it also isolates the single-instance name),
`LEVIEW_TRACE=<file>` (timing events, 6). The update address and public key can be overridden only in
builds with the cargo feature `e2e`, which releases never enable.

### 5.2 Single instance and open requests

- First process: creates the mutex `Local\Leview-<user SID>[-<hash of LEVIEW_DATA_DIR>]` and the pipe
  `\\.\pipe\` with the same name, access limited to the current user, remote clients rejected,
  `FILE_FLAG_FIRST_PIPE_INSTANCE`.
- Later process: calls `AllowSetForegroundWindow` for the first one, sends one JSON line
  `{"open":[<path>…]}` (an empty list opens the start screen), waits for `{"ok":true}` and exits. If the
  first is closing and does not answer in 2 s, it becomes the first.
- Every source (pipe, COM, Open dialog, drop) ends in `app::open(paths, origin)`, which applies
  `OpenPlan` and BR-06.
- Paths travel as UTF-16 units (`ipc::WidePath`), because Windows allows names that are not valid
  Unicode.

### 5.3 Worker protocol

Transport: two inherited anonymous pipes, UTF-8, one JSON object per line. Only the handles a worker
needs are inherited.

- Request: `{"id":7,"cmd":"open", …}`
- Reply: `{"id":7,"ok":{…}}` or `{"id":7,"err":{"kind":"damaged","detail":"…"}}`
- Event: `{"event":"time", …}`

`kind` is one of `unsupported`, `damaged`, `not_found`, `no_permission`, `too_large`, `disk_full`,
`in_use`, `internal`. `detail` is technical text for the log, never shown to the user. If a worker
closes its pipe unexpectedly, the request in progress is reported as `damaged` for that file only, and
a new worker starts for the next request.

**Shared memory.** The UI process creates each section, duplicates it into the worker, and knows its
size. It computes every length itself and rejects a reply that does not fit. It copies the pixels before
using them. Pixels are BGRA, 8 bits per channel, sRGB, straight alpha, rows without padding.

**Image worker**, one per media window; a music window starts one to read tags and covers, and ends it
after 30 s without requests. In the background, one more waits for the next image (`workers::Spare`, 0016).
The UI process opens the file read-only, sharing read, write and delete, and passes the handle; the worker
never receives a path.

| Command | Fields | Reply |
| --- | --- | --- |
| `open` | `file` (handle), `extension`, `fit` [w, h] in physical pixels, `section` | `format`, `width`, `height` (upright), `bit_depth`, `has_alpha`, `pages`, `animated`, `rendered` [w, h] |
| `render` | `region` [x, y, w, h], `out` [w, h], `section` | — |
| `prefetch` | `key`, `file`, `extension`, `fit` | — (keeps only the fitted picture, not the full one) |
| `use_prefetched` | `key`, `section` | Same as `open`. The full picture is decoded afterwards, for the first `render` that needs it |
| `animate` | `fit`, `sections` (ring of 4) | Events `frame` {`slot`, `delay_ms`, `index`}; the UI returns a slot with `release` |
| `metadata` | — | `fields` (typed, 5.5), `all` (list of group, name, value) |
| `song` | `file`, `extension`, `fit`, `section` or null | Tags of 5.5, `duration_ms`, `cover` [w, h] or null. Without `section` the cover is not decoded |
| `export_metadata` | `width`, `height` | EXIF, XMP and IPTC blocks ready to write: orientation 1, new size, no embedded preview |

**Media worker**, one per player window. It receives paths, because mpv opens files itself.

| Command | Fields |
| --- | --- |
| `load` | `path`, `paused`, `start_ms`, `video` (bool) |
| `play`, `pause`, `stop`, `quit` | — |
| `seek` | `ms`, `exact` (bool) |
| `volume`, `mute`, `speed` | value |
| `audio_track`, `subtitle_track` | id or null |
| `add_subtitle` | `path` |
| `subtitle_delay` | `ms` |
| `save_frame` | `path`, `format` |
| `preview` | `ms`, `size` [w, h], `section`; answered in order of the latest request, older ones are dropped |

| Event | Fields |
| --- | --- |
| `loaded` | `duration_ms`, `video` {`width`, `height`, `rotation`, `fps`} or null, `tracks` [{`id`, `kind`, `language`, `title`, `codec`, `channels`, `external`}] |
| `first_frame` | — |
| `time` | `ms`, at most 10 per second |
| `state` | `paused`, `ended`, `buffering` |
| `warning` | `sound_unsupported` |
| `stopped` | `ms`, `kind`: playback cannot go past a damaged part |

**Export worker**, one per image save or size estimate: receives the full-size pixels (section), the
`EditDoc`, the output options {`format`, `quality`, `width`, `height`}, the metadata blocks and the
handle of the output file. It sends `progress` events and ends. Cancelling ends the process.

**Print worker**, one per question to a printer and one per job (decided by the user on 2026-12-27). It
runs as the user, outside the sandbox, because it loads the driver of the printer. It receives pixels
already decoded and the edit ready to draw, in read-only sections, never a path of the image. Commands:
`printers`, `describe`, `print` and `forget`. Events: `started` (the job number of Windows), `progress`,
`asking` (the driver has a window open), `wants_front`, `needs_user` and `sent`. Closing its input means
that nobody wants the job.
After a crash or a forced end, a new worker gets `forget`, which deletes that job only if its number,
printer and title are the same, and answers `forgotten`. Messages go through a handle of their own,
because drivers may write in the standard output. Windows disables the window that owns the one of a
driver, so the worker offers an invisible window of its own, and asks to be in front (`wants_front`)
before the job starts. The UI process never loads the printing library of
Windows.

### 5.4 Video surface

1. The player creates a child window (`WS_CHILD | WS_DISABLED`) in the UI process, sized to the stage,
   and gives its HWND to the media worker as mpv's `wid`.
2. The GPUI window uses `WindowBackgroundAppearance::Transparent`. With the patch of decision 0003,
   GPUI's layer is composed above child windows. The stage paints nothing over a video and paints an
   opaque background in every other case.
3. Mouse input reaches GPUI because both child windows are disabled.
4. The player resizes the child window; mpv follows it. The UI process never waits for the worker while
   resizing.

mpv options fixed by Leview: `config=no`, `load-scripts=no`, `ytdl=no`, `access-references=no`,
`load-unsafe-playlists=no`, `autocreate-playlist=no`, `media-controls=no`, `osc=no`, `osd-level=0`,
`input-default-bindings=no`, `keep-open=yes`, `idle=yes`, `hwdec=auto`, `sub-auto=exact`,
`audio-pitch-correction=yes`, `stop-screensaver=yes`, `audio-display=no`, and
`demuxer-lavf-o=protocol_whitelist=file`.

### 5.5 Metadata fields

`FileFacts` (from the UI process, by file system): name, folder, size, created, modified.
`ImageFacts`: format, width, height, bit depth, pages, `Capture` {taken, camera, lens, aperture,
exposure, iso, focal length}, `Location` {latitude, longitude}.
`MediaFacts` (from ffprobe): container, duration, bit rate, video {codec, width, height, fps}, audio
tracks {codec, channels, sample rate, language}, subtitle tracks {format, language}, recording {date,
device, location}, tags. Missing values are absent, never empty text.

Map link: `https://www.openstreetmap.org/?mlat=<lat>&mlon=<lon>#map=16/<lat>/<lon>`, built from numbers
only, opened with `ShellExecuteW` on click.

### 5.6 Windows registration

Written under `HKCU\Software` by `leview.exe --register`, from `FormatInfo`. Removed by `--unregister`.

- `Classes\CLSID\{…}\LocalServer32` → `"<path>\leview.exe"`. The GUID is generated once in phase 07 and
  never changes.
- `Classes\Leview.<format>`: `FriendlyTypeName`, `DefaultIcon`, `shell\open` with
  `MultiSelectModel=Player`, `shell\open\command` with `DelegateExecute={…}`.
- `Classes\.<ext>\OpenWithProgids` → `Leview.<format>`.
- `Classes\Applications\leview.exe` with `SupportedTypes` and the same `shell\open`.
- `Leview\Capabilities` (`ApplicationName`, `ApplicationDescription`, `FileAssociations`) and
  `RegisteredApplications\Leview`.
- `SHChangeNotify(SHCNE_ASSOCCHANGED)` at the end.

Only while the setting `background` is on (0016), written by `--register` and by the settings, which also remove it:
`Software\Microsoft\Windows\CurrentVersion\Run`, value `Leview` → `"<path>\leview.exe" --background`. A Leview
with `LEVIEW_DATA_DIR`, or built with `e2e`, never touches it. The choice of the user in *Startup apps* of
Windows is left alone.

State of each format: `IApplicationAssociationRegistration::QueryCurrentDefault` compared with the
ProgID. Settings page: `ms-settings:defaultapps?registeredAppUser=Leview`; if it cannot be opened,
`ms-settings:defaultapps`.

The class object is registered with `REGCLS_MULTIPLEUSE` from a multithreaded COM thread at the very
start of `main`, so the path arrives while GPUI starts.

### 5.7 Export of video and audio

`plan_export` decides; `leview-media` runs the plan. Every ffmpeg call uses an argument list, never a
shell, plus `-nostdin -hide_banner -protocol_whitelist file,pipe -progress pipe:1` and a
`-format_whitelist` with the demuxers of `FormatInfo`.

| Case | Result |
| --- | --- |
| Containers Leview writes | MP4, M4V, MOV, 3GP, MKV, WebM, AVI, TS, M2TS, MTS; MP3, M4A, FLAC, WAV, OGG, Opus, AIFF |
| Other containers | "Save as copy" only. Video: MP4 if every kept codec fits, otherwise MKV. Audio: M4A if AAC or ALAC, otherwise MKA |
| Quick cut | Copies every track. Real start = last keyframe at or before the chosen start, found with ffprobe |
| Exact cut, 8-bit source | H.264 (`libx264`, CRF 18, `medium`); sound re-encoded in its own codec when possible, otherwise AAC 256 kb/s |
| Exact cut, 10-bit or HDR source | HEVC 10-bit (`libx265`, CRF 20, `medium`), keeping colour information |
| Rotation in MP4, M4V, MOV, 3GP | Changes the orientation mark; the picture is not compressed again |
| Rotation in other containers | Compresses the picture again; the panel says so before saving |
| Remove sound | Drops audio tracks; the picture is copied unless the cut is exact |

Songs: the exact cut re-encodes with the same codec and at least the same bit rate; FLAC, ALAC, WAV and
AIFF stay lossless. Tags and cover are kept.

### 5.8 Saving files

1. Write to `.<name>.<random>.leview-tmp` in the destination folder.
2. On success, flush, then rename (new file) or `ReplaceFileW` (replace or overwrite after asking).
3. On failure or cancel, delete the temporary file. The original is never opened for writing.
4. A player showing the file being replaced unloads it before step 2 and loads it again after.

### 5.9 Update source

- `GET https://api.github.com/repos/CarboneSoftware/leview/releases/latest`, `User-Agent:
  Leview/<version>`, no other data.
- Release `v<version>` holds `Leview-<version>-setup.exe` and `Leview-<version>-setup.exe.minisig`. The
  trusted comment of the signature is exactly `leview <version> x64`.
- Accepted only if the signature is valid for the embedded public key, the trusted comment matches the
  release, and the version is higher than the current one.
- Install: `setup.exe /SILENT /SUPPRESSMSGBOXES /NORESTART /AFTERUPDATE=1`, which ends by running
  `leview.exe --after-update`.

## 6. Cross-cutting concerns

- **Errors.** `leview-core::Error` has the kinds of 5.3. Views map a kind to a text; technical details go
  to the trace only. `unwrap` and `expect` are not allowed outside tests and startup (clippy enforces
  it). A panic in a background task becomes an `internal` error.
- **UI thread.** No file, network, registry or process wait on it, and no call longer than 8 ms. Network
  drives can block for seconds: even checking that a file exists runs in the background.
- **Cancelling old work.** Each view numbers its requests and ignores answers to earlier numbers.
- **Process lifetime.** Every worker and ffmpeg job belongs to a job object with
  `JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE`, so nothing survives the UI process (NFR-07). GPUI has
  `QuitMode::Explicit`: `app::end_without_windows` ends the program after its last window, once no file is on
  its way to it. While `background` is on (0016), which it is until the user turns it off, the
  process goes on without windows, keeps its COM object and has a spare image worker while
  `background::is_on`. The installer ends it through a hidden window of the class `LeviewBackground`.
- **Logging and measurement.** No log by default. `LEVIEW_TRACE=<file>` writes one JSON line per event:
  `{"t_us", "process", "event", …}`. Events used by `xtask bench`: `process_start`, `window_visible`,
  `image_visible`, `video_first_frame`, `audio_started`, `input`, `response`. Nothing is ever sent.
- **Security.** Untrusted: file content, file names, metadata, subtitle text, update responses and all
  that workers send. Rules: files are parsed only in workers; external references are never followed
  (SVG, playlists, reference movies); lengths are checked before allocating; processes are started with
  argument lists and an absolute path to our own binaries; DLLs load only from the installation folder
  and System32 (`SetDefaultDllDirectories`). Leview never asks for administrator rights.
- **Secrets.** Only the update signing key. It is created and kept by the maintainer, outside the
  repository; no agent creates, reads or types it (0013).
- **Texts.** Every visible text is a Fluent key in `crates/leview/assets/i18n/{en,es}/leview.ftl`. A
  unit test fails if the languages have different keys or variables. The English texts are those of the
  design. Dates, numbers and sizes use the Windows regional format through `leview-win::locale`.
- **Design.** `ui/tokens.rs` mirrors `design/tokens.json`; a unit test compares them. Views use tokens,
  never literal colours or sizes. The accent rule is a port of `derive()` in
  `design/source/src/tokens.mjs`, tested with its values.
- **Accessibility.** Every interactive component sets a role, a name and its state, is reachable with
  Tab, and shows the 2 px focus ring. Tooltips show the shortcut.
- **Window sizes.** First size, in design px: media 1280 × 800, start and music 960 × 640, settings
  840 × 924, reduced to fit the screen. Smallest: 420 × 480.
- **Keyboard.** One table of shortcuts per view (FR-45). A text being typed takes every key. A control
  focused with the keyboard takes Space, Enter and arrows; otherwise they are shortcuts.
- **Unfinished controls.** A control appears in the phase that makes it work. No phase ships a button
  that does nothing.
- **Origin.** "Made by Servaltek" / "Hecho por Servaltek" appears in the About section, the README, the
  installer publisher and the properties of `leview.exe` (`CompanyName`, `LegalCopyright`).

### Answers to the open questions of the design

| # | Answer |
| --- | --- |
| 1 | "Continue from 43:10", as drawn: a label uses hours only when the time it shows reaches one hour. The bar follows FR-22 |
| 2 | Ctrl + arrows pan a zoomed image |
| 3 | The control focused with the keyboard wins; without one, Space and arrows are shortcuts |
| 4 | A notice at the bottom left with the reason, for copy, delete, save frame and print |
| 5 | Every window reopens after an update, players paused at their position. Unsaved edits always ask first |
| 6 | The default-application offer waits for the first start screen |
| 7 | "Fit" enlarges a small image. Opening still shows it at 100 % |
| 8 | "Save frame" writes a PNG next to the video. "Save frame as…", in More, allows folder, name and JPEG. If the folder cannot be written, "Save frame" opens that dialog |
| 9 | The printer's own paper size |
| 10 | 0.25x to 2x in steps of 0.25x |
| 11 | Ctrl+C copies and Ctrl+Shift+S saves the frame. Show in folder has none |
| 12 | A plain strip |
| 13 | The formats Leview registers |
| 14 | A provisional icon, one SVG file that is easy to replace (phase 01) |
| 15 | Generated by `cargo xtask licences` |
| 16 | Checked against Windows in phase 07 |
| 17 | Windows contrast themes are out of this version |

## 7. Testing strategy

| Level | Tool | Owner | Scope |
| --- | --- | --- | --- |
| Unit | `cargo test` | implementer | All of `leview-core`; parsers, encoders and plans with fixtures |
| Interface | `#[gpui::test]` | implementer | Components: states, focus order, shortcuts, narrow layout |
| Integration | `cargo test` | implementer | Real workers and ffmpeg on fixtures, including damaged files |
| End-to-end | `leview-e2e` (UI Automation) | tester | One test per acceptance criterion where repeatable |
| Speed and memory | `cargo xtask bench` | implementer, tester | NFR-03 to NFR-06 |

- All checks run locally with `cargo xtask check` (format, clippy, tests, end-to-end). There is no remote
  CI (0011).
- End-to-end tests drive real windows: they run one at a time, on a desktop session nobody is using.
  Each starts Leview with its own `LEVIEW_DATA_DIR`.
- `cargo xtask fixtures` creates sample files in `target/fixtures`: generated by code or FFmpeg when
  possible, otherwise downloaded from `fixtures/manifest.toml` (URL, SHA-256, licence that allows it).
- Some checks need what this computer lacks: a clean Windows 11, the reference computer of the analysis,
  a second screen, a printer. The tester asks the user and reports what could not be checked.

## 8. Phases

| # | Phase | Goal | Apps | Verification | Complexity | Review focus | Depends on |
| --- | --- | --- | --- | --- | --- | --- | --- |
| 01 | Walking skeleton | Leview opens its start screen; checks and an end-to-end test run with one command | leview | ui | medium | none | — |
| 02 | Open an image | An image opens in its window, or explains why it cannot | leview | ui | high | security, performance | 01 |
| 03 | Play a video | A video plays with the full set of controls | leview | ui | high | security, performance | 02 |
| 04 | Zoom and folder browsing | Zoom, pan, animations, and moving through the folder | leview | ui | medium | performance | 03 |
| 05 | Music and queue | A folder of songs plays; several files open together | leview | ui | medium | performance | 03 |
| 06 | Settings | Theme, accent, language and About | leview | ui | medium | none | 02 |
| 07 | Installer and Windows integration | Leview installs and opens files from File Explorer | leview | ui | high | security | 05, 06 |
| 08 | Information panel | Details of images, videos and songs | leview | ui | medium | security | 04, 05 |
| 09 | Remaining formats and sandbox | HEIC, AVIF, SVG, RAW and the rest open, in a sandbox | leview | ui | high | security | 07, 08 |
| 10 | File actions | Copy, show in folder, delete | leview | ui | low | none | 04, 05 |
| 11 | Save, convert and resize | Saving an image as a copy or over the original | leview | ui | high | none | 09, 10 |
| 12 | Image editor | Crop, rotate, straighten and adjust, with undo | leview | ui | high | performance | 11 |
| 13 | Draw, text and shapes | Annotations that stay editable until saving | leview | ui | high | none | 12 |
| 14 | Pixelate and print | Hiding areas and printing | leview | ui | medium | none | 13 |
| 15 | Player extras | Tracks, subtitles, speed and media keys | leview | ui | medium | none | 05 |
| 16 | Timeline preview, resume and frames | Pictures on the timeline, continuing a video, saving a frame | leview | ui | medium | performance | 06, 10, 15 |
| 17 | Trim, rotate and mute a video | A video is cut and saved | leview | ui | high | security | 11, 16 |
| 18 | Trim audio | A song is cut and saved | leview | ui | low | none | 17 |
| 19 | Updates | New versions are announced, verified and installed | leview | ui | high | security | 07, 18 |
| 20 | Release 1.0 readiness | Version 1.0 meets the targets on a clean Windows | leview | ui | medium | performance | 19 |

## 9. Traceability

| Requirement | Phases |
| --- | --- |
| FR-01 | 02 (AC-2, AC-3), 03 and 05 (AC-4), 07 (AC-1) |
| FR-02 | 05, 07 |
| FR-03 | 04 |
| FR-04 | 01 (layout), 02 (AC-1), 05 (AC-2), 06 (settings button) |
| FR-05 | 02, 04 (animated PNG), 08 (AC-5), 09; final check in 20 |
| FR-06 | 02 (AC-1 to AC-3), 03 (AC-4) |
| FR-07 | 10 |
| FR-08 | 02 (AC-1), 04 |
| FR-09 | 04 (AC-1, AC-2), 12 (AC-3) |
| FR-10 | 08 |
| FR-11 | 12 (AC-1, AC-2, AC-3, AC-5), 13 (AC-4) |
| FR-12 | 12 |
| FR-13, FR-14, FR-15 | 13 |
| FR-16 | 12 |
| FR-17 | 14 |
| FR-18 | 11, 12 (with edits) |
| FR-19 | 14 |
| FR-20 | 03; final check in 20 |
| FR-21, FR-22, FR-23 | 03, 05 (music) |
| FR-24 | 16 |
| FR-25, FR-26 | 15 |
| FR-27 | 16 |
| FR-28 | 08 |
| FR-29, FR-30 | 17 |
| FR-31 | 16 |
| FR-32 | 05; final check in 20 |
| FR-33, FR-34, FR-35 | 05 |
| FR-36 | 08 |
| FR-37 | 18 |
| FR-38 | 15 |
| FR-39, FR-40, FR-42 | 06 |
| FR-41 | 07 |
| FR-43 | 19 |
| FR-44 | 06, 07 (default application), 16 (video history), 19 (update check) |
| FR-45 | 02, 03, 04, 05, 08, 10, 11, 12, 13, 14, 17, 18; full check in 20 |
| NFR-01, NFR-02 | 01 |
| NFR-03 | 02, 03, 04, 05, 07, 12, 16; final measurement in 20 |
| NFR-04 | 02, 03, 05; final measurement in 20 |
| NFR-05 | 07, 20 |
| NFR-06 | 03, 20 |
| NFR-07 | 01, 02, 07 |
| NFR-08 | 03, 07, 08, 09, 16, 19 |
| NFR-09 | 02, 03, 09, 17 |
| NFR-10 | 01, 06, 07, 08 |
| NFR-11 | 01, 06; full check in 20 |
| NFR-12 | 06, 07, 09, 20 |
| NFR-13 | Every phase, against the design |
| BR-01, BR-03 | 11, 17, 18 |
| BR-02 | 11, 17, 18 |
| BR-04 | 11, 14 |
| BR-05 | 04, 05 |
| BR-06 | 02, 05 |
| BR-07 | 03, 05, 15 |
| BR-08 | 11, 12, 17, 18, 19 |
| User: made in Rust with GPUI | 01 |
| User: distributed from a GitHub repository | 07, 19 |
| User: states it is made by Servaltek | 01, 06, 07 |

## 10. Risks and open points

- **Start time.** On the development computer the first GPUI frame takes about 730 ms, of which about
  600 ms is Windows creating the graphics device. The limit is 1 s. Mitigation: the image worker starts
  before GPUI and decodes in parallel. Measured in phase 02; the reference computer is still untested.
- **mpv under GPUI.** Composition, resizing and a hung or killed video process were tested with a
  simulated video window, not with mpv. Phase 03 starts with this check. Fallback: mpv's software
  renderer through shared memory, slower at 4K.
- **Patched renderer.** The one-line change must be applied again on every GPUI upgrade. A pixel test in
  phase 03 fails if it is lost.
- **Several Windows media controls in one process.** Not tested. Fallback in phase 15: the media worker,
  one process per player, owns them.
- **Sandbox.** AppContainer with the decoders is not tested. Fallback in phase 09: a restricted token at
  low integrity.
- **No remote checks.** Contributions are not checked automatically, and running them locally executes
  their code. The maintainer reads the changes before running `cargo xtask check`.
- **Unsigned installer.** Windows shows "unknown publisher" (accepted in the analysis).
- **Clean Windows 11.** Windows Sandbox is not part of the Home edition that this computer has. Phases
  09 and 20 need a virtual machine or a second computer.
- **Source code of GPL components.** Every release must offer the exact source of mpv, FFmpeg and their
  libraries. Phase 07 lists them; phase 20 checks it.
- **Patents.** H.264, HEVC and AAC are covered by patents in some countries, independently of the
  licences of the decoders. Whether that matters for this distribution is for the user to assess.
- **16-bit images.** Editing and saving work with 8 bits per channel. The save dialog says so when the
  original has more.
