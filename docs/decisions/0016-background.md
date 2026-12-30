# 0016 — In the background until the user turns it off

Status: accepted
Date: 2026-12-30
Feature: 001-initial-build, changed after it

## Context

The first file takes longer to open than the ones after it, because Leview has to start (0002). The user asked
for a way to have it ready. Until now no process remained and nothing started with Windows (NFR-07). It was first
off by default; the user then chose that it is on from the installation.

## Decision

- A setting, *Keep Leview in the background*, on by default. Once the user turns it off, nothing stays nor
  starts with Windows, also after an update. Chosen by the user: it counts from the start of Windows, there is no icon beside the
  clock, and what stays ready is the application and one image worker, never the media player.
- That spare worker is as any other (0002): same sandbox, same job object. The next image of a window without
  a worker takes it, and it is never a spare again. Its replacement starts its process a second later, so that
  it takes nothing from the image that is opening. If it ends while it waits, another one starts after 2 s, 4 s
  and so on, up to 10 minutes; an image that comes meanwhile starts its own.
- The spare ends when the setting is turned off, when Leview leaves the background and when it ends, because
  the installer cannot replace a program that is running.
- `leview.exe --register`, which every installation runs, makes Windows start it unless the setting is off. The
  installer then starts it hidden, so that the first file is already fast. A failure to write that entry only
  goes to the trace: Leview works the same, and turning the setting off and on tries again.
- If the settings cannot be read, Leview does not stay, because the user may have turned it off. A damaged file
  has the default values, as with every other setting (FR-44).
- Windows starts it from `HKCU\Software\Microsoft\Windows\CurrentVersion\Run`, value `Leview`, with
  `leview.exe --background`. That shows nothing, and ends at once if the setting is off or if there is
  another Leview.
- With the setting on, the process stays after its last window and keeps its COM object, so that later files
  come to it. A process that the others cannot reach never stays.
- A Leview that stays has a hidden window of the class `LeviewBackground`. The installer sends it `WM_CLOSE`,
  also in silent mode: Leview leaves the background until its next start, and ends if it has no windows. The
  windows that the user sees are still asked about.
- One with a data folder of its own, or a trial of the updates, never touches the registry.

## Alternatives considered

- A scheduled task or a service — more to install and to remove, and the user does not find it in *Startup
  apps*.
- An argument with which the installer tells Leview to end — earlier versions would open it as a file.
- An icon in the notification area — the user did not want it.

- Keeping only the application ready — each image would still wait for its worker to start.
- A media worker too — the user did not want it.

## Consequences

- An image of 12 megapixels is on screen sooner. Medians of 10 runs on the development computer with
  `cargo xtask bench background`, one case after the other: 412 ms with Leview closed, 275 ms for the first
  one since Windows started Leview, and 253 ms for a later one.
- If the user turns Leview off in *Startup apps* of Windows, that is respected and not changed. Leview still
  stays after its last window.
- It uses memory all the time. Private memory in the same runs: 59 MB before any window, of which 3 MB are the
  spare worker, and 134 MB after opening and closing two images, because the application keeps what its
  windows needed. It does not grow with more images. GPUI wakes
  in each frame of the screen although there are no windows, which took 31 ms of processor in 20 s.
- The name of the window class is in `crates/leview-win` and in `installer/leview.iss`, and never changes.
- A Leview that runs from a build folder also stays after its last window. Turn the setting off to build it
  again without closing it.
