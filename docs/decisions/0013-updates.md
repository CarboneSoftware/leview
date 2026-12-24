# 0013 — GitHub Releases with our own signature

Status: accepted
Date: 2026-12-24
Feature: 001-initial-build

## Context

Leview checks once a day, installs when the user accepts, and discards an incomplete or false update
(FR-43). There is no server and no code-signing certificate.

## Decision

- Source: the latest release of `CarboneSoftware/leview`, read from the GitHub API without an account.
- Each installer has a minisign signature. Leview embeds the public key and verifies the file and the
  version written in the signed comment, which must be higher than the current one.
- The maintainer creates the key pair with `rsign` and keeps the private key, protected by a password,
  outside the repository. The password is typed only into `rsign`.
- On accepting, windows with unsaved edits ask first. Then Leview saves its open windows, runs the
  installer silently, and reopens them, with players paused at their position.

## Alternatives considered

- Only HTTPS and a SHA-256 beside the file — whoever takes over the GitHub account could change both.
- WinSparkle or similar — a C++ library with its own windows, for a small amount of logic.
- Opening the download page — more steps than FR-43/AC-2 allows.

## Consequences

- Losing the private key means users must install by hand once. It needs a backup.
- Agents never create, read or type the key or its password. Tests use a separate key, in builds with
  the feature `e2e`.
- The first public release must already contain the final public key.
