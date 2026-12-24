# 0010 — GPL-3.0-or-later, by Servaltek

Status: accepted
Date: 2026-12-24
Feature: 001-initial-build

## Context

Leview is free and public, with its source on GitHub. The user chose the full builds of mpv and FFmpeg,
which include x264 and x265 and are under the GPL.

## Decision

GPL-3.0-or-later. Copyright holder: Servaltek. The interface, README, installer and file properties state
"Made by Servaltek".

## Alternatives considered

- MIT or Apache-2.0 with LGPL builds — allowed, but without x264 and x265 the exact cut would need
  another encoder.
- Closed source — not compatible with these builds.

## Consequences

- Every dependency must be compatible with GPL-3.0. `cargo xtask licences` lists them and fails on a
  licence that is not in the allowed list.
- Each release offers the source of Leview and of the bundled GPL and LGPL components, at the exact
  versions.
- Others may publish modified versions under the same licence.
