# 0017 — Our own build of libmpv, without zvbi and LCEVCdec

Status: accepted
Date: 2026-12-30

## Context

Leview is GPL-3.0-or-later and ships `libmpv-2.dll`. The official one of mpv 0.42.0 has two libraries whose
licences stopped the publication:

- zvbi, which reads teletext. Its `src/pdc.c` and `src/packet-830.c` name version 2 of the GPL, without a
  later one.
- LCEVCdec, for the enhancement layer of LCEVC video. Its `COPYING` says that it must not adopt the licence of
  the project that incorporates it.

mpv builds its library with `ci/build-mingw64-full.sh`, inside an image of FFmpeg-Builds that has the compilers
and the libraries of FFmpeg already built.

## Decision

We build the same version of mpv, without those two libraries.

- `native/libmpv/build.sh` is mpv's script with fixed revisions. Those of the libraries are the ones of
  `native/SOURCES.md`. windows-rs is not there, because only the C++/WinRT headers are made with it. The script
  keeps the options of mpv and FFmpeg, except for `--disable-libzvbi`, `--disable-liblcevc-dec` and those that
  leave the time of the build out of the file. The official file took the newest libarchive of its day, which its
  texts show to be a little older than ours.
- It runs in the image `ghcr.io/btbn/ffmpeg-builds/win64-gpl`, fixed by its digest in `native/libmpv/build.ps1`.
  Its libraries for Windows, in `/opt/ffbuild`, do not have zvbi, and the script removes LCEVCdec from there
  before building. The Linux of the image has its own package of zvbi, which the build does not use.
- The build fails if either library is still in `/opt/ffbuild`, if FFmpeg is configured with one, or if
  `libmpv-2.dll` has the names of their functions.
- The result is `libmpv-0.42.0-leview.1-x86_64.zip`. Its `BUILD.txt` has the image, the revisions, the
  compilers and the options. The number after `leview` goes up when we build the same version of mpv again.
- It is hosted in the pre-release `libmpv-0.42.0-leview.1` of `CarboneSoftware/leview`. The maintainer uploads
  it by hand.
- It is built on a computer and not in GitHub Actions. See 0011.

To repeat it, with Docker Desktop running (the image takes about 7 GB, and each build 1 GB more while it runs):

    powershell -ExecutionPolicy Bypass -File native/libmpv/build.ps1

It leaves the package in `target/libmpv` and says its size and SHA-256. Two whole builds gave the same file, byte
for byte, so anyone with the image can check the one that is published.

## Alternatives considered

- Another build that is already published. The recipes of shinchiro and MSYS2 use zvbi, and so do the LGPL
  builds of mpv itself. The LGPL ones of zhongfly do not, but they follow the development of mpv instead of
  0.42.0, do not fix the revisions of their libraries, and are deleted after 30 days.
- Building the compilers and every library ourselves. It would not depend on the image of others, but it is far
  more to build and to maintain.
- Keeping the official file and asking the authors of both libraries. The publication would wait for them.

## Consequences

- Teletext subtitles are not shown. The rest of the file plays.
- LCEVC video plays its base picture, without the enhancement layer: FFmpeg passes it over without LCEVCdec.
- A new version of mpv needs another build, and not only another address. See below.
- The image is not ours and could disappear. Keep a copy of it beside the releases, of about 7 GB:
  `docker save -o win64-gpl.tar 5c823295348c`. To use it, run `docker load -i win64-gpl.tar` and write the
  identifier that it says as `$image` in `build.ps1`.
- Without that copy, the image can be made again with `./makeimage.sh win64 gpl` in
  https://github.com/FFmpeg-Builds/FFmpeg-Builds, formerly `BtbN/FFmpeg-Builds`, at commit
  `162691525a439dbec17f5d01a8d241f134b7516d`. It differs from `c63bb308a1de656b425c132a8102f8fd5389afc5`,
  the one of `native/SOURCES.md`, only in leaving zvbi out of the GPL images. Its recipes fix the libraries but
  not Ubuntu, Rust or crosstool-NG, so the compilers could be others.
- Neither using a saved copy nor making the image again has been tried.

For a new version of mpv:

1. Compare its `ci/build-mingw64-full.sh` and `ci/build-common.sh` with those of the version before, and take
   the changes to `build.sh`.
2. Choose an image of that date and write its digest in `build.ps1`.
3. Write the new revisions in `build.sh`, that of MuJS in `mujs.wrap`, and all of them, with those of the image,
   in `native/SOURCES.md` and `native/libraries.toml`.
4. Build it, compare its options and decoders with those of the version before, and upload it as another
   pre-release.
