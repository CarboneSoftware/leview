# Leview

A free Windows 11 application that opens images, videos and music without extra codecs, and offers the
edits people use most: crop, rotate, draw, write and trim. It opens files; it does not index them or run
in the background.

Made by Servaltek.

## State

In development. There is no version to download yet. Today Leview opens images, videos and
music, goes through the files of a folder and plays songs in a queue. The theme, the accent colour and the
language can be changed in its settings. It has an installer, and it can open the files of File Explorer. It
does not edit anything yet.

The plan is in [`docs/summary.md`](docs/summary.md).

## Build

You need Windows 11 x64, [Rust](https://rustup.rs), [Git](https://git-scm.com), the Visual C++ build tools and
the Windows SDK. From the root of the repository:

```powershell
cargo xtask doctor                 # says what is missing and how to install it
cargo xtask fetch-native           # downloads mpv and FFmpeg, and builds libheif
cargo run -p leview --release      # the first build takes several minutes
```

To check a change:

```powershell
cargo xtask check                  # format, clippy, tests and end-to-end tests
cargo xtask check --no-e2e         # without the last ones
```

To build the installer, which also needs [Inno Setup 6](https://jrsoftware.org/isinfo.php):

```powershell
cargo xtask dist                   # leaves it in target/dist
```

The end-to-end tests open windows of Leview and can move the pointer. Do not use the computer while they
run.

## Licence

[GPL-3.0-or-later](LICENSE). © 2026 Servaltek.

The installer includes mpv, FFmpeg and libheif. [`native/SOURCES.md`](native/SOURCES.md) says where their source
code is.

`vendor/gpui_renderer_d3d11` is part of [GPUI](https://github.com/zed-industries/gpui), under the
[Apache License 2.0](vendor/gpui_renderer_d3d11/LICENSE-APACHE), with
[one change](vendor/gpui_renderer_d3d11/LEVIEW.md).
