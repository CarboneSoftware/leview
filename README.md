<div align="center">

<img src="crates/leview/assets/icon/leview.svg" width="88" height="88" alt="">

# Leview

**Images, videos and music in one fast application for Windows 11.**<br>
No extra codecs, no accounts, no ads. Free and open source.

<a href="https://github.com/CarboneSoftware/leview/releases/download/v1.0.0/Leview-1.0.0-setup.exe"><img src="pictures/download.svg" width="300" height="60" alt="Download Leview for Windows 11"></a>

Version 1.0.0 · 117 MB · 64 bits (x64) · No administrator needed<br>
[What is new](CHANGELOG.md) · [All versions](https://github.com/CarboneSoftware/leview/releases) · [If Windows shows a warning](#the-warning-of-windows)

<img src="pictures/image.png" width="860" alt="Leview with a picture of some hills at sunset">

</div>

## Faster and lighter than Photos

A photo of 12 megapixels, opened in the same way in Leview and in Microsoft Photos, the viewer that comes with Windows 11:

<picture>
  <source media="(prefers-color-scheme: dark)" srcset="pictures/compared-dark.svg">
  <img src="pictures/compared-light.svg" width="880" alt="Bars that compare Leview with Microsoft Photos. The numbers are in the table below.">
</picture>

| | Leview | Photos | Leview needs |
| --- | ---: | ---: | ---: |
| On screen, with the app closed | **534 ms** | 701 ms | 24 % less |
| On screen, with the app waiting | **371 ms** | 445 ms | 17 % less |
| Memory with the photo open | **199 MB** | 292 MB | 32 % less |
| Memory without a window | **58 MB** | 101 MB | 43 % less |

<sub>Medians of 10 runs on one computer (Ryzen 7 5700G, RTX 3060, 4K screen), so yours will give other numbers. Leview waits in the
background from the moment that Windows starts, unless you turn it off. Photos only stays after you have used it.
[How it was measured, and how to repeat it](docs/benchmarks/README.md).</sub>

## A look

<table>
  <tr>
    <td width="50%" valign="top">
      <img src="pictures/edit.png" alt="The crop tool over a picture">
      <br><b>Edit your images</b><br>Crop, turn, adjust, draw, write and pixelate.
    </td>
    <td width="50%" valign="top">
      <img src="pictures/video.png" alt="A paused video with its controls">
      <br><b>Watch your videos</b><br>Subtitles, sound tracks, speed, and pictures over the timeline.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="pictures/trim.png" alt="A part of a video chosen on its timeline">
      <br><b>Trim a video in seconds</b><br>A quick cut keeps the quality. An exact one starts where you say.
    </td>
    <td width="50%" valign="top">
      <img src="pictures/music.png" alt="A song with its cover and its queue">
      <br><b>Listen to your music</b><br>A queue with covers, shuffle and repeat.
    </td>
  </tr>
  <tr>
    <td width="50%" valign="top">
      <img src="pictures/adjust.png" alt="The colours of a picture being adjusted, in the light theme">
      <br><b>Light or dark</b><br>It follows Windows, or you choose. In Spanish and English.
    </td>
    <td width="50%" valign="middle">
      <b>And private</b><br>
      Leview collects nothing and has no accounts. It connects to the internet by itself for one thing: to ask GitHub, once a
      day, if there is a new version. You can turn that off.
    </td>
  </tr>
</table>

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

1. **[Download the installer](https://github.com/CarboneSoftware/leview/releases/download/v1.0.0/Leview-1.0.0-setup.exe)** and open it.
2. If Windows shows a warning, read [what it means](#the-warning-of-windows).
3. Choose Leview to [open your files](#opening-your-files-with-leview).

It needs Windows 11 of 64 bits (x64). It is installed only for your user, so it does not ask for an administrator. Later
versions are installed from its own window.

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

So that your files open sooner, Leview starts with Windows without showing anything, and stays after you close its windows.
It uses some memory all that time. There is no icon beside the clock: to stop it, turn off **Keep Leview in the background**
in **Settings**. Leview then ends when you close its last window, and nothing of it starts with Windows.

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

Made by Servaltek.

[GPL-3.0-or-later](LICENSE). © 2026 Servaltek.

Leview includes mpv, FFmpeg, libheif and other components, each with its own licence. **Settings** has the whole list, and
[`native/SOURCES.md`](native/SOURCES.md) says where the source code of the libraries is.

`vendor/gpui_renderer_d3d11` is part of [GPUI](https://github.com/zed-industries/gpui), under the
[Apache License 2.0](vendor/gpui_renderer_d3d11/LICENSE-APACHE), with
[one change](vendor/gpui_renderer_d3d11/LEVIEW.md).
