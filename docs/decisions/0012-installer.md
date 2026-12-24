# 0012 — Inno Setup, per user

Status: accepted
Date: 2026-12-24
Feature: 001-initial-build

## Context

One downloadable installer, without administrator rights, in Spanish and English, under 150 MB, that
removes everything on uninstall (NFR-05, NFR-08, NFR-10, NFR-12). Updates install silently (FR-43).

## Decision

Inno Setup 6, script `installer/leview.iss`, `PrivilegesRequired=lowest`, in
`{localappdata}\Programs\Leview`, LZMA2 compression, publisher Servaltek. It calls `leview.exe
--register` after copying and `leview.exe --unregister` before removing.

## Alternatives considered

- MSIX — needs a trusted certificate to install outside the store.
- MSI with WiX — made for managed companies; more work for a per-user program with two languages.
- NSIS — equivalent; its scripts are harder to maintain.
- Only a ZIP file — cannot register file types.

## Consequences

- The Inno Setup compiler must be installed on the computer that releases.
- Its authors ask commercial users to buy a licence, without requiring it. Servaltek decides.
- Without a code-signing certificate, Windows shows "unknown publisher" on download.
