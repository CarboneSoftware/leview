# Feature 001 — Initial build: functional analysis

Status: confirmed on 2026-12-24

## 1. Overview

Leview is a free Windows desktop application that opens images, videos and music. It replaces
the three applications Windows ships for those files, which its author finds heavier and more
complex than needed. Leview opens any common format without asking the user to install codecs,
shows the file's details, and offers the basic edits people reach for most: crop, rotate, draw,
add text and shapes on images, and trim videos and songs. It is a file opener, not a library:
it indexes nothing, and it stays ready in the background until the user turns that off. The interface is
minimalist, with light and dark themes and a configurable accent colour.

**Goals**
- One application opens the user's image, video and audio files, with no extra codec installs.
- Opening a file feels immediate, and the application uses no resources once it is closed, unless the
  user asks it to stay ready.
- Basic edits are done without a second application, and never damage the original by accident.
- Leview can be made the Windows default for its file types with the least steps Windows allows.

**Success looks like**
- Every format marked "required" in FR-05, FR-20 and FR-32 opens on a clean Windows 11 install.
- A photo opened from File Explorer is visible within the times in NFR-03.
- A user crops a photo and saves a copy without instructions, in under 30 seconds.
- A user trims a video and saves a copy without instructions, in under 60 seconds plus
  processing time.

## 2. Context

New project.

Two facts about Windows shape the requirements:

- **Default applications.** Windows does not let an application make itself the default for a
  file type. The application can register what it opens and take the user to Windows Settings;
  the user makes the final choice there. FR-41 is written around this limit.
- **Codecs.** Windows 11 does not guarantee support for HEVC, HEIF or AV1; they depend on
  separate extensions. The application must therefore bring its own support for the formats it
  promises.

## 3. Actors and roles

| Actor | Description | Can |
| --- | --- | --- |
| User | Anyone using Leview on their own Windows account. There are no accounts, sign-in or roles | Everything in this document |

## 4. Functional requirements

Terms such as *media window*, *music window* and *queue* are defined in the glossary.

### Opening and browsing

### FR-01 — Open a file

Priority: must

The user opens a file from File Explorer (double click or "Open with"), from the Open command
inside Leview, or by dropping it on a Leview window. The file opens in the view that matches its
type: image viewer, video player or music player. Each open request creates a new window; windows
already open are not changed. Video and audio start playing on open.

Acceptance criteria:
1. Given Leview is not running, when the user opens a supported file from File Explorer, then one
   window appears showing that file.
2. Given a Leview window already shows a file, when the user opens another file by any of the
   three methods, then the second file appears in a new window and the first window keeps its file,
   zoom, position and playback state.
3. Given the start screen (FR-04) is showing, when the user opens a file from it, then the file
   opens in that same window.
4. Given a video or audio file, when it is opened, then playback starts without further action.

### FR-02 — Open several files at once

Priority: must

When several files are opened together, the audio files share one music window as a queue, and
each image and each video gets its own window.

Acceptance criteria:
1. Given ten selected songs, when they are opened together, then one music window opens with a
   queue of exactly those ten songs and plays the first.
2. Given three selected images, when they are opened together, then three windows open.
3. Given a selection of two images and four songs, when it is opened, then two media windows and
   one music window open.
4. Given a selection with more than ten images and videos, when it is opened, then Leview asks for
   confirmation, stating how many windows will open, before opening them.

### FR-03 — Browse the images and videos of a folder

Priority: must

From a media window the user moves to the previous or next file of the same folder. Images and
videos are browsed together in one sequence (BR-05). The window switches between viewer and player
according to the file. Audio files are not part of this sequence.

Acceptance criteria:
1. Given a folder with `a.jpg`, `b.mp4`, `c.mp3` and `d.png`, when the user opens `a.jpg` and
   presses Next twice, then `b.mp4` plays and then `d.png` is shown, in the same window.
2. Given the first or last file of the sequence, when it is showing, then the control that would go
   further is disabled.
3. Given the next file was deleted or moved outside Leview, when the user presses Next, then Leview
   skips it and shows the one after it.
4. Given the next file cannot be opened, when the user reaches it, then the message of FR-06 is
   shown and Previous and Next still work.

### FR-04 — Start screen

Priority: must

Starting Leview without a file shows a simple screen that invites the user to open or drop a file
and gives access to settings.

Acceptance criteria:
1. Given Leview is started from the Start menu, when the window appears, then it offers an Open
   command, accepts dropped files and gives access to settings.
2. Given the start screen, when several files are chosen or dropped, then they open following
   FR-02 and the start screen window is used for one of them.

### FR-05 — Supported image formats

Priority: must

| Level | Formats |
| --- | --- |
| Required | JPEG, PNG, GIF, WebP, BMP, TIFF, ICO, HEIC/HEIF, AVIF, SVG |
| Best effort | APNG, JPEG XL, JPEG 2000, camera RAW (DNG, CR2, CR3, NEF, ARW, RAF, ORF, RW2), PSD (flattened view), TGA, DDS, EXR, HDR, QOI, PNM |

"Required" formats define the minimum of the feature. "Best effort" formats are included when they
do not compromise the size and speed targets; the architect states which ones are in.

Acceptance criteria:
1. Given a clean Windows 11 install with no codec extensions, when the user opens a valid file of
   each required format, then the image is displayed.
2. Given a photo whose metadata says it was taken with the camera turned, when it is opened, then it
   is displayed upright.
3. Given an image with transparency, when it is shown, then transparent areas are distinguishable
   from the image content.
4. Given an image with an embedded colour profile, when it is shown, then its colours follow that
   profile.
5. Given a TIFF with several pages, when it is opened, then the first page is shown and the
   information panel states the number of pages.

### FR-06 — Files that cannot be opened

Priority: must

Unsupported, damaged, missing or inaccessible files produce a clear message inside the window, never
a crash or an empty window. Leview recognises files by their content, not only by their extension.

Acceptance criteria:
1. Given a damaged or unsupported file, when it is opened, then the window shows the file name and
   the reason in plain language: unsupported format, damaged file, file not found or no permission.
2. Given a PNG renamed to `.jpg`, when it is opened, then the image is displayed.
3. Given a file that cannot be opened in one window, when the error appears, then every other
   Leview window keeps working.
4. Given a video that is damaged part-way, when playback reaches the damage, then playback continues
   past it when possible, or stops with a message.

### FR-07 — File actions

Priority: should

From any viewer or player the user can show the file in File Explorer, copy it to the clipboard and
delete it. Deleting sends the file to the Recycle Bin.

Acceptance criteria:
1. Given an open file, when the user chooses "Show in folder", then File Explorer opens with that
   file selected.
2. Given an open image, when the user chooses Copy, then the picture can be pasted both into an image
   editor and, as a file, into a folder.
3. Given an open file, when the user deletes it and confirms, then it goes to the Recycle Bin and the
   window moves to the next file, or the previous one if it was the last, or to the start screen if
   none are left.
4. Given a location without a Recycle Bin, such as some network drives, when the user deletes a file,
   then the confirmation says the deletion is permanent.

### Images: viewing

### FR-08 — Zoom and pan

Priority: must

The user zooms in and out and drags the image to look at any part of it.

Acceptance criteria:
1. Given an image larger than the window, when it is opened, then it is fitted entirely inside the
   window; an image smaller than the window is shown at 100 %.
2. Given an open image, when the user turns the mouse wheel over a point, then the zoom changes and
   that point stays under the pointer.
3. Given an image larger than the visible area, when the user drags it, then it moves with the
   pointer.
4. Given any zoom level, when the user chooses "Fit" or "100 %", then that view is applied, and the
   current zoom percentage is visible.
5. Given any image, when the user zooms, then levels from 10 % to at least 1600 % are reachable.
6. Given an open image, when the user toggles full screen, then only the image is shown and Escape
   returns to the window.

### FR-09 — Animated images

Priority: must

Animated GIF and animated WebP play in a loop as authored. Animated AVIF and APNG are best effort.

Acceptance criteria:
1. Given an animated GIF or WebP, when it is opened, then it animates at its own speed.
2. Given an animation, when the user pauses it, then the current frame stays still until resumed.
3. Given an animated image, when the user looks for the edit command, then it is disabled with an
   explanation that animated images cannot be edited.

### FR-10 — Image information

Priority: must

A panel shows the details of the image without leaving the viewer.

Acceptance criteria:
1. Given an open image, when the user opens the panel, then it shows: name, folder, size on disk,
   width and height in pixels, format, colour depth, file creation date and modification date.
2. Given a photo with capture metadata, when the panel is open, then it also shows the date taken,
   camera, lens, aperture, exposure time, ISO and focal length, omitting those that are missing.
3. Given a photo with GPS data, when the panel is open, then it shows the coordinates and a command
   to see them on a map, which opens the user's web browser.
4. Given any other metadata in the file, when the user expands "All metadata", then every readable
   name and value is listed.
5. Given the panel is open, when the user moves to another file, then the panel stays open and shows
   the new file's details.
6. Given any value in the panel, when the user selects it, then it can be copied.

### Images: editing

### FR-11 — Editing session

Priority: must

The user enters an edit mode for the current image, combines any of the tools below in any order,
and then saves or discards. Text, shapes and strokes remain selectable, movable and deletable until
the image is saved.

Acceptance criteria:
1. Given an edit session, when the user undoes and redoes, then every change since the session began
   can be reverted and reapplied one step at a time.
2. Given unsaved changes, when the user closes the window, moves to another file or leaves edit mode,
   then Leview asks whether to save, discard or stay.
3. Given an edit session, when the user zooms or pans, then edits stay aligned with the image.
4. Given text, a shape or a stroke already placed, when the user selects it, then it can be moved,
   resized, restyled or deleted.
5. Given a file whose format can be viewed but not written (BR-02), when the user edits it, then all
   tools work and saving offers only a copy.

### FR-12 — Crop, rotate, flip and straighten

Priority: must

Acceptance criteria:
1. Given the crop tool, when the user adjusts the frame and applies it, then only the area inside
   remains, and the resulting size in pixels is visible while adjusting.
2. Given the crop tool, when the user picks a proportion — free, original, 1:1, 4:3, 3:2 or 16:9 —
   then the frame keeps it.
3. Given an image, when the user rotates it, then it turns 90° left or right; when they flip it, then
   it mirrors horizontally or vertically.
4. Given the straighten control, when the user sets an angle between -45° and 45°, then the image
   turns by that angle, a grid helps align it, and the result has no empty corners.

### FR-13 — Draw on the image

Priority: must

Acceptance criteria:
1. Given the drawing tool, when the user drags over the image, then a freehand stroke follows the
   pointer.
2. Given the drawing tool, when the user changes colour, thickness or opacity, then the next strokes
   use those values.

### FR-14 — Add text

Priority: must

Acceptance criteria:
1. Given the text tool, when the user clicks on the image and types, then the text appears there,
   including accented characters, emoji and line breaks.
2. Given a text, when the user changes font, size, colour, bold or italic, then it updates at once.
3. Given a text already placed, when the user double-clicks it, then its content can be edited.

### FR-15 — Add geometric shapes

Priority: must

Available shapes: rectangle, ellipse, triangle, line and arrow.

Acceptance criteria:
1. Given a shape tool, when the user drags on the image, then the shape is drawn between the two
   points.
2. Given a rectangle, ellipse or triangle, when the user chooses solid or outline, then it is drawn
   filled or as an outline only.
3. Given any shape, when the user changes colour, opacity or outline thickness, then it updates at
   once.
4. Given the Shift key held while drawing, when the shape is a rectangle or ellipse, then it is a
   square or circle; when it is a line or arrow, then it snaps to 45° steps.

### FR-16 — Colour adjustments

Priority: should

Acceptance criteria:
1. Given the adjustment controls, when the user moves brightness, contrast or saturation, then the
   image previews the change immediately.
2. Given adjusted values, when the user resets a control, then the image returns to its original
   value for that control.

### FR-17 — Pixelate areas

Priority: should

The user hides faces, plates or private data by pixelating rectangular areas.

Acceptance criteria:
1. Given the pixelate tool, when the user marks an area, then its content becomes unreadable and the
   strength can be changed.
2. Given an image saved with pixelated areas, when the saved file is inspected with another program,
   then neither the picture nor its embedded preview contains the hidden content (BR-04).

### FR-18 — Resize and save

Priority: must

The user saves the edited image. "Save as copy" is the main action; "Replace original" is secondary
and always asks for confirmation. While saving, the user can choose another format, which is also
how an image is converted, and another size in pixels. Converting or resizing does not require any
other edit. Resizing and converting have priority "should"; the rest of this requirement is "must".

Output formats: JPEG, PNG, WebP, TIFF and BMP. AVIF is best effort. HEIC is not an output format.

Acceptance criteria:
1. Given an edited image, when the user saves as copy, then a new file is created with the edits, the
   suggested name differs from the original's and the original is unchanged.
2. Given an existing file with the chosen name, when the user saves as copy, then Leview asks before
   overwriting it.
3. Given an edited JPEG, PNG, WebP, TIFF or BMP, when the user chooses "Replace original" and
   confirms, then the file holds the edited image under the same name.
4. Given a HEIC, RAW, SVG or multi-page file, when the user saves, then "Replace original" is not
   available and the reason is stated.
5. Given the save options, when the user sets a new width or height, then the other follows the
   proportion unless unlocked.
6. Given JPEG or WebP as output, when the user changes the quality, then the estimated file size is
   shown.
7. Given an image with transparency saved as JPEG or BMP, when it is saved, then transparent areas
   become white and the user is told beforehand.
8. Given a save that fails — disk full, no permission, file in use — when it happens, then the reason
   is shown, the edits are kept in the session and the original is intact.

### FR-19 — Print an image

Priority: should

Acceptance criteria:
1. Given an open image, when the user prints it, then a preview is shown and they can choose printer,
   copies, orientation, and between fitting the page or using the actual size.
2. Given unsaved edits, when the user prints, then the printed image includes them.
3. Given no printer is available, when the user prints, then a message says so.

### Video

### FR-20 — Supported video formats

Priority: must

| Level | Containers | Video codecs |
| --- | --- | --- |
| Required | MP4, M4V, MOV, MKV, WebM, AVI, WMV, FLV, MPEG/MPG, TS/M2TS/MTS, 3GP | H.264, H.265/HEVC (8 and 10 bit), AV1, VP8, VP9, MPEG-1, MPEG-2, MPEG-4 Part 2 (DivX, Xvid), WMV/VC-1 |
| Best effort | VOB, OGV | ProRes, MJPEG, Theora |

The audio codecs of FR-32 are supported inside videos, plus AC-3, E-AC-3 and DTS.

Acceptance criteria:
1. Given a clean Windows 11 install with no codec extensions, when the user opens a valid file of
   each required container and codec, then it plays with picture and sound.
2. Given an HDR video on a standard screen, when it plays, then its colours look natural rather than
   washed out.
3. Given a video recorded with a turned phone, when it is opened, then it is displayed upright.
4. Given a video whose sound cannot be decoded, when it is opened, then the picture plays and a
   message says the sound is not supported.

### FR-21 — Playback controls

Priority: must

The video player and the music player share the same controls and look.

Acceptance criteria:
1. Given a file playing, when the user presses the play/pause control or the space bar, then playback
   pauses or resumes at the same point.
2. Given a file playing, when the user jumps back or forward with the keyboard, then the position
   moves by 5 seconds.
3. Given the volume control, when the user changes it or mutes, then only that window changes, and
   the next window opened starts with the last volume used.
4. Given a video, when the user double-clicks the picture or uses the full-screen control, then the
   video fills the screen; Escape returns to the window.
5. Given a video playing, when the pointer is still for 3 seconds, then the controls and the pointer
   hide; they return when the pointer moves.
6. Given a video playing, when the user does not touch the computer, then the screen does not turn
   off; when it is paused, then the normal Windows behaviour applies.
7. Given a video that reaches its end, when it finishes, then it stops on the last frame and offers to
   play it again; it does not advance to the next file.

### FR-22 — Timeline

Priority: must

Acceptance criteria:
1. Given a file open in a player, when the user clicks a point of the timeline or drags the handle,
   then playback continues from that point.
2. Given the pointer over the timeline, when it moves, then a label shows the time at that point,
   without changing playback.
3. Given a file one hour long or more, when times are shown, then they use `h:mm:ss`; shorter files
   use `m:ss`.

### FR-23 — Elapsed, remaining and total time

Priority: must

The player shows the elapsed time and, next to it, either the remaining or the total time. Clicking
the second value switches between the two.

Acceptance criteria:
1. Given a 10:00 file at 4:00, when remaining time is selected, then the player shows `4:00` and
   `-6:00`.
2. Given the same file, when the user clicks the second value, then it shows `10:00`.
3. Given the user switched the value, when another file is opened later, then the last choice is kept.

### FR-24 — Picture preview on the timeline

Priority: should

Acceptance criteria:
1. Given a video, when the pointer rests on a point of the timeline, then a small picture of the video
   near that moment appears with the time label.
2. Given the picture is not ready yet, when the pointer moves, then the time label still appears at
   once and playback does not stutter.

### FR-25 — Subtitles and audio tracks

Priority: should

Acceptance criteria:
1. Given a video with several audio tracks, when the user opens the track menu, then the tracks are
   listed with their language or title, and choosing one changes the sound without restarting.
2. Given a video with embedded subtitles, when the user picks one, then it is shown; "None" hides it.
3. Given a subtitle file (SRT, ASS/SSA or VTT) with the same name as the video in the same folder,
   when the video is opened, then it is available in the menu.
4. Given any subtitle file, when the user loads it from the menu, then it is applied to the current
   video.
5. Given subtitles that appear early or late, when the user adjusts the delay, then they shift by that
   amount.

### FR-26 — Playback speed

Priority: should

Acceptance criteria:
1. Given a video or audio file, when the user chooses a speed between 0.25x and 2x, then playback
   changes at once and the pitch of the sound is preserved.
2. Given a speed other than 1x, when it is active, then the player shows it; a newly opened window
   starts at 1x.

### FR-27 — Resume a video

Priority: should

Leview remembers where the user left videos of ten minutes or longer and offers to continue. The
history is kept only on the computer.

Acceptance criteria:
1. Given a 90-minute video closed at 43:10, when it is opened again, then it starts from the
   beginning and offers "Continue from 43:10" for at least 10 seconds without blocking playback.
2. Given a video closed in its first 30 seconds or its last 5 %, when it is opened again, then nothing
   is offered.
3. Given the settings, when the user turns the feature off, then no new positions are stored; when they
   clear the history, then all stored positions are deleted.
4. Given more than 200 stored videos, when a new one is stored, then the oldest is discarded.

### FR-28 — Video information

Priority: must

Acceptance criteria:
1. Given an open video, when the user opens the information panel, then it shows: name, folder, size on
   disk, duration, container, resolution, frame rate, video codec, total bit rate, creation date and
   modification date.
2. Given a video with audio or subtitles, when the panel is open, then each audio track shows codec,
   channels, sample rate and language, and each subtitle track shows format and language.
3. Given a video with recording date, device or location metadata, when the panel is open, then those
   values are shown, with the same map command as FR-10.
4. Given the panel is open, when the video is playing, then playback is not interrupted.

### FR-29 — Trim a video

Priority: must

The user chooses a new start and end and saves the result, following the same save rules as images:
copy by default, replacing the original only with confirmation. The quick cut is the default: it
takes seconds and keeps the quality, but the start may move slightly earlier. The exact cut respects
the chosen points and takes longer.

Acceptance criteria:
1. Given the trim tool, when the user drags the start and end handles or sets them at the current
   position, then the selected range and its duration are shown, and it can be played before saving.
2. Given a quick cut, when it is saved, then the result contains the whole selected range, its quality
   is the original's, and the user was told before saving the actual start time.
3. Given an exact cut, when it is saved, then the result starts and ends within one frame of the
   chosen points.
4. Given a save in progress, when it runs, then progress is visible and it can be cancelled; cancelling
   leaves no partial file.
5. Given a video with several audio and subtitle tracks, when it is trimmed, then the result keeps
   them; any track that cannot be kept is announced before saving.
6. Given a format Leview cannot write, when the user saves, then only "Save as copy" is available and
   the format of the result is stated beforehand.
7. Given a save in progress, when the user closes the window, then Leview asks whether to wait or
   cancel.
8. Given a save that fails, when it happens, then the reason is shown and the original is intact.

### FR-30 — Rotate a video and remove its sound

Priority: should

Available in the same editor as the trim, alone or combined with it, with the same save rules.

Acceptance criteria:
1. Given a video recorded sideways, when the user rotates it by 90° steps and saves, then the result
   plays in the chosen orientation.
2. Given a video with sound, when the user removes the sound and saves, then the result has no audio
   tracks and the picture keeps its quality.

### FR-31 — Save a frame as an image

Priority: should

Acceptance criteria:
1. Given a video paused or playing, when the user saves the frame, then the picture visible at that
   moment is saved at the video's resolution as PNG or JPEG.
2. Given subtitles are showing, when the frame is saved, then the image does not include them.

### Music

### FR-32 — Supported audio formats

Priority: must

| Level | Formats |
| --- | --- |
| Required | MP3, M4A/AAC, ALAC, FLAC, WAV, OGG Vorbis, Opus, WMA, AIFF |
| Best effort | APE, AC-3, DTS, AMR, MKA |

Acceptance criteria:
1. Given a clean Windows 11 install with no codec extensions, when the user opens a valid file of each
   required format, then it plays.

### FR-33 — Music player

Priority: must

The music window uses the controls, timeline and time display of the video player (FR-21, FR-22,
FR-23, FR-26) and shows the song's identity in place of the picture.

Acceptance criteria:
1. Given a song with tags and cover, when it plays, then the window shows cover, title, artist and
   album.
2. Given a song without tags or cover, when it plays, then the window shows the file name and a neutral
   image.
3. Given a music window, when it is minimised, then playback continues; when it is closed, then
   playback stops.

### FR-34 — Folder queue

Priority: must

Opening one song uses the audio files of its folder as the queue, starting at that song. Opening
several uses exactly those (FR-02).

Acceptance criteria:
1. Given a folder of twelve songs, when the user opens the fourth, then it plays and the fifth follows
   without action.
2. Given a queue, when the user presses Next or Previous, then the corresponding song plays; Previous
   after the first 3 seconds of a song restarts it.
3. Given shuffle is on, when songs advance, then every song plays once before any repeats.
4. Given repeat is off, one or all, when the last song ends, then playback stops, repeats that song or
   restarts the queue respectively.
5. Given a song in the queue cannot be played, when its turn comes, then it is skipped and the user is
   told.

### FR-35 — See the queue

Priority: could

Acceptance criteria:
1. Given a music window, when the user opens the queue, then the songs are listed in playing order with
   the current one highlighted.
2. Given the queue is open, when the user picks a song, then it plays.

### FR-36 — Audio information

Priority: must

Acceptance criteria:
1. Given an open song, when the user opens the information panel, then it shows: name, folder, size on
   disk, duration, format, codec, bit rate, sample rate, channels, creation date and modification
   date.
2. Given a song with tags, when the panel is open, then it shows title, artist, album, album artist,
   track number, year and genre, and lists any other tag under "All metadata".

### FR-37 — Trim audio

Priority: should

The same trim tool as FR-29, applied to a song.

Acceptance criteria:
1. Given a song, when the user sets a start and an end and saves as copy, then the new file contains
   that range and keeps the original's tags and cover.
2. Given a song, when the user trims it, then the save, cancel and failure behaviour is that of FR-29.

### System integration and settings

### FR-38 — Independent playback and media keys

Priority: should

Every window plays on its own: starting one does not pause another, so several can sound at once.
Keyboard media keys and the Windows media controls act on Leview as on any other player.

Acceptance criteria:
1. Given a song playing, when the user opens a video, then both sound until the user pauses one.
2. Given one Leview player, when the user presses the play/pause, next or previous media key, then the
   player responds even if its window is not in front.
3. Given a song playing, when the user opens the Windows media controls, then its title, artist and
   cover are shown.
4. Given several Leview players, when a media key is pressed, then only the one shown as current by
   Windows responds.

### FR-39 — Theme

Priority: must

Acceptance criteria:
1. Given the settings, when the user chooses Light, Dark or System, then every open window changes at
   once, and the choice is kept after restarting.
2. Given System is selected, when Windows changes between light and dark, then Leview follows without
   restarting.
3. Given a first run, when Leview starts, then System is selected.

### FR-40 — Accent colour

Priority: must

Acceptance criteria:
1. Given the settings, when the user picks one of the preset colours, a custom colour or "Use Windows
   accent colour", then buttons, sliders and selections change at once in every window, and the choice
   is kept after restarting.
2. Given any accent colour, including very light or very dark ones, when it is applied in either theme,
   then text and icons over it remain legible (NFR-11).

### FR-41 — Become the default application

Priority: must

Leview registers the types it opens, so it appears under "Open with" and in Windows Settings. A
command in settings, also offered once on first run, takes the user to the Windows page where
Leview is chosen as default. Windows requires that final choice to be the user's.

Acceptance criteria:
1. Given Leview is installed, when the user opens "Open with" for a supported file, then Leview is
   listed.
2. Given the settings, when the user views the default-application section, then it shows for images,
   video and audio which formats already open with Leview and which do not.
3. Given that section, when the user chooses to set Leview as default, then Windows Settings opens at
   Leview's own page when Windows allows it, or at the general default-applications page otherwise,
   with a short explanation of what to select.
4. Given the user returns from Windows Settings, when Leview is shown again, then the state of each
   format is up to date.
5. Given a first run, when the suggestion is dismissed, then it does not appear again.
6. Given Leview is uninstalled, when the user opens "Open with", then Leview is no longer listed.

### FR-42 — Language

Priority: must

Acceptance criteria:
1. Given a first run on Windows in Spanish, when Leview starts, then it is in Spanish; in any other
   language, it is in English.
2. Given the settings, when the user chooses Spanish, English or System, then the interface uses it,
   and the choice is kept after restarting.

### FR-43 — Update notice

Priority: should

Leview checks at most once a day, while in use, whether a newer version exists. It tells the user
discreetly and installs it when they accept.

Acceptance criteria:
1. Given a newer version exists, when Leview is in use, then a discreet notice appears that does not
   cover content or interrupt playback.
2. Given the notice, when the user accepts, then the new version is downloaded and installed with no
   further steps besides those Windows requires, and unsaved edits are never lost.
3. Given the notice, when the user dismisses it, then it does not reappear for that version; settings
   still show it.
4. Given the check is turned off in settings, when Leview runs, then it makes no network connection by
   itself.
5. Given no connection, when the automatic check fails, then nothing is shown; when the user checks
   manually, then the failure is reported.
6. Given a downloaded update that is incomplete or not authentic, when it is verified, then it is
   discarded and the current version keeps working.

### FR-44 — Settings

Priority: must

One place gathers theme, accent colour, language, default application, background, video history, update
check, and an About section with the version and third-party licences.

*Keep Leview in the background* is on by default (changed on 2026-12-30, decision 0016). While it is on,
Leview starts with Windows without showing anything and stays after its last window closes, so that files
open sooner.

Acceptance criteria:
1. Given any window, when the user opens settings, then every option above is available and changes
   apply without a Save button.
2. Given stored settings that are damaged or unreadable, when Leview starts, then it uses the defaults
   and still opens.
3. Given the background is on, when the last window closes, then Leview stays without windows, and the next
   file opens in it and comes to the front.
4. Given the background is turned on or off, when Windows cannot be told whether to start Leview, then
   settings says so.

### FR-45 — Keyboard shortcuts

Priority: should

| Action | Images | Video and music |
| --- | --- | --- |
| Previous / next file | Left / Right, Page Up / Page Down | Page Up / Page Down |
| Back / forward 5 seconds | — | Left / Right |
| Zoom / volume | + / - | Up / Down |
| Play or pause | Space (animations) | Space |
| Full screen | F11 | F11 or F |
| Mute | — | M |
| Information panel | I | I |
| Edit | E | E |
| Undo / redo (while editing) | Ctrl+Z / Ctrl+Y | Ctrl+Z / Ctrl+Y |
| Save | Ctrl+S | Ctrl+S |
| Open / print | Ctrl+O / Ctrl+P | Ctrl+O / — |
| Delete file | Delete | Delete |

Acceptance criteria:
1. Given the matching window is in front, when the user presses a shortcut of the table, then the
   action happens.
2. Given a text being typed in the editor, when the user presses single-letter keys, Space, Delete or
   arrows, then they act on the text and not as shortcuts.
3. Given a control with a shortcut, when the pointer rests on it, then its tooltip shows the shortcut.

## 5. Non-functional requirements

Time and memory targets are measured on a reference computer: 4-core processor, 8 GB of memory, SSD,
integrated graphics, Windows 11.

### NFR-01 — Technology constraint

The application is written in Rust, at the user's request. Third-party media libraries written in
other languages may be bundled.

### NFR-02 — Platform

Windows 11, 64-bit x64. Used with mouse, touchpad and keyboard.

### NFR-03 — Speed

- A 12-megapixel JPEG opened from File Explorer is visible in under 1 s with Leview closed, and in
  under 500 ms with another Leview window open.
- Moving to the next 12-megapixel JPEG in a folder takes under 200 ms.
- A 1080p video shows its first frame in under 1.5 s; a song sounds in under 1 s.
- Controls respond in under 100 ms, including while a file is loading or being saved.

### NFR-04 — Memory

- One window with a 12-megapixel image: under 200 MB.
- One music window: under 100 MB.
- One window playing 1080p video: under 300 MB.

### NFR-05 — Size

The installer does not exceed 150 MB.

### NFR-06 — Playback quality

1080p at 60 frames per second plays without visible stutter on the reference computer. 4K at 60 frames
per second does so when the graphics hardware can decode that codec.

### NFR-07 — No background activity once the user turns it off

*Keep Leview in the background* (FR-44) is on from the installation. Once the user turns it off, no Leview
process remains after its last window closes, and nothing starts with Windows. Updating or installing again
does not turn it back on. Uninstalling removes both.

### NFR-08 — Privacy

No accounts, advertising, usage statistics or automatic error reports. Leview connects to the internet
only for the update check and download (FR-43). Opening a file never causes a connection, even if the
file refers to remote content. The map command (FR-10, FR-28) opens the browser only on the user's
click. Settings and video history stay on the computer and are removed on uninstall.

### NFR-09 — Safety with untrusted files

Files may come from anywhere. A malformed file must not run code, affect other files or close other
Leview windows. Leview runs without administrator permissions.

### NFR-10 — Languages

Spanish and English for every text, including messages and the installer. Dates, numbers and sizes
follow the Windows regional format.

### NFR-11 — Accessibility

Every action is reachable by keyboard with visible focus. Text and icons meet WCAG 2.2 AA contrast in
both themes. Controls have names that screen readers can announce. The interface follows the Windows
display scale from 100 % to 300 %, also when moving between screens with different scales.

### NFR-12 — Distribution

Public and free, as a downloadable installer. Installing for the current user does not require
administrator permissions. Uninstalling removes the application and its registrations. The licences of
all bundled components must allow free public distribution and are listed in the application.

### NFR-13 — Visual design

Minimalist: the content takes the space, controls are few and discreet, and the three views read as one
product.

## 6. Business rules

- BR-01 — The original file changes only when the user chooses "Replace original" and confirms, or
  deletes the file.
- BR-02 — "Replace original" is unavailable when the format cannot be written, or when saving would
  lose content the user is not seeing: other pages, layers or vector data.
  Exception accepted by the user on 2026-12-27: a photo with an attached video, HDR data or a depth map
  can be replaced, after Leview says before saving, and again in the confirmation, what will be lost.
- BR-03 — A save that fails or is cancelled leaves the original intact and no partial file.
- BR-04 — Saved images keep the original's metadata when the output format allows it, with orientation,
  dimensions and embedded preview updated to match the result. An embedded preview never shows content
  that was cropped or pixelated.
- BR-05 — Folder sequences are ordered by name, ascending, treating numbers as numbers (`IMG_2` before
  `IMG_10`). They skip hidden files and do not enter subfolders.
- BR-06 — Every open request uses a new window, except from the start screen (FR-01/AC-3) and for
  several songs opened together (FR-02/AC-1). Previous and Next stay in the same window.
- BR-07 — Playback, volume and speed belong to each window. No window pauses another.
- BR-08 — Closing a window with unsaved edits, or with a save in progress, always asks first.

## 7. Integrations

| System | Direction | Purpose | Notes |
| --- | --- | --- | --- |
| Windows file associations and Settings | outbound | "Open with" and default application (FR-41) | Windows reserves the final choice to the user |
| Windows media controls and media keys | both | Control playback from outside the window (FR-38) | — |
| Windows printing | outbound | Print images (FR-19) | — |
| Windows Recycle Bin and clipboard | outbound | Delete and copy (FR-07) | — |
| Release publishing site | inbound | Update check and download (FR-43) | Site chosen by the architect, for example GitHub |
| Web map site | outbound | Show coordinates (FR-10, FR-28) | Opens in the user's browser, only on click |

## 8. Screens and flows

**Screens**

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

**Flows**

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

## 9. Out of scope

- Media library: indexing, albums, search, folder thumbnails view, ratings, tags, face recognition.
- Saved playlists, including M3U files.
- Editing metadata or music tags.
- Joining videos, adding music, text, effects or transitions to a video, and converting video or audio
  between formats as a feature of its own.
- Editing animated images, and editing pages of multi-page images other than the first.
- Editing several files at once (batch).
- Automatic retouching, filters, background removal and any artificial-intelligence function.
- Slideshow.
- Internet streaming, network playback to other devices, DVD and Blu-ray menus, protected (DRM) files.
- HDR output on HDR screens; HDR content is adapted to standard range.
- Recording or capturing the screen, camera or microphone.
- Windows 10, Windows on ARM, macOS, Linux and mobile. Interface designed for touch or pen pressure.
- Making itself the default application without the user's action in Windows Settings.
- Keeping music playing with its window closed.

## 10. Assumptions

- "Light" means fast to open and low in memory, not a tiny installer (decision 1).
- "Location" of an image means both the folder of the file and, when present, where the photo was taken.
- "Time remaining and being able to change to total time" means a value that switches between the two on
  click.
- The numbers in NFR-03 to NFR-06 are targets proposed by the analyst; the user gave none.
- Bundled media libraries may be written in languages other than Rust.
- Windows 11 is the only target, because Windows 10 is past its end of support.
- The first version may be published without a code-signing certificate, accepting the warning Windows
  shows for unknown publishers.
- Leview's source code may be published, and the licence is chosen together with the architect, because
  some media libraries impose conditions on it.
- Dropping a file on a window that already shows one opens a new window, in line with decision 5.
- Video and audio start playing when opened or reached with Previous and Next. A finished video does not
  advance to the next file; a finished song does.
- The confirmation above ten windows (FR-02/AC-4) protects the user from opening hundreds by accident.
- Resume applies only to videos of ten minutes or longer, and keeps the last 200.
- Requirements the user described from the start are "must"; those chosen from suggested extras are
  "should". All of them belong to this feature.

## 11. Glossary

| Term | Meaning |
| --- | --- |
| Media window | A window showing an image or a video |
| Music window | A window playing audio |
| Queue | The ordered list of songs a music window plays |
| Folder sequence | The images and videos of a folder, in the order of BR-05 |
| Container | The file type that holds video, audio and subtitles, such as MP4 or MKV |
| Codec | The way picture or sound is compressed inside a container, such as H.264 |
| Quick cut | A trim that does not compress the video again; its start may move slightly earlier |
| Exact cut | A trim that respects the chosen points by compressing the video again |
| Best effort | Desired format, included if it does not compromise size and speed |
| Accent colour | The colour that highlights buttons, sliders and selections |

## 12. Decisions log

| # | Question | Answer |
| --- | --- | --- |
| 1 | "All formats" and "light" pull in opposite directions. Which has priority? | All formats, with bundled decoders. Light means quick to open and low in memory; an installer of 100-150 MB is accepted. |
| 2 | Does the application only open files, or also organise a collection? | Only opens files, with previous and next in the folder. No library. |
| 3 | Who is the application for? | Public and free. |
| 4 | What happens to the original when an edit is saved? | The user chooses when saving: copy is the main action, replacing asks for confirmation. |
| 5 | Where does another file open if the application is already open? | Always in a new window. |
| 6 | What happens with the rest of the folder when a song is opened? | It becomes the queue, with previous, next, shuffle and repeat. No saved playlists. |
| 7 | Which extra image functions are included? | Resize and convert, colour adjustments, pixelate areas, print. |
| 8 | Which extra player functions are included? | Subtitles and audio tracks, playback speed, picture preview on the timeline, resume position. |
| 9 | Should trimming favour speed or accuracy? | Both: quick by default, with an exact option. |
| 10 | Which other video and audio edits are included? | Trim audio, save a frame, rotate video, remove sound. |
| 11 | Which interface languages? | Spanish and English. |
| 12 | How does the user learn about a new version? | A notice, installed with one click, which can be turned off. |
| 13 | If something is playing and another audio or video is opened, what happens to the first? | Both play. Windows are independent. |
| 14 | What happens when several files are opened together? | Audio files share one queue; each image and video opens its own window. |
| 15 | What do previous and next cover in a folder with photos and videos? | Both together, in order. Music is separate. |
| 16 | What is the exact name of the product? | Leview, with only the first letter in upper case. |

## 13. Next step

UI needed: yes
