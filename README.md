# Leview

A free Windows 11 application that opens images, videos and music without extra codecs, and does the edits people
use most: crop, rotate, draw, write and trim. It opens files: it does not index them, and it does not run in the
background unless you ask it to.

Made by Servaltek.

![Leview with a picture of some hills at sunset](pictures/image.png)

| Editing an image | Playing a video | Playing music |
| --- | --- | --- |
| ![The crop tool over a picture](pictures/edit.png) | ![A paused video with its controls](pictures/video.png) | ![A song with its cover and its queue](pictures/music.png) |

## State

Version 1.0.0 is ready, but it is not published yet: there is nothing to download. Until then, you can
[build it](#build). [`CHANGELOG.md`](CHANGELOG.md) says what it has.

## What it does

- **Images.** Zoom, full screen, animations, information about the photo and its camera, copying and printing.
  The Previous and Next buttons go through the images and videos of the folder.
- **Editing images.** Crop, turn, flip and straighten. Adjust brightness, contrast and saturation. Draw, write, add shapes
  and pixelate what nobody should see. Save it in another format or size.
- **Videos.** Sound tracks and subtitles, speed, pictures over the timeline, saving a frame as an image, and continuing a
  long video where you left it. Trim it, turn it or remove its sound.
- **Music.** A queue with covers, shuffle and repeat. Trim a song and keep its details.
- **Saving.** A copy is always the first choice. Replacing the original asks first.
- **Windows.** Light and dark themes, an accent colour, the media keys, and Spanish and English. It works with the keyboard
  alone. Screen readers find the name of each control, but do not read notices and errors aloud yet, nor say whether
  *Fit to window* is on.

Leview has no accounts and collects nothing. It connects to the internet by itself for one thing: to ask GitHub, once a day,
if there is a new version. You can turn that off in its settings.

## Formats

These open always:

| | Opens | Also saves |
| --- | --- | --- |
| Images | JPEG, PNG, GIF, WebP, BMP, TIFF, ICO, HEIC, AVIF, SVG | JPEG, PNG, WebP, BMP, TIFF |
| Videos | MP4, MOV, 3GP, MKV, WebM, AVI, WMV, FLV, MPEG, MPEG-TS | MP4, MOV, 3GP, MKV, WebM, AVI, MPEG-TS |
| Music | MP3, M4A, AAC, FLAC, WAV, Opus, OGG, WMA, AIFF | MP3, M4A, FLAC, WAV, Opus, OGG, AIFF |

These usually open, although some kinds of them may not:

| | Opens |
| --- | --- |
| Images | Camera RAW (DNG, CR2, CR3, NEF, ARW, RAF, ORF, RW2), JPEG XL, JPEG 2000, TGA, DDS, EXR, HDR, QOI, PNM |
| Videos | VOB, OGV |
| Music | APE, AC-3, DTS, AMR, MKA |

What Leview opens and cannot save can still be edited: it is saved as a copy in another format. Animated images cannot be
edited.

## Install

There is no installer to download yet. When there is, it will be on the
[releases page](https://github.com/CarboneSoftware/leview/releases), and it will work like this. The one that you build
yourself works in the same way.

It needs Windows 11 of 64 bits (x64). It is installed only for your user, so it does not ask for an administrator.

### The warning of Windows

The installer has no certificate of a known publisher, so Windows may show *Windows protected your PC*. To go on:

1. Select **More info**.
2. Check that the name of the file is that of the installer, such as `Leview-1.0.0-setup.exe`.
3. Select **Run anyway**.

Only do it with an installer from the releases page of this project, or with your own.

If *Smart App Control* is on, Windows can block the installer without a way to go on.

### Opening your files with Leview

Windows only lets you choose the default application yourself. In Leview, open **Settings** and select
**Open Windows Settings**: it takes you to the right page.

To remove Leview, use **Installed apps** in Windows Settings.

### Keeping Leview ready

When you close its last window, Leview ends, and nothing of it starts with Windows. If you prefer that your files open
sooner, turn on **Keep Leview in the background** in **Settings**. Leview then starts with Windows without showing anything,
and stays after you close its windows. It uses some memory all that time. There is no icon beside the clock: turn it off in
the same place.

## Keyboard

| Action | Images | Videos and music |
| --- | --- | --- |
| Previous and next file | Left and Right, Page Up and Page Down | Page Up and Page Down |
| Back and forward 5 seconds | | Left and Right |
| Zoom, or volume | + and - | Up and Down |
| Play or pause | Space, in animations | Space |
| Full screen | F11 | F11 or F, in videos |
| Mute | | M |
| Information | I | I |
| Edit | E | E |
| Undo and redo | Ctrl+Z and Ctrl+Y | Ctrl+Z and Ctrl+Y |
| Save | Ctrl+S | Ctrl+S, while editing |
| Open | Ctrl+O | Ctrl+O |
| Print | Ctrl+P | |
| Delete the file | Delete | Delete |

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

The end-to-end tests open windows of Leview and can move the pointer. Do not use the computer while they run.

## Licence

[GPL-3.0-or-later](LICENSE). © 2026 Servaltek.

Leview includes mpv, FFmpeg, libheif and other components, each with its own licence. **Settings** has the whole list, and
[`native/SOURCES.md`](native/SOURCES.md) says where the source code of the libraries is.

`vendor/gpui_renderer_d3d11` is part of [GPUI](https://github.com/zed-industries/gpui), under the
[Apache License 2.0](vendor/gpui_renderer_d3d11/LICENSE-APACHE), with
[one change](vendor/gpui_renderer_d3d11/LEVIEW.md).
