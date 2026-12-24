# 0003 — Vendored copy of the GPUI renderer with one changed line

Status: accepted
Date: 2026-12-24
Feature: 001-initial-build

## Context

Video is drawn by another process on a child window. Windows composes GPUI's content **below** child
windows, because GPUI creates its DirectComposition target with `topmost = false`. Controls, menus and
notices must be drawn over the video (FR-21, design). GPUI 0.3.0 and its `main` branch offer no setting.

## Decision

Keep a copy of `gpui_renderer_d3d11` 0.3.0 (Apache-2.0) in `vendor/gpui_renderer_d3d11` and change one
argument in `DirectComposition::new`, file `src/directx_renderer.rs`:

```rust
// Leview: `true` puts GPUI's content above child windows, so controls cover the video.
let comp_target = unsafe { comp_device.CreateTargetForHwnd(hwnd, true) }?;
```

Applied with:

```toml
[patch.crates-io]
gpui_renderer_d3d11 = { path = "vendor/gpui_renderer_d3d11" }
```

Tested with a throwaway program: without the change the child window hides everything; with it, title
bar, video and 80 % opaque controls are composed correctly, also when the child belongs to another
process that hangs or is killed.

## Alternatives considered

- Controls in a second, transparent window over the video — two windows to keep together while moving,
  resizing and changing screens, and two entries for screen readers.
- Copying each video frame into GPUI — 4K at 60 frames per second is about 2 GB/s through memory, and
  it loses hardware presentation (NFR-06).
- A full fork of GPUI — much more to maintain for one line.

## Consequences

- `vendor/gpui_renderer_d3d11/LEVIEW.md` states the version, the change and how to apply it again.
- Every GPUI upgrade repeats the copy and the change. A pixel test fails if the change is lost.
- A setting can be proposed to GPUI; if it is accepted, this record is superseded.
