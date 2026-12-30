# Builds libmpv-2.dll without zvbi and LCEVCdec, and leaves it in target/libmpv. Needs Docker Desktop, running.
# See docs/decisions/0016-own-libmpv-build.md.
#
#   powershell -ExecutionPolicy Bypass -File native/libmpv/build.ps1

$ErrorActionPreference = 'Stop'

# win64-gpl of BtbN/FFmpeg-Builds, of 7 November 2026: the compilers and the libraries of FFmpeg, already built.
$image = 'ghcr.io/btbn/ffmpeg-builds/win64-gpl@sha256:5bba0b6c56813c2be53dbe5179a58944d6ccb7c12df9b585c985f8088db57734'

$out = Join-Path $PSScriptRoot '..\..\target\libmpv'
$out = (New-Item -ItemType Directory -Force $out).FullName

# Two threads are left for the rest of the computer.
$last = [Math]::Max(0, [int](docker info --format '{{.NCPU}}') - 3)

docker run --rm --cpuset-cpus "0-$last" -e "IMAGE=$image" -v "${PSScriptRoot}:/recipe:ro" -v "${out}:/out" $image bash /recipe/build.sh
if ($LASTEXITCODE -ne 0) { throw "The build failed with code $LASTEXITCODE" }
