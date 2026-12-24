# 0001 — Rust with GPUI, Windows only

Status: accepted
Date: 2026-12-24
Feature: 001-initial-build

## Context

The user requires Rust (NFR-01) and GPUI. The only platform is Windows 11 x64 (NFR-02). Speed and
memory have targets (NFR-03, NFR-04), and "light" means quick to open.

## Decision

Rust 1.100.1, MSVC toolchain, with GPUI 0.3.0 from crates.io. Both are pinned to exact versions. Windows
functions are called through the `windows` crate at 0.62, the version GPUI uses, so handle types match.

## Alternatives considered

- Slint, egui, Iced, Tauri — valid in general; GPUI is a requirement.
- GPUI from the `main` branch — newer, but it changes without notice and nothing needed is only there.
- Abstractions for other systems — out of scope; they would add code with no user.

## Consequences

- Direct3D 11, DirectWrite and UI Automation support come with GPUI.
- GPUI is below 1.0: an upgrade is a planned task with the full check, never a side effect of another.
- GPUI 0.3.0 has no native video element or native child views on Windows. See 0003 and 0004.
- Its Windows text, menus and dialogs are basic. See 0007.
