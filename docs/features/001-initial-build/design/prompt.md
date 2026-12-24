# Design brief — Feature 001 Initial build

Design the user interface for feature 001 Initial build of Leview. The full requirements are in
`docs/features/001-initial-build/functional-analysis.md`; everything needed is copied below in case
you cannot read files.

## Product

Leview is a free Windows desktop application that opens images, videos and music. It replaces the
three applications Windows ships for those files, which its author finds heavier and more complex than
needed. It opens any common format, shows the file's details, and offers the basic edits people reach
for most: crop, rotate, draw, add text and shapes on images, and trim videos and songs. It is a file
opener, not a library: it indexes nothing and runs nothing in the background. The interface is
minimalist, with light and dark themes and a configurable accent colour.

## Users

| Actor | Description | Can |
| --- | --- | --- |
| User | Anyone using Leview on their own Windows account. There are no accounts, sign-in or roles | Everything in this document |

## Screens

| Screen | Purpose | Actors | Requirements |
| --- | --- | --- | --- |
| Start screen | Open or drop a file, reach settings | User | FR-01, FR-02, FR-04 |
| Default application suggestion | First-run offer to become the default | User | FR-41 |
| Image viewer | See and browse images | User | FR-03, FR-05, FR-07, FR-08, FR-09, FR-45 |
| Image editor | Apply edits to an image | User | FR-11, FR-12, FR-13, FR-14, FR-15, FR-16, FR-17 |
| Save image | Choose copy or replace, format, quality and size | User | FR-18 |
| Print | Preview and print an image | User | FR-19 |
| Video player | Play and browse videos | User | FR-03, FR-07, FR-20, FR-21, FR-22, FR-23, FR-24, FR-25, FR-26, FR-27, FR-31, FR-38, FR-45 |
| Video editor | Trim, rotate, remove sound and save | User | FR-29, FR-30 |
| Music player | Play a song and its queue | User | FR-07, FR-21, FR-22, FR-23, FR-26, FR-32, FR-33, FR-34, FR-35, FR-38, FR-45 |
| Audio editor | Trim a song and save | User | FR-37 |
| Information panel | Details of the file, inside each viewer and player | User | FR-10, FR-28, FR-36 |
| File error | Explain why a file cannot be opened | User | FR-06 |
| Settings | Change preferences | User | FR-27, FR-39, FR-40, FR-41, FR-42, FR-43, FR-44 |

## What each screen holds

- **Start screen** — invitation to open or drop a file; access to settings.
- **Default application suggestion** — offered once, can be dismissed; explains that Windows Settings
  will open and what to select there.
- **Image viewer** — previous and next (disabled at the ends of the folder); zoom from 10 % to 1600 %
  with the current percentage visible, "Fit" and "100 %"; full screen; pause for animated images; copy,
  show in folder, delete, print, save as, edit and information. Edit is disabled for animated images,
  with an explanation. Transparent areas are distinguishable from the image.
- **Image editor** — crop (free, original, 1:1, 4:3, 3:2, 16:9, with the resulting size in pixels);
  rotate 90° left and right; flip horizontally and vertically; straighten from -45° to 45° with a grid;
  freehand drawing (colour, thickness, opacity); text (font, size, colour, bold, italic); shapes
  (rectangle, ellipse, triangle, line, arrow; solid or outline; colour, opacity, outline thickness);
  brightness, contrast and saturation, each with a reset; pixelate an area, with strength. Undo, redo,
  save and leave. Placed text, shapes and strokes can be selected, moved, resized, restyled and deleted.
- **Save image** — "Save as copy" is the main action and "Replace original" the secondary one, always
  with a confirmation; when it is unavailable, the reason is stated. Name and folder; format (JPEG, PNG,
  WebP, TIFF, BMP); quality with the estimated file size for JPEG and WebP; width and height with locked
  proportion; notice that transparent areas become white in JPEG and BMP.
- **Print** — preview, printer, copies, orientation, fit to page or actual size; message when there is
  no printer.
- **Video player** — play and pause; previous and next; timeline with a time label under the pointer and
  a small picture of that moment; elapsed time and, next to it, remaining or total time, switched by
  clicking it (`4:00` and `-6:00`, or `10:00`); volume and mute; speed from 0.25x to 2x, visible when it
  is not 1x; menu of audio tracks and subtitles, with load from file and delay adjustment; full screen;
  save frame as image; show in folder, copy, delete, edit and information. Controls hide after 3 seconds
  without pointer movement. "Continue from 43:10" is offered for at least 10 seconds without blocking
  playback. At the end it offers to play again.
- **Video editor** — preview; timeline with start and end handles, and commands to set each at the
  current position; selected range and duration; play the selection; quick cut (default) or exact cut,
  with the actual start time of a quick cut stated before saving; rotate by 90° steps; remove sound; save
  as copy or replace original; progress with cancel; notice of tracks that cannot be kept and of the
  resulting format when it changes.
- **Music player** — same controls, timeline and time display as the video player, with cover, title,
  artist and album in place of the picture; neutral image and file name when there are no tags; previous,
  next, shuffle, repeat (off, one, all); queue list with the current song highlighted; notice when a song
  is skipped; show in folder, copy, delete, edit and information.
- **Audio editor** — same trim tool as the video editor, without rotation or sound removal.
- **Information panel** — opens beside the content without interrupting it and stays open when moving to
  another file. Values can be selected and copied.
  - Images: name, folder, size on disk, width and height, format, colour depth, creation and
    modification dates; when present, number of pages, date taken, camera, lens, aperture, exposure time,
    ISO, focal length, coordinates with a command to see them on a map; expandable "All metadata".
  - Videos: name, folder, size on disk, duration, container, resolution, frame rate, video codec, total
    bit rate, creation and modification dates; each audio track with codec, channels, sample rate and
    language; each subtitle track with format and language; when present, recording date, device and
    location with the map command.
  - Songs: name, folder, size on disk, duration, format, codec, bit rate, sample rate, channels, creation
    and modification dates; title, artist, album, album artist, track number, year, genre; expandable
    "All metadata".
- **File error** — file name and reason: unsupported format, damaged file, file not found or no
  permission. Previous and next still work.
- **Settings** — theme (Light, Dark, System); accent colour (presets, custom colour, "Use Windows accent
  colour"); language (Spanish, English, System); default application, with the state of each image, video
  and audio format; video history (on or off, clear); update check (on or off, check now); About, with
  version and third-party licences. Changes apply at once, without a Save button.
- **Messages over any screen** — discreet update notice; confirmation to delete, stating when it is
  permanent; confirmation to open more than ten windows; save, discard or stay; wait or cancel when
  closing during a save; save error with its reason.

## Flows

1. View a photo: File Explorer → double click → Image viewer → zoom, pan → Next → Image viewer or
   Video player. Failure: file cannot be opened → File error, with Previous and Next available.
2. Edit a photo: Image viewer → Edit → Image editor → apply tools → Save → Save image → copy created →
   Image viewer showing the copy. Replace branch: Save image → "Replace original" → confirmation →
   Image viewer. Failures: save error → message, back to Image editor with the edits kept; leaving with
   unsaved edits → save, discard or stay.
3. Convert or resize a photo: Image viewer → Save as → Save image → choose format or size → copy
   created.
4. Watch a video: File Explorer → double click → Video player, already playing → optional "Continue
   from" → timeline, subtitles, speed → end → last frame with "Play again". Failures: unsupported file →
   File error; unsupported sound → picture plays with a message.
5. Trim a video: Video player → Edit → Video editor → set start and end → preview → quick or exact cut →
   save as copy or replace → progress → Video player showing the result. Failures: cancel → Video editor,
   no file left; save error → message, original intact.
6. Listen to a folder: File Explorer → double click on a song → Music player → next songs follow →
   shuffle, repeat, queue. Failure: song cannot be played → skipped with a message.
7. Trim a song: Music player → Edit → Audio editor → set start and end → save → Music player. Failures as
   in flow 5.
8. Open several files: File Explorer → select → open → one Music player for the songs, one window per
   image or video. More than ten images and videos → confirmation first.
9. Become the default: first run → Default application suggestion, or Settings → Windows Settings → user
   selects Leview → back to Leview with updated state. Branches: dismissed → not offered again; not
   selected → state shown as not default.
10. Update: notice → accept → download → install → Leview restarts. Failures: download or verification
    fails → message, current version keeps working; unsaved edits → asks first.

## Constraints

- Platforms and devices: Windows 11 desktop windows, freely resizable, with full screen for images and
  video. Display scale from 100 % to 300 %. Mouse, touchpad and keyboard; not designed for touch or pen
  pressure.
- Windows: each file opens in its own window, and several can be open and playing at once. Several songs
  opened together share one window.
- Languages: Spanish and English. Dates, numbers and sizes follow the Windows regional format.
- Accessibility: WCAG 2.2 AA contrast for text and icons in both themes; every action reachable by
  keyboard with visible focus; tooltips show the shortcut of each control; controls have names for screen
  readers.
- Themes: light and dark for every screen. The accent colour is chosen by the user, so the design must
  stay legible with any colour, including very light and very dark ones.
- Speed: controls respond in under 100 ms, and the application must feel light. Avoid effects that are
  costly to draw.
- Visual language: none yet — propose colours, preset accent colours, typography, spacing and icons.
  Minimalist: the content takes the space, controls are few and discreet, and the three views read as one
  product. The video and music players share the same controls.

## Deliverables

- Every screen above in every state it can reach: empty, loading, error and success, plus the failure
  branch of each flow.
- Every screen in light and dark themes, and at least one viewer, one player and the settings with a very
  light and a very dark accent colour.
- The visual language as design tokens: colours for both themes, typography, spacing, radii.
- Exported HTML/CSS and one screenshot per screen, state and theme, named after the screen —
  `image-viewer-light.png`, `file-error-dark.png` — or a Figma file.
- Everything saved in `docs/features/001-initial-build/design/`, with a `README.md` that maps each file
  to its screen and requirement IDs and holds the Figma link, if there is one.

## Rules

- Design only the screens and flows listed here.
- When a screen seems to be missing or a requirement looks wrong, do not design around it: list it under
  "Open questions" in `design/README.md`.
