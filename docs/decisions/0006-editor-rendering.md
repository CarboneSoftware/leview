# 0006 — One composition function for preview and export, with Direct2D

Status: accepted
Date: 2026-12-24
Feature: 001-initial-build

## Context

Objects stay editable until saving (FR-11), text needs accents, emoji and fonts of the system (FR-14),
and what the user sees must be what is saved.

## Decision

- An edit is data: an `EditDoc` with geometry, adjustments and an ordered list of objects, all in the
  coordinates of the original picture.
- `leview-image::compose(pixels, doc, region, size)` draws it with Direct2D and DirectWrite, off screen.
  The preview calls it for the visible region; the export worker calls it for the whole image.
- The preview runs on background threads of the UI process, on pixels already decoded. Saving runs in
  an export worker, so running out of memory or a fault keeps the edits.
- Undo keeps the previous `EditDoc` values.

## Alternatives considered

- Drawing the preview with GPUI elements — faster, but text and strokes would differ from the saved file.
- Rust drawing libraries (tiny-skia with cosmic-text, or Vello) — colour emoji and matching the fonts of
  Windows need extra work.
- Changing the pixels at each step — simple, but objects could not be edited later.

## Consequences

- Preview and result are the same code. Tests compare them.
- Every tool must express its effect in `EditDoc`.
- The preview has to be produced in time: under 100 ms per change (NFR-03).
