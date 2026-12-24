# 0008 — JSON files for settings and history

Status: accepted
Date: 2026-12-24
Feature: 001-initial-build

## Context

Leview stores about a dozen settings and at most 200 video positions, only on the computer (NFR-08), and
must start with damaged settings (FR-44/AC-2).

## Decision

`settings.json` and `history.json` in `%LOCALAPPDATA%\Leview`, written by the UI process only: to a
temporary file, then renamed. Settings are read at startup and kept in memory.

## Alternatives considered

- SQLite — a library and a schema for less than 100 KB of data.
- The Windows registry — harder to inspect, test and isolate.
- `%APPDATA%`, which roams between computers — positions and paths belong to one computer.

## Consequences

- No concurrent writers, because there is one UI process (0002).
- Reading an unknown or invalid field never fails: it takes the default.
- The uninstaller removes the folder.
