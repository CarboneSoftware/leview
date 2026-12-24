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
| Images | APNG (animated), JPEG XL, JPEG 2000, camera RAW (embedded preview), PSD (flattened), TGA, DDS, EXR, HDR, QOI, PNM | Animated AVIF (first frame only) |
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
