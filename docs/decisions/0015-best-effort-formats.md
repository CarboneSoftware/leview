# 0015 — Best-effort formats included

Status: accepted
Date: 2026-12-24
Feature: 001-initial-build

## Context

FR-05, FR-20 and FR-32 leave to the architect which best-effort formats are in, without hurting size and
speed.

## Decision

| Family | Included | Left out |
| --- | --- | --- |
| Images | APNG (animated), JPEG XL, JPEG 2000, camera RAW (embedded preview), TGA, DDS, EXR, HDR, QOI, PNM | Animated AVIF (first frame only), PSD |
| Image output | JPEG, PNG, WebP, TIFF, BMP | AVIF |
| Video | VOB, OGV; ProRes, MJPEG, Theora | — |
| Audio | APE, AC-3, DTS, AMR, MKA | — |

## Alternatives considered

- Saving as AVIF — compressing a 12-megapixel photo takes several seconds and needs another encoder.
- Playing animated AVIF — rare outside the web, and needs separate work in libheif.
- Developing RAW files from sensor data — slow, and the result differs from what the camera showed.

## Consequences

- mpv and FFmpeg already bring the video and audio formats, at no extra size.
- All included formats are registered in Windows and listed in Settings.
- A best-effort format that fails its test in phase 09 is removed from the table and reported.
- Applied on 2026-12-27: PSD left the table. The `psd` crate failed on 56 of 400 real files (16-bit
  colour, most CMYK, all 32-bit). The user decided to leave it out of version 1.0; an own reader of the
  merged picture could bring it back.
- The unusual TIFF files listed in phase 02 (CCITT 2 and 3, ZSTD, WebP, Lab, 12-bit and others) also stay
  out, by decision of the user on 2026-12-27.
