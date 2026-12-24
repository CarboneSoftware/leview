# 0014 — End-to-end tests with UI Automation from Rust

Status: accepted
Date: 2026-12-24
Feature: 001-initial-build

## Context

Acceptance criteria are about windows, keyboard, mouse and screen-reader names in a native program.
Playwright controls web pages and does not apply.

## Decision

The crate `leview-e2e` starts the real `leview.exe` and drives it with the `uiautomation` crate. GPUI
exposes its elements to UI Automation through AccessKit. Screenshots check what the tree cannot say, such
as a picture being visible.

## Alternatives considered

- WinAppDriver with Appium — barely maintained, and adds a server and another language.
- FlaUI — good, but needs .NET.
- Only GPUI's test window — fast and used for components, but it does not cover real windows, mpv, File
  Explorer or the installer.

## Consequences

- A control without a role and a name cannot be tested, so accessibility is checked from phase 01.
- Tests use the real desktop: one at a time, with nobody using the computer.
- Each test has its own data folder and never touches the user's settings.
