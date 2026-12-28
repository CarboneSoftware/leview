# 0002 — One UI process and isolated workers

Status: accepted
Date: 2026-12-24
Feature: 001-initial-build

## Context

A malformed file must not close other windows or run code (FR-06/AC-3, NFR-09). A photo must show in
under 1 s with Leview closed and under 500 ms with it open (NFR-03). Nothing may remain after the last
window closes (NFR-07).

Measured on the development computer:

| Case | Time to first frame |
| --- | --- |
| New GPUI process | 720–790 ms, about 600 ms of it creating the graphics device |
| New window in a running GPUI process | 11–13 ms |

## Decision

- One UI process owns every window and never parses a user's file.
- Files are read by workers: the same executable with `--worker`, or FFmpeg. One image worker per media
  window, one media worker per player window, one export worker per image save.
- Printer drivers are loaded only in a print worker, one per question or job, which never reads the user's
  file. Added on 2026-12-27, chosen by the user in phase 14: a driver that crashes in the UI process would
  close every window and lose unsaved edits.
- Messages are JSON lines over inherited pipes; pixels go through shared memory.
- All workers belong to a job object that ends them with the UI process.

## Alternatives considered

- One process per window — the strongest isolation, but each window would pay the 600 ms and miss the
  500 ms target.
- Everything in one process — simplest, but one fault in a C decoder closes every window.
- One image worker for all windows — saves about 15 MB per window, but a crash would touch several files
  and needs retry logic to find the guilty one.

## Consequences

- A crash or hang in a decoder affects one file.
- A crash or hang in a printer driver affects one print. Like every worker, that one cannot start other
  programs, so a driver that opens one of its maker will fail to.
- A second launch has to hand its files to the first process. See 0009.
- Contracts between processes must be kept in `architecture.md`, section 5.3.
- A fault in our own interface code still closes every window. That code avoids `unwrap` and `unsafe`
  outside `leview-win`.
