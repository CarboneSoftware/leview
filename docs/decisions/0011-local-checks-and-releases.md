# 0011 — Checks and releases run on the maintainer's computer

Status: accepted
Date: 2026-12-24
Feature: 001-initial-build

## Context

The user asked not to use GitHub Actions for now. Leview is distributed through GitHub Releases.

## Decision

- No workflow files. `cargo xtask check` runs every check locally: format, clippy, tests and end-to-end.
- `cargo xtask dist` builds the installer. `cargo xtask release <version>` checks that the tree is clean,
  the version matches, the tag is new and all checks pass; builds; asks `rsign` to sign; and shows what it
  will publish. It publishes with `gh release create` only after the maintainer types the version.
- `cargo xtask doctor` reports missing tools and how to install them.
- Versions are pinned (`rust-toolchain.toml`, `Cargo.lock`, `native/manifest.toml`), so a build does not
  depend on what else is installed.

## Alternatives considered

- GitHub Actions — repeatable builds on a clean machine and checks on every contribution. Set aside by
  the user.
- Another hosted service — same objection, plus another account.

## Consequences

- Contributions are not checked until the maintainer runs the checks, and running them executes the
  contributor's code. Read the change first.
- A release depends on one computer and on its signing key.
- The commands do not depend on where they run, so a hosted service could call them later. That would
  need a new record.
- Free signing by SignPath requires hosted builds, so it is not available for now.
