# Design: feature 001 Initial build

User interface of Leview for feature 001: 13 screens in every state they can reach, in light and dark. Twelve states are repeated in Spanish, in light only, to check that the longer texts fit.

- **Canvas (editable):** <https://claude.ai/artifact/6a2fRVY2oW1ine5v4HUCYu>. It is private: only its owner can open it until they share it.
- **Everything on one page:** open [`index.html`](index.html) in a browser. It switches between light and dark, and each picture opens its HTML file.
- **Figma:** there is no Figma file.

| Light | Dark |
| --- | --- |
| ![Image viewer, light](screenshots/image-viewer-light.png) | ![Image viewer, dark](screenshots/image-viewer-dark.png) |
| ![Video player, light](screenshots/video-player-tracks-light.png) | ![Video player, dark](screenshots/video-player-tracks-dark.png) |
| ![Music player, light](screenshots/music-player-queue-light.png) | ![Music player, dark](screenshots/music-player-queue-dark.png) |

Contents: [Terms](#terms) · [What is in this folder](#what-is-in-this-folder) · [Visual language](#visual-language) · [Accent colour](#accent-colour) · [How the screens behave](#how-the-screens-behave) · [Checks](#checks) · [Map of files](#map-of-files) · [Open questions](#open-questions)

## Terms

| Term | Meaning here |
| --- | --- |
| Accent | The colour the user chooses. It marks the main button, what is active and how far a slider has gone |
| Artboard | One screen in one state and one theme, drawn as a frame on the canvas |
| CSS variable | A named value in a stylesheet, such as `--surface`. Changing it once changes every place that uses it |
| Contrast ratio | Difference in brightness between two colours, from 1:1 (equal) to 21:1 (black on white) |
| Design token | A design decision with a name, such as `surface` = `#F7F7F7`. Code uses the name, so light and dark share the same code |
| Stage | The area behind the image, video or cover |
| WCAG 2.2 AA | Accessibility standard required by NFR-11. It asks for 4.5:1 for text and 3:1 for icons and the edges of controls |

## What is in this folder

| Path | Content |
| --- | --- |
| `screenshots/` | One PNG per screen, state and theme |
| `html/` | The same screens as HTML, with the same names. Links between them follow the flows |
| `css/tokens.css` | Design tokens as CSS variables, for both themes |
| `css/leview.css` | Styles of the components. Its colours, fonts and radii come from the tokens |
| `tokens.json` | The same tokens for tools that do not read CSS, plus the preset accents and control sizes |
| `assets/` | Sample pictures. They were drawn with code for this design, so no third-party licence applies |
| `source/` | The generator that writes `html/`, `css/`, `tokens.json` and `index.html`. See [Changing the design](#changing-the-design) |
| `prompt.md` | The brief this design answers |

**File names.** `<screen>-<state>-<theme>`, for example `file-error-damaged-dark`. Without a state it is the main one: `file-error-dark`.

**The HTML is a drawing, not the application.** Buttons that lead to another screen are links, and sliders, menus and fields do not respond. File names, people, songs and cameras are invented.

## Visual language

The content is the only colour on screen. Everything around it is neutral grey, and one accent marks what is active.

![Colour tokens](screenshots/foundations-colour-light.png)

| Part | Decision |
| --- | --- |
| Greys | Pure neutral, with no tint, so they do not change how a photo looks |
| Typography | Segoe UI Variable, which Windows 11 includes. Times use figures of equal width, so they do not jump |
| Spacing | 2, 4, 8, 12, 16, 24, 32 and 48 px |
| Radii | 4 px for controls, 8 px for panels and dialogs, full for Play and switches |
| Active mark | A 2 px accent line under the control, plus a grey background. It does not depend on colour alone |
| Sliders | One thin rail for zoom, volume, timeline and adjustments. The trim strip is the same rail, taller |
| Focus | A 2 px ring in the text colour, so it shows with any accent |
| Effects | Flat colours and one small shadow on floating panels. No blur, see-through panels or animation |

[Typography and spacing](screenshots/foundations-type-space-light.png) · [Icons](screenshots/foundations-icons-light.png) · [Components and their states](screenshots/foundations-components-light.png)

## Accent colour

The user can choose any colour, including white, black or pale yellow. Leview keeps that colour as the fill and works out the rest from it:

| Token | How it is obtained | Where it is used |
| --- | --- | --- |
| `accent` | The user's colour, unchanged | Fill of the main button and of Play |
| `on-accent` | White if it reaches 4.5:1 on the accent, otherwise black | Text and icons on that fill |
| `accent-ui` | The accent moved darker (light theme) or lighter (dark theme) until it reaches 3:1 | Sliders, active mark, border of accent fills |
| `accent-text` | The same, until it reaches 4.5:1 | Links |
| `accent-hover`, `accent-pressed` | The accent mixed with 14 % and 24 % of black or white | Pointer over and pointer down |

![The rule applied to six colours](screenshots/foundations-accent-light.png)

- `accent-ui` and `accent-text` are measured against `stage`, `surface` and `raised`, and keep the worst case.
- The adjustment changes lightness and keeps the hue, in the OKLCH colour space (which separates lightness, amount of colour and hue as the eye sees them). `derive()` in `source/src/tokens.mjs` is a working version.
- Nine presets share one brightness, so they work in both themes without adjustment: Teal `#017F89` (default), Blue `#2872CF`, Violet `#835CCF`, Magenta `#C13E95`, Red `#D2393E`, Orange `#BA550D`, Olive `#787612`, Green `#078443` and Graphite `#727272`.
- Handles drawn over a photo or video are white with a dark edge. The accent could disappear against the picture.

## How the screens behave

**In every window**

- The title bar holds the file name and the actions. The bottom bar holds navigation on the left and view or volume on the right.
- Less frequent actions (Open, Show in folder, Print, Settings) are in the More menu. Below 640 px of width, Save as, Copy, Delete, Save frame, Speed, Shuffle and Repeat move there too, and the volume slider leaves only its button.
- Notices appear at the bottom left, above the bar. The update notice sits in the title bar instead, because FR-43 asks that it does not cover the content.
- Previous and Next are chevrons for images and track icons in the players.
- Settings opens in its own window.

**Viewers and players**

- The area behind a video is black in both themes. The bars lie over the picture, so it does not move when they hide.
- The two players share timeline, times, speed and volume. The music player adds shuffle, repeat and queue, and has no tracks or full screen.
- The speed control shows an icon at 1x and the value at any other speed.

**Editors**

- One panel on the right shows the options of the current tool. In a narrow window it moves below the image.
- The choice between quick and exact cut appears once the user has selected a range, because before that there is nothing to cut.
- Trim times show tenths of a second (`2:07.2`). Players show whole seconds.
- Save video and Save song follow Save image: "Save as copy" is the main button, and "Replace original" always asks first.

**Placeholders**

- The licences list shows `[COMPONENT 1]` and `[LICENCE NAME]` until the components are chosen.
- The grey square next to "Leview" in the default application suggestion stands for the application icon.
- `settings-windows-accent` uses violet as an example of a Windows accent.

## Checks

| Check | Result |
| --- | --- |
| Text contrast, both themes, on every surface | 4.5:1 or more |
| Edges of controls | 3:1 or more |
| 5,832 accent colours in each theme | Text on the accent 4.5:1 or more, `accent-ui` 3:1 or more, `accent-text` 4.5:1 or more |
| Cut or overflowing text in the 318 files | None. `settings-narrow` scrolls, as intended |
| Links between the HTML files | None broken |
| Requirements FR-01 to FR-45 | Each one has at least one screen in the map below |

Not checked here: screen readers, display scales other than 100 %, and real use. Those need the application.

### Changing the design

`source/` needs Node.js 20 or later, and Microsoft Edge for the screenshots. It has no packages to install.

```powershell
cd docs/features/001-initial-build/design/source
node build.mjs
node chk.mjs
node --experimental-websocket shoot.mjs
```

`build.mjs` writes the HTML, CSS, tokens and `index.html`, plus the canvas version of each screen in the temporary folder `leview-design`; `chk.mjs` checks contrast; `shoot.mjs` takes the screenshots and reports cut text. For some screens only, give part of the name: `shoot.mjs "file-error"`. The generator does not send anything to the canvas or change this README.

## Map of files

Each row stands for `screenshots/<name>-light.png`, `screenshots/<name>-dark.png` and the two HTML files with the same names.

### Start and default app

| File name | Screen | State | Requirements | Light | Dark |
| --- | --- | --- | --- | --- | --- |
| `start-screen` | Start screen | Start screen | FR-01, FR-04 | [PNG](screenshots/start-screen-light.png) · [HTML](html/start-screen-light.html) | [PNG](screenshots/start-screen-dark.png) · [HTML](html/start-screen-dark.html) |
| `start-screen-drop` | Start screen | Files held over the window | FR-01, FR-02, FR-04 | [PNG](screenshots/start-screen-drop-light.png) · [HTML](html/start-screen-drop-light.html) | [PNG](screenshots/start-screen-drop-dark.png) · [HTML](html/start-screen-drop-dark.html) |
| `start-screen-narrow` | Start screen | Narrow window | FR-04 | [PNG](screenshots/start-screen-narrow-light.png) · [HTML](html/start-screen-narrow-light.html) | [PNG](screenshots/start-screen-narrow-dark.png) · [HTML](html/start-screen-narrow-dark.html) |
| `default-application-suggestion` | Default application suggestion | Offered on first run | FR-41 | [PNG](screenshots/default-application-suggestion-light.png) · [HTML](html/default-application-suggestion-light.html) | [PNG](screenshots/default-application-suggestion-dark.png) · [HTML](html/default-application-suggestion-dark.html) |
| `default-application-suggestion-general` | Default application suggestion | When Windows can’t open Leview’s page | FR-41 | [PNG](screenshots/default-application-suggestion-general-light.png) · [HTML](html/default-application-suggestion-general-light.html) | [PNG](screenshots/default-application-suggestion-general-dark.png) · [HTML](html/default-application-suggestion-general-dark.html) |
| `default-application-suggestion-done` | Default application suggestion | Back in Leview, chosen | FR-41 | [PNG](screenshots/default-application-suggestion-done-light.png) · [HTML](html/default-application-suggestion-done-light.html) | [PNG](screenshots/default-application-suggestion-done-dark.png) · [HTML](html/default-application-suggestion-done-dark.html) |
| `default-application-suggestion-not-default` | Default application suggestion | Back in Leview, not chosen | FR-41 | [PNG](screenshots/default-application-suggestion-not-default-light.png) · [HTML](html/default-application-suggestion-not-default-light.html) | [PNG](screenshots/default-application-suggestion-not-default-dark.png) · [HTML](html/default-application-suggestion-not-default-dark.html) |

### Image viewer

| File name | Screen | State | Requirements | Light | Dark |
| --- | --- | --- | --- | --- | --- |
| `image-viewer` | Image viewer | Image viewer | FR-03, FR-05, FR-07, FR-08, FR-45 | [PNG](screenshots/image-viewer-light.png) · [HTML](html/image-viewer-light.html) | [PNG](screenshots/image-viewer-dark.png) · [HTML](html/image-viewer-dark.html) |
| `image-viewer-zoomed` | Image viewer | Zoomed and panned | FR-08 | [PNG](screenshots/image-viewer-zoomed-light.png) · [HTML](html/image-viewer-zoomed-light.html) | [PNG](screenshots/image-viewer-zoomed-dark.png) · [HTML](html/image-viewer-zoomed-dark.html) |
| `image-viewer-loading` | Image viewer | Loading | FR-05, NFR-03 | [PNG](screenshots/image-viewer-loading-light.png) · [HTML](html/image-viewer-loading-light.html) | [PNG](screenshots/image-viewer-loading-dark.png) · [HTML](html/image-viewer-loading-dark.html) |
| `image-viewer-first` | Image viewer | First file: Previous is disabled | FR-03 | [PNG](screenshots/image-viewer-first-light.png) · [HTML](html/image-viewer-first-light.html) | [PNG](screenshots/image-viewer-first-dark.png) · [HTML](html/image-viewer-first-dark.html) |
| `image-viewer-last` | Image viewer | Last file: Next is disabled | FR-03 | [PNG](screenshots/image-viewer-last-light.png) · [HTML](html/image-viewer-last-light.html) | [PNG](screenshots/image-viewer-last-dark.png) · [HTML](html/image-viewer-last-dark.html) |
| `image-viewer-transparent` | Image viewer | Transparent areas | FR-05 | [PNG](screenshots/image-viewer-transparent-light.png) · [HTML](html/image-viewer-transparent-light.html) | [PNG](screenshots/image-viewer-transparent-dark.png) · [HTML](html/image-viewer-transparent-dark.html) |
| `image-viewer-animated` | Image viewer | Animated image, small image at 100% | FR-08, FR-09 | [PNG](screenshots/image-viewer-animated-light.png) · [HTML](html/image-viewer-animated-light.html) | [PNG](screenshots/image-viewer-animated-dark.png) · [HTML](html/image-viewer-animated-dark.html) |
| `image-viewer-animated-paused` | Image viewer | Animation paused, Edit explained | FR-09 | [PNG](screenshots/image-viewer-animated-paused-light.png) · [HTML](html/image-viewer-animated-paused-light.html) | [PNG](screenshots/image-viewer-animated-paused-dark.png) · [HTML](html/image-viewer-animated-paused-dark.html) |
| `image-viewer-more` | Image viewer | More menu | FR-01, FR-07, FR-19, FR-44 | [PNG](screenshots/image-viewer-more-light.png) · [HTML](html/image-viewer-more-light.html) | [PNG](screenshots/image-viewer-more-dark.png) · [HTML](html/image-viewer-more-dark.html) |
| `image-viewer-copied` | Image viewer | Copied | FR-07 | [PNG](screenshots/image-viewer-copied-light.png) · [HTML](html/image-viewer-copied-light.html) | [PNG](screenshots/image-viewer-copied-dark.png) · [HTML](html/image-viewer-copied-dark.html) |
| `image-viewer-tooltip` | Image viewer | Tooltip and keyboard focus | FR-45, NFR-11 | [PNG](screenshots/image-viewer-tooltip-light.png) · [HTML](html/image-viewer-tooltip-light.html) | [PNG](screenshots/image-viewer-tooltip-dark.png) · [HTML](html/image-viewer-tooltip-dark.html) |
| `image-viewer-full-screen` | Image viewer | Full screen | FR-08 | [PNG](screenshots/image-viewer-full-screen-light.png) · [HTML](html/image-viewer-full-screen-light.html) | [PNG](screenshots/image-viewer-full-screen-dark.png) · [HTML](html/image-viewer-full-screen-dark.html) |
| `image-viewer-narrow` | Image viewer | Narrow window: actions move to More | FR-07, FR-08 | [PNG](screenshots/image-viewer-narrow-light.png) · [HTML](html/image-viewer-narrow-light.html) | [PNG](screenshots/image-viewer-narrow-dark.png) · [HTML](html/image-viewer-narrow-dark.html) |

### Image editor

| File name | Screen | State | Requirements | Light | Dark |
| --- | --- | --- | --- | --- | --- |
| `image-editor` | Image editor | Just opened, nothing changed | FR-11, FR-12 | [PNG](screenshots/image-editor-light.png) · [HTML](html/image-editor-light.html) | [PNG](screenshots/image-editor-dark.png) · [HTML](html/image-editor-dark.html) |
| `image-editor-crop` | Image editor | Crop to 16:9 | FR-12 | [PNG](screenshots/image-editor-crop-light.png) · [HTML](html/image-editor-crop-light.html) | [PNG](screenshots/image-editor-crop-dark.png) · [HTML](html/image-editor-crop-dark.html) |
| `image-editor-rotate` | Image editor | Rotate, flip and straighten | FR-12 | [PNG](screenshots/image-editor-rotate-light.png) · [HTML](html/image-editor-rotate-light.html) | [PNG](screenshots/image-editor-rotate-dark.png) · [HTML](html/image-editor-rotate-dark.html) |
| `image-editor-draw` | Image editor | Freehand drawing | FR-13 | [PNG](screenshots/image-editor-draw-light.png) · [HTML](html/image-editor-draw-light.html) | [PNG](screenshots/image-editor-draw-dark.png) · [HTML](html/image-editor-draw-dark.html) |
| `image-editor-text` | Image editor | Typing a text | FR-14 | [PNG](screenshots/image-editor-text-light.png) · [HTML](html/image-editor-text-light.html) | [PNG](screenshots/image-editor-text-dark.png) · [HTML](html/image-editor-text-dark.html) |
| `image-editor-shapes` | Image editor | Drawing a rectangle | FR-15 | [PNG](screenshots/image-editor-shapes-light.png) · [HTML](html/image-editor-shapes-light.html) | [PNG](screenshots/image-editor-shapes-dark.png) · [HTML](html/image-editor-shapes-dark.html) |
| `image-editor-selected` | Image editor | A placed arrow selected | FR-11, FR-15 | [PNG](screenshots/image-editor-selected-light.png) · [HTML](html/image-editor-selected-light.html) | [PNG](screenshots/image-editor-selected-dark.png) · [HTML](html/image-editor-selected-dark.html) |
| `image-editor-adjust` | Image editor | Colour adjustments | FR-16 | [PNG](screenshots/image-editor-adjust-light.png) · [HTML](html/image-editor-adjust-light.html) | [PNG](screenshots/image-editor-adjust-dark.png) · [HTML](html/image-editor-adjust-dark.html) |
| `image-editor-pixelate` | Image editor | Pixelate, zoomed in | FR-11, FR-17 | [PNG](screenshots/image-editor-pixelate-light.png) · [HTML](html/image-editor-pixelate-light.html) | [PNG](screenshots/image-editor-pixelate-dark.png) · [HTML](html/image-editor-pixelate-dark.html) |
| `image-editor-leave` | Image editor | Leaving with unsaved edits | FR-11 | [PNG](screenshots/image-editor-leave-light.png) · [HTML](html/image-editor-leave-light.html) | [PNG](screenshots/image-editor-leave-dark.png) · [HTML](html/image-editor-leave-dark.html) |
| `image-editor-save-error` | Image editor | Save failed, edits kept | FR-18 | [PNG](screenshots/image-editor-save-error-light.png) · [HTML](html/image-editor-save-error-light.html) | [PNG](screenshots/image-editor-save-error-dark.png) · [HTML](html/image-editor-save-error-dark.html) |
| `image-editor-narrow` | Image editor | Narrow window | FR-11 | [PNG](screenshots/image-editor-narrow-light.png) · [HTML](html/image-editor-narrow-light.html) | [PNG](screenshots/image-editor-narrow-dark.png) · [HTML](html/image-editor-narrow-dark.html) |

### Save and print

| File name | Screen | State | Requirements | Light | Dark |
| --- | --- | --- | --- | --- | --- |
| `save-image` | Save image | Save image | FR-18 | [PNG](screenshots/save-image-light.png) · [HTML](html/save-image-light.html) | [PNG](screenshots/save-image-dark.png) · [HTML](html/save-image-dark.html) |
| `save-image-resized` | Save image | Converted to PNG and resized | FR-18 | [PNG](screenshots/save-image-resized-light.png) · [HTML](html/save-image-resized-light.html) | [PNG](screenshots/save-image-resized-dark.png) · [HTML](html/save-image-resized-dark.html) |
| `save-image-unlocked` | Save image | Proportion unlocked | FR-18 | [PNG](screenshots/save-image-unlocked-light.png) · [HTML](html/save-image-unlocked-light.html) | [PNG](screenshots/save-image-unlocked-dark.png) · [HTML](html/save-image-unlocked-dark.html) |
| `save-image-transparency` | Save image | Transparent areas become white | FR-18 | [PNG](screenshots/save-image-transparency-light.png) · [HTML](html/save-image-transparency-light.html) | [PNG](screenshots/save-image-transparency-dark.png) · [HTML](html/save-image-transparency-dark.html) |
| `save-image-no-replace` | Save image | Replace original is unavailable | FR-11, FR-18 | [PNG](screenshots/save-image-no-replace-light.png) · [HTML](html/save-image-no-replace-light.html) | [PNG](screenshots/save-image-no-replace-dark.png) · [HTML](html/save-image-no-replace-dark.html) |
| `save-image-invalid-name` | Save image | Name not allowed | FR-18 | [PNG](screenshots/save-image-invalid-name-light.png) · [HTML](html/save-image-invalid-name-light.html) | [PNG](screenshots/save-image-invalid-name-dark.png) · [HTML](html/save-image-invalid-name-dark.html) |
| `save-image-name-exists` | Save image | A file with that name exists | FR-18 | [PNG](screenshots/save-image-name-exists-light.png) · [HTML](html/save-image-name-exists-light.html) | [PNG](screenshots/save-image-name-exists-dark.png) · [HTML](html/save-image-name-exists-dark.html) |
| `save-image-replace` | Save image | Confirm replacing the original | FR-18 | [PNG](screenshots/save-image-replace-light.png) · [HTML](html/save-image-replace-light.html) | [PNG](screenshots/save-image-replace-dark.png) · [HTML](html/save-image-replace-dark.html) |
| `save-image-saving` | Save image | Saving | FR-18 | [PNG](screenshots/save-image-saving-light.png) · [HTML](html/save-image-saving-light.html) | [PNG](screenshots/save-image-saving-dark.png) · [HTML](html/save-image-saving-dark.html) |
| `save-image-saved` | Save image | Copy saved, viewer shows it | FR-18 | [PNG](screenshots/save-image-saved-light.png) · [HTML](html/save-image-saved-light.html) | [PNG](screenshots/save-image-saved-dark.png) · [HTML](html/save-image-saved-dark.html) |
| `print` | Print | Print, fit to page | FR-19 | [PNG](screenshots/print-light.png) · [HTML](html/print-light.html) | [PNG](screenshots/print-dark.png) · [HTML](html/print-dark.html) |
| `print-actual-size` | Print | Print, actual size | FR-19 | [PNG](screenshots/print-actual-size-light.png) · [HTML](html/print-actual-size-light.html) | [PNG](screenshots/print-actual-size-dark.png) · [HTML](html/print-actual-size-dark.html) |
| `print-no-printer` | Print | No printer | FR-19 | [PNG](screenshots/print-no-printer-light.png) · [HTML](html/print-no-printer-light.html) | [PNG](screenshots/print-no-printer-dark.png) · [HTML](html/print-no-printer-dark.html) |
| `print-sent` | Print | Sent to the printer | FR-19 | [PNG](screenshots/print-sent-light.png) · [HTML](html/print-sent-light.html) | [PNG](screenshots/print-sent-dark.png) · [HTML](html/print-sent-dark.html) |

### Video player

| File name | Screen | State | Requirements | Light | Dark |
| --- | --- | --- | --- | --- | --- |
| `video-player` | Video player | Video player, playing | FR-21, FR-22, FR-23, FR-38, FR-45 | [PNG](screenshots/video-player-light.png) · [HTML](html/video-player-light.html) | [PNG](screenshots/video-player-dark.png) · [HTML](html/video-player-dark.html) |
| `video-player-controls-hidden` | Video player | Controls hidden after 3 seconds | FR-21 | [PNG](screenshots/video-player-controls-hidden-light.png) · [HTML](html/video-player-controls-hidden-light.html) | [PNG](screenshots/video-player-controls-hidden-dark.png) · [HTML](html/video-player-controls-hidden-dark.html) |
| `video-player-paused` | Video player | Paused | FR-21 | [PNG](screenshots/video-player-paused-light.png) · [HTML](html/video-player-paused-light.html) | [PNG](screenshots/video-player-paused-dark.png) · [HTML](html/video-player-paused-dark.html) |
| `video-player-loading` | Video player | Loading | FR-20, NFR-03 | [PNG](screenshots/video-player-loading-light.png) · [HTML](html/video-player-loading-light.html) | [PNG](screenshots/video-player-loading-dark.png) · [HTML](html/video-player-loading-dark.html) |
| `video-player-timeline-preview` | Video player | Pointer over the timeline | FR-22, FR-24 | [PNG](screenshots/video-player-timeline-preview-light.png) · [HTML](html/video-player-timeline-preview-light.html) | [PNG](screenshots/video-player-timeline-preview-dark.png) · [HTML](html/video-player-timeline-preview-dark.html) |
| `video-player-timeline-pending` | Video player | Preview picture not ready yet | FR-24 | [PNG](screenshots/video-player-timeline-pending-light.png) · [HTML](html/video-player-timeline-pending-light.html) | [PNG](screenshots/video-player-timeline-pending-dark.png) · [HTML](html/video-player-timeline-pending-dark.html) |
| `video-player-total-time` | Video player | Total time instead of remaining | FR-23 | [PNG](screenshots/video-player-total-time-light.png) · [HTML](html/video-player-total-time-light.html) | [PNG](screenshots/video-player-total-time-dark.png) · [HTML](html/video-player-total-time-dark.html) |
| `video-player-continue` | Video player | Offer to continue, first file | FR-03, FR-27 | [PNG](screenshots/video-player-continue-light.png) · [HTML](html/video-player-continue-light.html) | [PNG](screenshots/video-player-continue-dark.png) · [HTML](html/video-player-continue-dark.html) |
| `video-player-tracks` | Video player | Audio tracks, subtitles and delay | FR-25 | [PNG](screenshots/video-player-tracks-light.png) · [HTML](html/video-player-tracks-light.html) | [PNG](screenshots/video-player-tracks-dark.png) · [HTML](html/video-player-tracks-dark.html) |
| `video-player-speed` | Video player | Speed menu, 1.5x active | FR-26 | [PNG](screenshots/video-player-speed-light.png) · [HTML](html/video-player-speed-light.html) | [PNG](screenshots/video-player-speed-dark.png) · [HTML](html/video-player-speed-dark.html) |
| `video-player-speed-active` | Video player | Speed shown when it isn’t 1x | FR-26 | [PNG](screenshots/video-player-speed-active-light.png) · [HTML](html/video-player-speed-active-light.html) | [PNG](screenshots/video-player-speed-active-dark.png) · [HTML](html/video-player-speed-active-dark.html) |
| `video-player-muted` | Video player | Muted | FR-21 | [PNG](screenshots/video-player-muted-light.png) · [HTML](html/video-player-muted-light.html) | [PNG](screenshots/video-player-muted-dark.png) · [HTML](html/video-player-muted-dark.html) |
| `video-player-ended` | Video player | End of the video | FR-21 | [PNG](screenshots/video-player-ended-light.png) · [HTML](html/video-player-ended-light.html) | [PNG](screenshots/video-player-ended-dark.png) · [HTML](html/video-player-ended-dark.html) |
| `video-player-sound-unsupported` | Video player | Sound not supported | FR-20 | [PNG](screenshots/video-player-sound-unsupported-light.png) · [HTML](html/video-player-sound-unsupported-light.html) | [PNG](screenshots/video-player-sound-unsupported-dark.png) · [HTML](html/video-player-sound-unsupported-dark.html) |
| `video-player-damaged` | Video player | Playback stopped at damaged part | FR-06 | [PNG](screenshots/video-player-damaged-light.png) · [HTML](html/video-player-damaged-light.html) | [PNG](screenshots/video-player-damaged-dark.png) · [HTML](html/video-player-damaged-dark.html) |
| `video-player-frame-saved` | Video player | Frame saved as image | FR-31 | [PNG](screenshots/video-player-frame-saved-light.png) · [HTML](html/video-player-frame-saved-light.html) | [PNG](screenshots/video-player-frame-saved-dark.png) · [HTML](html/video-player-frame-saved-dark.html) |
| `video-player-more` | Video player | More menu | FR-01, FR-07, FR-44 | [PNG](screenshots/video-player-more-light.png) · [HTML](html/video-player-more-light.html) | [PNG](screenshots/video-player-more-dark.png) · [HTML](html/video-player-more-dark.html) |
| `video-player-full-screen` | Video player | Full screen with controls | FR-21 | [PNG](screenshots/video-player-full-screen-light.png) · [HTML](html/video-player-full-screen-light.html) | [PNG](screenshots/video-player-full-screen-dark.png) · [HTML](html/video-player-full-screen-dark.html) |
| `video-player-narrow` | Video player | Narrow window: actions move to More | FR-07, FR-21, FR-26 | [PNG](screenshots/video-player-narrow-light.png) · [HTML](html/video-player-narrow-light.html) | [PNG](screenshots/video-player-narrow-dark.png) · [HTML](html/video-player-narrow-dark.html) |

### Video editor

| File name | Screen | State | Requirements | Light | Dark |
| --- | --- | --- | --- | --- | --- |
| `video-editor` | Video editor | Just opened, whole file selected | FR-29 | [PNG](screenshots/video-editor-light.png) · [HTML](html/video-editor-light.html) | [PNG](screenshots/video-editor-dark.png) · [HTML](html/video-editor-dark.html) |
| `video-editor-trim` | Video editor | Range chosen, quick cut | FR-29 | [PNG](screenshots/video-editor-trim-light.png) · [HTML](html/video-editor-trim-light.html) | [PNG](screenshots/video-editor-trim-dark.png) · [HTML](html/video-editor-trim-dark.html) |
| `video-editor-exact` | Video editor | Exact cut | FR-29 | [PNG](screenshots/video-editor-exact-light.png) · [HTML](html/video-editor-exact-light.html) | [PNG](screenshots/video-editor-exact-dark.png) · [HTML](html/video-editor-exact-dark.html) |
| `video-editor-play-selection` | Video editor | Playing the selection | FR-29 | [PNG](screenshots/video-editor-play-selection-light.png) · [HTML](html/video-editor-play-selection-light.html) | [PNG](screenshots/video-editor-play-selection-dark.png) · [HTML](html/video-editor-play-selection-dark.html) |
| `video-editor-rotated-no-sound` | Video editor | Rotated 90° and sound removed | FR-30 | [PNG](screenshots/video-editor-rotated-no-sound-light.png) · [HTML](html/video-editor-rotated-no-sound-light.html) | [PNG](screenshots/video-editor-rotated-no-sound-dark.png) · [HTML](html/video-editor-rotated-no-sound-dark.html) |
| `video-editor-save` | Video editor | Save video | FR-29 | [PNG](screenshots/video-editor-save-light.png) · [HTML](html/video-editor-save-light.html) | [PNG](screenshots/video-editor-save-dark.png) · [HTML](html/video-editor-save-dark.html) |
| `video-editor-save-notices` | Video editor | Tracks lost and format changed | FR-29 | [PNG](screenshots/video-editor-save-notices-light.png) · [HTML](html/video-editor-save-notices-light.html) | [PNG](screenshots/video-editor-save-notices-dark.png) · [HTML](html/video-editor-save-notices-dark.html) |
| `video-editor-replace` | Video editor | Confirm replacing the original | FR-29 | [PNG](screenshots/video-editor-replace-light.png) · [HTML](html/video-editor-replace-light.html) | [PNG](screenshots/video-editor-replace-dark.png) · [HTML](html/video-editor-replace-dark.html) |
| `video-editor-saving` | Video editor | Saving, with cancel | FR-29 | [PNG](screenshots/video-editor-saving-light.png) · [HTML](html/video-editor-saving-light.html) | [PNG](screenshots/video-editor-saving-dark.png) · [HTML](html/video-editor-saving-dark.html) |
| `video-editor-cancelled` | Video editor | Save cancelled | FR-29 | [PNG](screenshots/video-editor-cancelled-light.png) · [HTML](html/video-editor-cancelled-light.html) | [PNG](screenshots/video-editor-cancelled-dark.png) · [HTML](html/video-editor-cancelled-dark.html) |
| `video-editor-save-error` | Video editor | Save failed | FR-29 | [PNG](screenshots/video-editor-save-error-light.png) · [HTML](html/video-editor-save-error-light.html) | [PNG](screenshots/video-editor-save-error-dark.png) · [HTML](html/video-editor-save-error-dark.html) |
| `video-editor-close-while-saving` | Video editor | Closing during a save | FR-29, BR-08 | [PNG](screenshots/video-editor-close-while-saving-light.png) · [HTML](html/video-editor-close-while-saving-light.html) | [PNG](screenshots/video-editor-close-while-saving-dark.png) · [HTML](html/video-editor-close-while-saving-dark.html) |
| `video-editor-leave` | Video editor | Leaving with unsaved changes | FR-29, BR-08 | [PNG](screenshots/video-editor-leave-light.png) · [HTML](html/video-editor-leave-light.html) | [PNG](screenshots/video-editor-leave-dark.png) · [HTML](html/video-editor-leave-dark.html) |
| `video-editor-saved` | Video editor | Player shows the copy | FR-29 | [PNG](screenshots/video-editor-saved-light.png) · [HTML](html/video-editor-saved-light.html) | [PNG](screenshots/video-editor-saved-dark.png) · [HTML](html/video-editor-saved-dark.html) |
| `video-editor-narrow` | Video editor | Narrow window | FR-29 | [PNG](screenshots/video-editor-narrow-light.png) · [HTML](html/video-editor-narrow-light.html) | [PNG](screenshots/video-editor-narrow-dark.png) · [HTML](html/video-editor-narrow-dark.html) |

### Music player

| File name | Screen | State | Requirements | Light | Dark |
| --- | --- | --- | --- | --- | --- |
| `music-player` | Music player | Music player, playing | FR-21, FR-22, FR-23, FR-33, FR-34, FR-38, FR-45 | [PNG](screenshots/music-player-light.png) · [HTML](html/music-player-light.html) | [PNG](screenshots/music-player-dark.png) · [HTML](html/music-player-dark.html) |
| `music-player-paused` | Music player | Paused | FR-21 | [PNG](screenshots/music-player-paused-light.png) · [HTML](html/music-player-paused-light.html) | [PNG](screenshots/music-player-paused-dark.png) · [HTML](html/music-player-paused-dark.html) |
| `music-player-loading` | Music player | Loading | FR-32, NFR-03 | [PNG](screenshots/music-player-loading-light.png) · [HTML](html/music-player-loading-light.html) | [PNG](screenshots/music-player-loading-dark.png) · [HTML](html/music-player-loading-dark.html) |
| `music-player-no-tags` | Music player | No tags or cover | FR-33 | [PNG](screenshots/music-player-no-tags-light.png) · [HTML](html/music-player-no-tags-light.html) | [PNG](screenshots/music-player-no-tags-dark.png) · [HTML](html/music-player-no-tags-dark.html) |
| `music-player-queue` | Music player | Queue open, repeat all | FR-34, FR-35 | [PNG](screenshots/music-player-queue-light.png) · [HTML](html/music-player-queue-light.html) | [PNG](screenshots/music-player-queue-dark.png) · [HTML](html/music-player-queue-dark.html) |
| `music-player-shuffle-repeat` | Music player | Shuffle on, repeating one song | FR-34 | [PNG](screenshots/music-player-shuffle-repeat-light.png) · [HTML](html/music-player-shuffle-repeat-light.html) | [PNG](screenshots/music-player-shuffle-repeat-dark.png) · [HTML](html/music-player-shuffle-repeat-dark.html) |
| `music-player-skipped` | Music player | A song was skipped | FR-34 | [PNG](screenshots/music-player-skipped-light.png) · [HTML](html/music-player-skipped-light.html) | [PNG](screenshots/music-player-skipped-dark.png) · [HTML](html/music-player-skipped-dark.html) |
| `music-player-ended` | Music player | Queue finished, repeat off | FR-34 | [PNG](screenshots/music-player-ended-light.png) · [HTML](html/music-player-ended-light.html) | [PNG](screenshots/music-player-ended-dark.png) · [HTML](html/music-player-ended-dark.html) |
| `music-player-total-time` | Music player | Total time instead of remaining | FR-23 | [PNG](screenshots/music-player-total-time-light.png) · [HTML](html/music-player-total-time-light.html) | [PNG](screenshots/music-player-total-time-dark.png) · [HTML](html/music-player-total-time-dark.html) |
| `music-player-speed` | Music player | Speed menu, 1.5x active | FR-26 | [PNG](screenshots/music-player-speed-light.png) · [HTML](html/music-player-speed-light.html) | [PNG](screenshots/music-player-speed-dark.png) · [HTML](html/music-player-speed-dark.html) |
| `music-player-muted` | Music player | Muted | FR-21 | [PNG](screenshots/music-player-muted-light.png) · [HTML](html/music-player-muted-light.html) | [PNG](screenshots/music-player-muted-dark.png) · [HTML](html/music-player-muted-dark.html) |
| `music-player-more` | Music player | More menu | FR-01, FR-07, FR-44 | [PNG](screenshots/music-player-more-light.png) · [HTML](html/music-player-more-light.html) | [PNG](screenshots/music-player-more-dark.png) · [HTML](html/music-player-more-dark.html) |
| `music-player-narrow` | Music player | Narrow window: actions move to More | FR-07, FR-26, FR-33, FR-34 | [PNG](screenshots/music-player-narrow-light.png) · [HTML](html/music-player-narrow-light.html) | [PNG](screenshots/music-player-narrow-dark.png) · [HTML](html/music-player-narrow-dark.html) |

### Audio editor

| File name | Screen | State | Requirements | Light | Dark |
| --- | --- | --- | --- | --- | --- |
| `audio-editor` | Audio editor | Just opened, whole file selected | FR-37 | [PNG](screenshots/audio-editor-light.png) · [HTML](html/audio-editor-light.html) | [PNG](screenshots/audio-editor-dark.png) · [HTML](html/audio-editor-dark.html) |
| `audio-editor-trim` | Audio editor | Range chosen, quick cut | FR-37 | [PNG](screenshots/audio-editor-trim-light.png) · [HTML](html/audio-editor-trim-light.html) | [PNG](screenshots/audio-editor-trim-dark.png) · [HTML](html/audio-editor-trim-dark.html) |
| `audio-editor-exact` | Audio editor | Exact cut | FR-37 | [PNG](screenshots/audio-editor-exact-light.png) · [HTML](html/audio-editor-exact-light.html) | [PNG](screenshots/audio-editor-exact-dark.png) · [HTML](html/audio-editor-exact-dark.html) |
| `audio-editor-play-selection` | Audio editor | Playing the selection | FR-37 | [PNG](screenshots/audio-editor-play-selection-light.png) · [HTML](html/audio-editor-play-selection-light.html) | [PNG](screenshots/audio-editor-play-selection-dark.png) · [HTML](html/audio-editor-play-selection-dark.html) |
| `audio-editor-save` | Audio editor | Save song | FR-37 | [PNG](screenshots/audio-editor-save-light.png) · [HTML](html/audio-editor-save-light.html) | [PNG](screenshots/audio-editor-save-dark.png) · [HTML](html/audio-editor-save-dark.html) |
| `audio-editor-replace` | Audio editor | Confirm replacing the original | FR-37 | [PNG](screenshots/audio-editor-replace-light.png) · [HTML](html/audio-editor-replace-light.html) | [PNG](screenshots/audio-editor-replace-dark.png) · [HTML](html/audio-editor-replace-dark.html) |
| `audio-editor-saving` | Audio editor | Saving, with cancel | FR-37 | [PNG](screenshots/audio-editor-saving-light.png) · [HTML](html/audio-editor-saving-light.html) | [PNG](screenshots/audio-editor-saving-dark.png) · [HTML](html/audio-editor-saving-dark.html) |
| `audio-editor-cancelled` | Audio editor | Save cancelled | FR-37 | [PNG](screenshots/audio-editor-cancelled-light.png) · [HTML](html/audio-editor-cancelled-light.html) | [PNG](screenshots/audio-editor-cancelled-dark.png) · [HTML](html/audio-editor-cancelled-dark.html) |
| `audio-editor-save-error` | Audio editor | Save failed | FR-37 | [PNG](screenshots/audio-editor-save-error-light.png) · [HTML](html/audio-editor-save-error-light.html) | [PNG](screenshots/audio-editor-save-error-dark.png) · [HTML](html/audio-editor-save-error-dark.html) |
| `audio-editor-close-while-saving` | Audio editor | Closing during a save | FR-37, BR-08 | [PNG](screenshots/audio-editor-close-while-saving-light.png) · [HTML](html/audio-editor-close-while-saving-light.html) | [PNG](screenshots/audio-editor-close-while-saving-dark.png) · [HTML](html/audio-editor-close-while-saving-dark.html) |
| `audio-editor-leave` | Audio editor | Leaving with unsaved changes | FR-37, BR-08 | [PNG](screenshots/audio-editor-leave-light.png) · [HTML](html/audio-editor-leave-light.html) | [PNG](screenshots/audio-editor-leave-dark.png) · [HTML](html/audio-editor-leave-dark.html) |
| `audio-editor-saved` | Audio editor | Player plays the copy | FR-37 | [PNG](screenshots/audio-editor-saved-light.png) · [HTML](html/audio-editor-saved-light.html) | [PNG](screenshots/audio-editor-saved-dark.png) · [HTML](html/audio-editor-saved-dark.html) |

### Information and errors

| File name | Screen | State | Requirements | Light | Dark |
| --- | --- | --- | --- | --- | --- |
| `information-panel-image` | Information panel | Photo with capture data and location | FR-10 | [PNG](screenshots/information-panel-image-light.png) · [HTML](html/information-panel-image-light.html) | [PNG](screenshots/information-panel-image-dark.png) · [HTML](html/information-panel-image-dark.html) |
| `information-panel-image-selected` | Information panel | A value selected to copy | FR-10 | [PNG](screenshots/information-panel-image-selected-light.png) · [HTML](html/information-panel-image-selected-light.html) | [PNG](screenshots/information-panel-image-selected-dark.png) · [HTML](html/information-panel-image-selected-dark.html) |
| `information-panel-all-metadata` | Information panel | All metadata expanded | FR-10 | [PNG](screenshots/information-panel-all-metadata-light.png) · [HTML](html/information-panel-all-metadata-light.html) | [PNG](screenshots/information-panel-all-metadata-dark.png) · [HTML](html/information-panel-all-metadata-dark.html) |
| `information-panel-image-basic` | Information panel | Image without capture data | FR-10 | [PNG](screenshots/information-panel-image-basic-light.png) · [HTML](html/information-panel-image-basic-light.html) | [PNG](screenshots/information-panel-image-basic-dark.png) · [HTML](html/information-panel-image-basic-dark.html) |
| `information-panel-image-pages` | Information panel | TIFF with several pages | FR-05, FR-10 | [PNG](screenshots/information-panel-image-pages-light.png) · [HTML](html/information-panel-image-pages-light.html) | [PNG](screenshots/information-panel-image-pages-dark.png) · [HTML](html/information-panel-image-pages-dark.html) |
| `information-panel-video` | Information panel | Video with audio and subtitle tracks | FR-28 | [PNG](screenshots/information-panel-video-light.png) · [HTML](html/information-panel-video-light.html) | [PNG](screenshots/information-panel-video-dark.png) · [HTML](html/information-panel-video-dark.html) |
| `information-panel-video-location` | Information panel | Phone video with device and location | FR-28 | [PNG](screenshots/information-panel-video-location-light.png) · [HTML](html/information-panel-video-location-light.html) | [PNG](screenshots/information-panel-video-location-dark.png) · [HTML](html/information-panel-video-location-dark.html) |
| `information-panel-song` | Information panel | Song with tags | FR-36 | [PNG](screenshots/information-panel-song-light.png) · [HTML](html/information-panel-song-light.html) | [PNG](screenshots/information-panel-song-dark.png) · [HTML](html/information-panel-song-dark.html) |
| `information-panel-song-no-tags` | Information panel | Song without tags | FR-36 | [PNG](screenshots/information-panel-song-no-tags-light.png) · [HTML](html/information-panel-song-no-tags-light.html) | [PNG](screenshots/information-panel-song-no-tags-dark.png) · [HTML](html/information-panel-song-no-tags-dark.html) |
| `file-error` | File error | Unsupported format | FR-03, FR-06 | [PNG](screenshots/file-error-light.png) · [HTML](html/file-error-light.html) | [PNG](screenshots/file-error-dark.png) · [HTML](html/file-error-dark.html) |
| `file-error-damaged` | File error | Damaged file | FR-06 | [PNG](screenshots/file-error-damaged-light.png) · [HTML](html/file-error-damaged-light.html) | [PNG](screenshots/file-error-damaged-dark.png) · [HTML](html/file-error-damaged-dark.html) |
| `file-error-not-found` | File error | File not found | FR-06 | [PNG](screenshots/file-error-not-found-light.png) · [HTML](html/file-error-not-found-light.html) | [PNG](screenshots/file-error-not-found-dark.png) · [HTML](html/file-error-not-found-dark.html) |
| `file-error-no-permission` | File error | No permission, nothing else in the folder | FR-03, FR-06 | [PNG](screenshots/file-error-no-permission-light.png) · [HTML](html/file-error-no-permission-light.html) | [PNG](screenshots/file-error-no-permission-dark.png) · [HTML](html/file-error-no-permission-dark.html) |

### Settings

| File name | Screen | State | Requirements | Light | Dark |
| --- | --- | --- | --- | --- | --- |
| `settings` | Settings | Settings | FR-27, FR-39, FR-40, FR-41, FR-42, FR-43, FR-44 | [PNG](screenshots/settings-light.png) · [HTML](html/settings-light.html) | [PNG](screenshots/settings-dark.png) · [HTML](html/settings-dark.html) |
| `settings-custom-colour` | Settings | Choosing a custom accent | FR-40 | [PNG](screenshots/settings-custom-colour-light.png) · [HTML](html/settings-custom-colour-light.html) | [PNG](screenshots/settings-custom-colour-dark.png) · [HTML](html/settings-custom-colour-dark.html) |
| `settings-windows-accent` | Settings | Using the Windows accent, default not set | FR-40, FR-41 | [PNG](screenshots/settings-windows-accent-light.png) · [HTML](html/settings-windows-accent-light.html) | [PNG](screenshots/settings-windows-accent-dark.png) · [HTML](html/settings-windows-accent-dark.html) |
| `settings-default-everything` | Settings | Default for everything, history cleared, up to date | FR-27, FR-41, FR-43 | [PNG](screenshots/settings-default-everything-light.png) · [HTML](html/settings-default-everything-light.html) | [PNG](screenshots/settings-default-everything-dark.png) · [HTML](html/settings-default-everything-dark.html) |
| `settings-checking` | Settings | Checking for updates | FR-43 | [PNG](screenshots/settings-checking-light.png) · [HTML](html/settings-checking-light.html) | [PNG](screenshots/settings-checking-dark.png) · [HTML](html/settings-checking-dark.html) |
| `settings-update-available` | Settings | Update available | FR-43 | [PNG](screenshots/settings-update-available-light.png) · [HTML](html/settings-update-available-light.html) | [PNG](screenshots/settings-update-available-dark.png) · [HTML](html/settings-update-available-dark.html) |
| `settings-check-failed` | Settings | Check failed | FR-43 | [PNG](screenshots/settings-check-failed-light.png) · [HTML](html/settings-check-failed-light.html) | [PNG](screenshots/settings-check-failed-dark.png) · [HTML](html/settings-check-failed-dark.html) |
| `settings-history-and-check-off` | Settings | History and update check off | FR-27, FR-43 | [PNG](screenshots/settings-history-and-check-off-light.png) · [HTML](html/settings-history-and-check-off-light.html) | [PNG](screenshots/settings-history-and-check-off-dark.png) · [HTML](html/settings-history-and-check-off-dark.html) |
| `settings-licences` | Settings | Third-party licences | FR-44, NFR-12 | [PNG](screenshots/settings-licences-light.png) · [HTML](html/settings-licences-light.html) | [PNG](screenshots/settings-licences-dark.png) · [HTML](html/settings-licences-dark.html) |
| `settings-narrow` | Settings | Narrow window, scrolls | FR-44 | [PNG](screenshots/settings-narrow-light.png) · [HTML](html/settings-narrow-light.html) | [PNG](screenshots/settings-narrow-dark.png) · [HTML](html/settings-narrow-dark.html) |

### Messages

| File name | Screen | State | Requirements | Light | Dark |
| --- | --- | --- | --- | --- | --- |
| `message-update` | Messages | Update notice over an image | FR-43 | [PNG](screenshots/message-update-light.png) · [HTML](html/message-update-light.html) | [PNG](screenshots/message-update-dark.png) · [HTML](html/message-update-dark.html) |
| `message-update-video` | Messages | Update notice over a playing video | FR-43 | [PNG](screenshots/message-update-video-light.png) · [HTML](html/message-update-video-light.html) | [PNG](screenshots/message-update-video-dark.png) · [HTML](html/message-update-video-dark.html) |
| `message-update-downloading` | Messages | Downloading the update | FR-43 | [PNG](screenshots/message-update-downloading-light.png) · [HTML](html/message-update-downloading-light.html) | [PNG](screenshots/message-update-downloading-dark.png) · [HTML](html/message-update-downloading-dark.html) |
| `message-update-failed` | Messages | Download failed | FR-43 | [PNG](screenshots/message-update-failed-light.png) · [HTML](html/message-update-failed-light.html) | [PNG](screenshots/message-update-failed-dark.png) · [HTML](html/message-update-failed-dark.html) |
| `message-update-discarded` | Messages | Update not authentic or incomplete | FR-43 | [PNG](screenshots/message-update-discarded-light.png) · [HTML](html/message-update-discarded-light.html) | [PNG](screenshots/message-update-discarded-dark.png) · [HTML](html/message-update-discarded-dark.html) |
| `message-update-unsaved` | Messages | Updating with unsaved edits | FR-43 | [PNG](screenshots/message-update-unsaved-light.png) · [HTML](html/message-update-unsaved-light.html) | [PNG](screenshots/message-update-unsaved-dark.png) · [HTML](html/message-update-unsaved-dark.html) |
| `message-delete` | Messages | Delete | FR-07 | [PNG](screenshots/message-delete-light.png) · [HTML](html/message-delete-light.html) | [PNG](screenshots/message-delete-dark.png) · [HTML](html/message-delete-dark.html) |
| `message-delete-permanent` | Messages | Delete without Recycle Bin | FR-07 | [PNG](screenshots/message-delete-permanent-light.png) · [HTML](html/message-delete-permanent-light.html) | [PNG](screenshots/message-delete-permanent-dark.png) · [HTML](html/message-delete-permanent-dark.html) |
| `message-deleted` | Messages | Deleted, next file shown | FR-07 | [PNG](screenshots/message-deleted-light.png) · [HTML](html/message-deleted-light.html) | [PNG](screenshots/message-deleted-dark.png) · [HTML](html/message-deleted-dark.html) |
| `message-open-many` | Messages | Opening more than ten windows | FR-02 | [PNG](screenshots/message-open-many-light.png) · [HTML](html/message-open-many-light.html) | [PNG](screenshots/message-open-many-dark.png) · [HTML](html/message-open-many-dark.html) |

### Accent extremes

| File name | Screen | State | Requirements | Light | Dark |
| --- | --- | --- | --- | --- | --- |
| `image-viewer-accent-very-light` | Image viewer | Image viewer, very light accent | FR-40, NFR-11 | [PNG](screenshots/image-viewer-accent-very-light-light.png) · [HTML](html/image-viewer-accent-very-light-light.html) | [PNG](screenshots/image-viewer-accent-very-light-dark.png) · [HTML](html/image-viewer-accent-very-light-dark.html) |
| `video-player-accent-very-light` | Video player | Video player, very light accent | FR-40, NFR-11 | [PNG](screenshots/video-player-accent-very-light-light.png) · [HTML](html/video-player-accent-very-light-light.html) | [PNG](screenshots/video-player-accent-very-light-dark.png) · [HTML](html/video-player-accent-very-light-dark.html) |
| `music-player-accent-very-light` | Music player | Music player, very light accent | FR-40, NFR-11 | [PNG](screenshots/music-player-accent-very-light-light.png) · [HTML](html/music-player-accent-very-light-light.html) | [PNG](screenshots/music-player-accent-very-light-dark.png) · [HTML](html/music-player-accent-very-light-dark.html) |
| `video-editor-accent-very-light` | Video editor | Video editor, very light accent | FR-40, NFR-11 | [PNG](screenshots/video-editor-accent-very-light-light.png) · [HTML](html/video-editor-accent-very-light-light.html) | [PNG](screenshots/video-editor-accent-very-light-dark.png) · [HTML](html/video-editor-accent-very-light-dark.html) |
| `settings-accent-very-light` | Settings | Settings, very light accent | FR-40, NFR-11 | [PNG](screenshots/settings-accent-very-light-light.png) · [HTML](html/settings-accent-very-light-light.html) | [PNG](screenshots/settings-accent-very-light-dark.png) · [HTML](html/settings-accent-very-light-dark.html) |
| `image-viewer-accent-very-dark` | Image viewer | Image viewer, very dark accent | FR-40, NFR-11 | [PNG](screenshots/image-viewer-accent-very-dark-light.png) · [HTML](html/image-viewer-accent-very-dark-light.html) | [PNG](screenshots/image-viewer-accent-very-dark-dark.png) · [HTML](html/image-viewer-accent-very-dark-dark.html) |
| `video-player-accent-very-dark` | Video player | Video player, very dark accent | FR-40, NFR-11 | [PNG](screenshots/video-player-accent-very-dark-light.png) · [HTML](html/video-player-accent-very-dark-light.html) | [PNG](screenshots/video-player-accent-very-dark-dark.png) · [HTML](html/video-player-accent-very-dark-dark.html) |
| `music-player-accent-very-dark` | Music player | Music player, very dark accent | FR-40, NFR-11 | [PNG](screenshots/music-player-accent-very-dark-light.png) · [HTML](html/music-player-accent-very-dark-light.html) | [PNG](screenshots/music-player-accent-very-dark-dark.png) · [HTML](html/music-player-accent-very-dark-dark.html) |
| `video-editor-accent-very-dark` | Video editor | Video editor, very dark accent | FR-40, NFR-11 | [PNG](screenshots/video-editor-accent-very-dark-light.png) · [HTML](html/video-editor-accent-very-dark-light.html) | [PNG](screenshots/video-editor-accent-very-dark-dark.png) · [HTML](html/video-editor-accent-very-dark-dark.html) |
| `settings-accent-very-dark` | Settings | Settings, very dark accent | FR-40, NFR-11 | [PNG](screenshots/settings-accent-very-dark-light.png) · [HTML](html/settings-accent-very-dark-light.html) | [PNG](screenshots/settings-accent-very-dark-dark.png) · [HTML](html/settings-accent-very-dark-dark.html) |

### Spanish

| File name | Screen | State | Requirements | Light | Dark |
| --- | --- | --- | --- | --- | --- |
| `start-screen-es` | Start screen | Start screen | FR-42, NFR-10 | [PNG](screenshots/start-screen-es-light.png) · [HTML](html/start-screen-es-light.html) | – |
| `default-application-suggestion-es` | Default application suggestion | Offered on first run | FR-42, NFR-10 | [PNG](screenshots/default-application-suggestion-es-light.png) · [HTML](html/default-application-suggestion-es-light.html) | – |
| `image-viewer-more-es` | Image viewer | More menu | FR-42, NFR-10 | [PNG](screenshots/image-viewer-more-es-light.png) · [HTML](html/image-viewer-more-es-light.html) | – |
| `image-editor-rotate-es` | Image editor | Rotate, flip and straighten | FR-42, NFR-10 | [PNG](screenshots/image-editor-rotate-es-light.png) · [HTML](html/image-editor-rotate-es-light.html) | – |
| `image-editor-shapes-es` | Image editor | Drawing a rectangle | FR-42, NFR-10 | [PNG](screenshots/image-editor-shapes-es-light.png) · [HTML](html/image-editor-shapes-es-light.html) | – |
| `save-image-no-replace-es` | Save image | Replace original is unavailable | FR-42, NFR-10 | [PNG](screenshots/save-image-no-replace-es-light.png) · [HTML](html/save-image-no-replace-es-light.html) | – |
| `video-player-tracks-es` | Video player | Audio tracks, subtitles and delay | FR-42, NFR-10 | [PNG](screenshots/video-player-tracks-es-light.png) · [HTML](html/video-player-tracks-es-light.html) | – |
| `video-editor-trim-es` | Video editor | Range chosen, quick cut | FR-42, NFR-10 | [PNG](screenshots/video-editor-trim-es-light.png) · [HTML](html/video-editor-trim-es-light.html) | – |
| `video-editor-save-notices-es` | Video editor | Tracks lost and format changed | FR-42, NFR-10 | [PNG](screenshots/video-editor-save-notices-es-light.png) · [HTML](html/video-editor-save-notices-es-light.html) | – |
| `music-player-more-es` | Music player | More menu | FR-42, NFR-10 | [PNG](screenshots/music-player-more-es-light.png) · [HTML](html/music-player-more-es-light.html) | – |
| `information-panel-image-es` | Information panel | Photo with capture data and location | FR-42, NFR-10 | [PNG](screenshots/information-panel-image-es-light.png) · [HTML](html/information-panel-image-es-light.html) | – |
| `settings-es` | Settings | Settings | FR-42, NFR-10 | [PNG](screenshots/settings-es-light.png) · [HTML](html/settings-es-light.html) | – |

### Foundations

| File name | Screen | State | Requirements | Light | Dark |
| --- | --- | --- | --- | --- | --- |
| `foundations-colour` | Visual language | Colour tokens | NFR-11, NFR-13 | [PNG](screenshots/foundations-colour-light.png) · [HTML](html/foundations-colour-light.html) | [PNG](screenshots/foundations-colour-dark.png) · [HTML](html/foundations-colour-dark.html) |
| `foundations-accent` | Visual language | Accent colour: presets and rule | FR-40, NFR-11 | [PNG](screenshots/foundations-accent-light.png) · [HTML](html/foundations-accent-light.html) | [PNG](screenshots/foundations-accent-dark.png) · [HTML](html/foundations-accent-dark.html) |
| `foundations-type-space` | Visual language | Typography, spacing and radii | NFR-13 | [PNG](screenshots/foundations-type-space-light.png) · [HTML](html/foundations-type-space-light.html) | [PNG](screenshots/foundations-type-space-dark.png) · [HTML](html/foundations-type-space-dark.html) |
| `foundations-icons` | Visual language | Icons | NFR-13 | [PNG](screenshots/foundations-icons-light.png) · [HTML](html/foundations-icons-light.html) | [PNG](screenshots/foundations-icons-dark.png) · [HTML](html/foundations-icons-dark.html) |
| `foundations-components` | Visual language | Components and their states | NFR-11, NFR-13 | [PNG](screenshots/foundations-components-light.png) · [HTML](html/foundations-components-light.html) | [PNG](screenshots/foundations-components-dark.png) · [HTML](html/foundations-components-dark.html) |

FR-38 (several windows playing at once, media keys) adds nothing to the screens. It is mapped to the two players it affects.

## Open questions

Nothing was designed around these. The last column says what the screens show today.

### Requirements that conflict or leave a gap

| # | Question | What the design shows |
| --- | --- | --- |
| 1 | FR-22 asks for `h:mm:ss` in files of an hour or more, but FR-27 gives "Continue from 43:10" for a 90-minute video. Should it be `0:43:10`? | Both as written: `43:10` in the notice and `0:43:10` in the bar |
| 2 | In FR-45, Left and Right change image. How does a keyboard user move around a zoomed image, as NFR-11 requires? | Panning with the mouse only |
| 3 | Space and the arrows are global shortcuts (FR-45), but they also operate a focused button or slider. Which one wins? | Not visible on the screens |
| 4 | Deleting, copying and printing can fail. FR-07 and FR-19 describe no message, except when there is no printer | No screen |
| 5 | An update restarts Leview (flow 10). What happens to other open windows and to a video that is playing? | Only unsaved edits are asked about |
| 6 | If the first run opens a file directly, does the default application suggestion appear over it or wait for the start screen? | Over the start screen |

### Details to decide

| # | Question | What the design shows |
| --- | --- | --- |
| 7 | FR-08 opens small images at 100 %. If the user then chooses "Fit", is the image enlarged? | Not shown |
| 8 | Where is a saved frame stored, and how does the user choose between PNG and JPEG (FR-31)? | A PNG, with the option to show it in its folder |
| 9 | Print does not mention paper size. Does it use the printer's own setting? | No paper size control |
| 10 | Which speeds are offered between 0.25x and 2x (FR-26)? | Steps of 0.25x |
| 11 | Copy, Show in folder and Save frame have no shortcut in FR-45. Should they? | Tooltips without a shortcut |
| 12 | Should the trim timeline show small pictures of the video or the sound wave? | A plain strip, because neither is asked for |
| 13 | Which best-effort formats appear in the default application list in Settings? | The formats named in the requirements, pending the technical choice |

### Things this design needs from outside

| # | What is missing |
| --- | --- |
| 14 | The application icon. The brief does not mention one, and Windows needs it for the taskbar, the installer and "Open with" |
| 15 | The components and licences for the About section (FR-44, NFR-12) |
| 16 | The exact wording of the button in Windows Settings, in English and Spanish. The design says "Set default" and "Establecer como predeterminada", which have not been checked against Windows |
| 17 | Whether Leview should follow the Windows contrast themes. NFR-11 does not mention them, and they would replace every colour here |
