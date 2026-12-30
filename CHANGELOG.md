# Changelog

What changes in each version of Leview, the newest one first.

## 1.0.0 — not published yet

The first version.

- Opens images, videos and music in one application, without extra codecs. The [README](README.md#formats) has the formats.
- Images: zoom, full screen, animations, information about the photo, copying and printing.
- Editing images: crop, turn, flip, straighten, brightness, contrast, saturation, drawing, text, shapes and pixelated
  areas. They are saved as a copy or over the original, and in another format or size.
- Videos: sound tracks, subtitles, speed, pictures over the timeline, frames saved as images, and long videos that go on
  where they were left. They can be trimmed, turned and left without sound.
- Music: a queue with covers, shuffle and repeat. Songs can be trimmed.
- The images and videos of a folder one after another, and files moved to the Recycle Bin.
- Light and dark themes, an accent colour, Spanish and English, the media keys of Windows, and use with the keyboard alone.
- Leview stays in the background and starts with Windows, so that files open sooner. It does from the installation. Turn it
  off in its settings, and nothing stays nor starts with Windows.
- An installer for one user, which needs no administrator, and updates from its own window.

### Known limits

- Leview has a certificate of no known publisher, so Windows warns before installing it.
- Memory, measured on a computer with an NVIDIA GeForce RTX 3060 and a 4K screen at 175 %, in a window of the size that it has
  the first time. The aim is under 100 MB for music and under 300 MB for a 1080p video:
  - A song takes 102 MB, and 123 MB in its first seconds.
  - A film of two hours takes from 249 to 273 MB, and up to 339 MB while the pictures over its timeline are on screen.
- Screen readers find the name of each control, but do not read notices and errors aloud yet, and *Fit to window* does not
  say its state.
- Teletext subtitles, which some recordings of television have, are not shown. The other subtitles of the file are, and cutting
  the video as a `.ts` keeps the teletext.
- Videos with an LCEVC enhancement layer play without it, with the detail of their base picture.
- Songs have no full screen, and copies saved as MKA are shown without the details of the song.
