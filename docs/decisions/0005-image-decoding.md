# 0005 — Rust image decoders, libheif for HEIC and AVIF, inside a sandbox

Status: accepted
Date: 2026-12-24
Feature: 001-initial-build

## Context

Images may come from anywhere (NFR-09), and opening one must never use the network (NFR-08). HEIC and
AVIF have no complete decoder in Rust with the coverage FR-05 needs. libheif lists 89 security advisories
in 2026.

## Decision

- Rust decoders wherever they exist: `image`, `resvg`, `rawler` (embedded preview of RAW files),
  `jxl-oxide`, `jpeg2k`, `psd`.
- libheif with libde265 and dav1d for HEIC and AVIF, built by vcpkg and linked into `leview.exe`, but
  only ever called in the image worker.
- From phase 09 the image worker runs in an AppContainer with no capabilities: no network and no access
  to files. It receives an open file handle and returns pixels and metadata.
- Colours are converted from the embedded profile to sRGB with `moxcms`.
- The worker keeps the full picture and returns the region and size the screen needs.

## Alternatives considered

- Windows Imaging Component — HEIC, AVIF and RAW depend on extensions from the store.
- Everything through FFmpeg — weak for HEIC grids, RAW, ICC profiles and metadata.
- libvips or ImageMagick — many more C libraries, and more size and risk.
- No sandbox — a flaw in a C decoder could then read the user's files.

## Consequences

- Building needs vcpkg and the Visual Studio C++ tools. `cargo xtask fetch-native` prepares vcpkg.
- libheif updates are security updates: check its releases before each release of Leview.
- RAW files show the preview made by the camera, not a new development of the sensor data.
- The interface keeps only the pixels on screen, which helps NFR-04.
- If AppContainer proves unworkable, the fallback is a restricted token at low integrity, recorded as a
  deviation.
