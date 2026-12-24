# 0009 — COM activation for File Explorer, named pipe for the command line

Status: accepted
Date: 2026-12-24
Feature: 001-initial-build

## Context

Several files opened together must arrive as one request, so that songs share a queue (FR-02). File
Explorer starts a classic command once per file, and does not offer it at all above 15 files. A running
Leview must receive new files quickly (NFR-03).

## Decision

- File types are registered with `DelegateExecute` and `MultiSelectModel=Player`. File Explorer calls
  Leview through COM (`IExecuteCommand`) with the whole selection, in the running process if there is one.
- A command line hands its files to the running process through a named pipe limited to the user.
- Both end in the same function, `app::open`.

## Alternatives considered

- Classic commands plus a short wait to group files — loses files, adds delay, and stays limited to 15.
- `IDropTarget` verbs — also COM, but an older route with less control over the window that comes forward.
- DDE — obsolete.

## Consequences

- Leview must register its COM object at the very start, before GPUI.
- The `CLSID` never changes once published.
- Registration is written by `leview.exe --register`, from the same format table as the rest.
