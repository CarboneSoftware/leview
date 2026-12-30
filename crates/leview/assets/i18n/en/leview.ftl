# The English texts are those of the design.

window-minimise = Minimize
window-maximise = Maximize
window-restore = Restore
window-close = Close

shortcut-open = Ctrl+O

start-title = Drop a file here
start-subtitle = An image, a video or a song
start-open = Open…
start-drop-title = Drop to open
start-drop-count = { $count ->
    [one] { $count } file
   *[other] { $count } files
}

error-unsupported-title = Leview can’t open this format
error-unsupported-text = It isn’t an image, a video or a song that Leview supports.
error-damaged-title = This file is damaged
error-damaged-text = Its content is incomplete or has been altered, so it can’t be shown.
error-not-found-title = This file is no longer here
error-not-found-text = It was moved, renamed or deleted, or its drive was disconnected.
error-no-permission-title = You don’t have permission to open this file
error-no-permission-text = Ask its owner, or the administrator of this computer, for access.
error-too-large-title = This file is too large for Leview
error-too-large-text = Leview opens images of up to 1 GB, 268 megapixels and 65,535 pixels on each side.
# For what is not the fault of the file. It is not in the design.
error-failed-title = Leview couldn’t open this file
error-failed-text = Another program may be using it, or the computer is short of memory. Try again in a moment.

file-loading = Opening…

notice-dismiss = Dismiss

player-position = Position
player-play = Play
player-pause = Pause
player-play-again = Play again
player-elapsed = Elapsed time
player-remaining = Remaining time. Click to show the total
player-total = Total time. Click to show the remaining
player-mute = Mute
player-unmute = Unmute
player-volume = Volume
player-full-screen = Full screen
player-exit-full-screen = Exit full screen
player-sound-unsupported = The sound of this video isn’t supported. Only the picture will play.
player-damaged = The video is damaged from { $time } and can’t continue.
player-speed = Speed
player-speed-value = { $value }x
player-subtitles-failed = That file of subtitles can’t be opened. Leview reads { $formats }.
player-left-at = You left this video at { $time }
player-continue = Continue from { $time }
# It is only for screen readers, and it is not in the design.
player-preview = Picture of this moment

frame-save = Save frame as image
frame-save-as = Save frame as…
frame-title = Save frame
frame-accept = Save
frame-saved = Frame saved as { $name }
tracks-title = Audio and subtitles
tracks-audio = Audio
tracks-subtitles = Subtitles
tracks-none = None
tracks-unnamed = Track { $number }
tracks-from-file = { $name } (from file)
tracks-load = Load from file…
tracks-delay = Subtitle delay
tracks-delay-value = { $value } s
tracks-earlier = Subtitles earlier
tracks-later = Subtitles later

shortcut-play = Space
shortcut-mute = M
shortcut-full-screen = F11
shortcut-full-screen-video = F11 / F
shortcut-position = Left / Right
shortcut-volume = Up / Down
shortcut-exit-full-screen = Esc
shortcut-cancel = Esc
shortcut-accept = Enter
shortcut-left = Left
shortcut-right = Right
shortcut-page-up = Page Up
shortcut-page-down = Page Down
shortcut-zoom-in = +
shortcut-zoom-out = -

media-previous = Previous
media-next = Next

music-no-cover = No cover
music-cover = Cover of { $name }
music-shuffle = Shuffle
music-repeat-off = Repeat off
music-repeat-all = Repeat all
music-repeat-one = Repeat this song
music-skipped = { $name } can’t be played, so it was skipped
music-skipped-many = { $count } songs can’t be played, so they were skipped
music-damaged = { $name } is damaged from { $time }, so the rest of it was skipped
music-damaged-last = { $name } is damaged from { $time } and can’t continue
music-nothing-plays = None of these songs can be played

queue-title = Queue
queue-close = Close panel
queue-failed = Can’t be played
queue-current = Now playing

open-many-title = Open { $count } windows?
open-many-text = You chose { $count } images and videos, and each one opens in its own window.
open-many-songs = { $count ->
    [one] The song opens in one more window.
   *[other] The { $count } songs open together in one more window.
}
open-many-accept = Open { $count } windows

dialog-cancel = Cancel

# What is done with a file.
file-copy = Copy
file-delete = Delete
file-show = Show in folder
picture-copied = Picture copied
file-copied = File copied
delete-title = Delete { $name }?
delete-text = It will go to the Recycle Bin.
delete-accept = Delete
delete-forever-title = Delete { $name } permanently?
delete-forever-text = It can’t go to the Recycle Bin, so you won’t be able to recover it.
delete-forever-accept = Delete permanently
file-in-bin = { $name } is in the Recycle Bin
file-deleted = { $name } was deleted permanently
# Each one is followed by a reason.
copy-failed = { $name } couldn’t be copied.
delete-failed = { $name } couldn’t be deleted.
show-failed = { $name } couldn’t be shown in its folder.
frame-failed = The frame of { $name } couldn’t be saved.
reason-in-use = Another program is using it.
reason-no-permission = You don’t have permission.
reason-not-found = It’s no longer here.
reason-too-large = There isn’t enough memory.
reason-damaged = It’s damaged, or it has changed since it was opened.
reason-disk-full = There isn’t enough space on the drive.
reason-clipboard = Another program is using the clipboard. Try again in a moment.
reason-unknown = Windows couldn’t do it. Try again in a moment.

image-fit = Fit
image-fit-name = Fit to window
image-actual-size = Actual size
image-zoom-out = Zoom out
image-zoom-in = Zoom in
image-zoom = Zoom
image-percentage = { $percent }%

menu-more = More
menu-open = Open…
menu-print = Print…
menu-settings = Settings

settings-title = Settings
settings-theme = Theme
theme-light = Light
theme-dark = Dark
theme-system = System
settings-accent = Accent colour
accent-teal = Teal
accent-blue = Blue
accent-violet = Violet
accent-magenta = Magenta
accent-red = Red
accent-orange = Orange
accent-olive = Olive
accent-green = Green
accent-graphite = Graphite
accent-custom = Custom colour
accent-windows = Use Windows accent colour
colour-shade = Saturation and brightness
colour-shade-value = Saturation { $saturation }%, brightness { $brightness }%
colour-hue = Hue
colour-code = Colour code
settings-language = Language
language-system = System
# Each language has its own name in both files.
language-spanish = Español
language-english = English
settings-background = Background
background-keep = Keep Leview in the background
background-explanation = Your files open sooner. Leview starts with Windows, without showing any window, and stays ready after you close its windows. It uses some memory all that time. To stop it, turn this off.
background-not-added = Windows couldn’t be told to start Leview. Turn this off and on again to retry.
background-not-removed = Windows couldn’t be told to stop starting Leview. Turn this on and off again to retry.
settings-history = Video history
history-remember = Remember where I left long videos
history-explanation = Videos of 10 minutes or more. Kept only on this computer.
history-clear = Clear history
history-cleared = History cleared
history-not-cleared = The history couldn’t be cleared. Try again in a moment.
settings-about = About
about-maker = Made by Servaltek
about-licences = Third-party licences
licences-back = Back to settings
licences-intro = Leview includes work by other people. Select a component to read its licence.

# What Windows says about Leview in its settings and in "Open with".
application-description = Free application that opens images, videos and music, made by Servaltek

settings-default = Default application
family-images = Images
family-videos = Videos
family-music = Music
default-count = { $ours } of { $all } open with Leview
default-format-ours = { $format }: opens with Leview
default-format-other = { $format }: opens with another application
default-everything = Leview opens every format it supports.
default-open = Open Windows Settings
# “Set default” is the button that Windows shows after choosing an application for a type of file. Windows
# has one for all the types of an application only for browsers.
default-how = On the page that opens, select a file type, such as .jpg, then Leview and “Set default”. Windows only lets you make this choice there, one type at a time.
default-how-general = On the page that opens, search for Leview and select it. Then select a file type, such as .jpg, then Leview and “Set default”. Windows only lets you make this choice there, one type at a time.

offer-title = Open your files with Leview?
offer-text = Images, videos and music would open in Leview with a double click. Windows needs you to confirm it:
offer-step-own = Windows Settings will open on Leview’s page.
offer-step-general = Windows Settings will open on the list of applications.
offer-step-search = Search for Leview and select it.
offer-step-type = Select a file type, such as .jpg, then Leview and “Set default”.
offer-step-back = Do the same with the other types you want, and come back here.
offer-drawing = In Windows Settings, the button to select after choosing Leview for a file type
offer-drawing-general = In Windows Settings, the box to search for Leview, and the button to select after choosing it for a file type
offer-set-default = Set default
offer-once = This offer won’t appear again. You can do it later from Settings.
offer-not-now = Not now
offer-done-title = Leview now opens your files
offer-some-title = Leview opens some of your files
offer-none-title = Leview isn’t the default yet
offer-ours = Open with Leview
offer-other = Another application
offer-later = You can change it whenever you like from Settings.
offer-done = Done
offer-again = Try again
offer-close = Close

# The information panel.
info-title = Information
info-close = Close panel
info-name = Name
info-folder = Folder
info-size = Size on disk
info-dimensions = Dimensions
info-pages = Pages
info-format = Format
info-colour-depth = Colour depth
info-created = Created
info-modified = Modified
info-photo = Photo
info-taken = Date taken
info-camera = Camera
info-lens = Lens
info-aperture = Aperture
info-exposure = Exposure
info-iso = ISO
info-focal-length = Focal length
info-coordinates = Coordinates
info-map = See on a map
info-duration = Duration
info-container = Container
info-resolution = Resolution
info-frame-rate = Frame rate
info-video-codec = Video codec
info-total-bit-rate = Total bit rate
info-recording = Recording
info-recording-date = Date
info-device = Device
info-location = Location
info-audio = Audio
info-subtitles = Subtitles
info-codec = Codec
info-channels = Channels
info-sample-rate = Sample rate
info-bit-rate = Bit rate
info-song = Song
info-song-title = Title
info-artist = Artist
info-album = Album
info-album-artist = Album artist
info-track = Track
info-year = Year
info-genre = Genre
info-all = All metadata
info-copy = Copy
info-selection = Selection
info-pixels = { $width } × { $height } px
info-pages-count = { $count } (showing the first)
info-bits = { $count ->
    [one] { $count } bit
   *[other] { $count } bits
}
info-frames = { $count } fps
info-mono = Mono
info-stereo = Stereo
info-channel-count = { $count ->
    [one] { $count } channel
   *[other] { $count } channels
}
info-track-name = { $number } · { $language }
info-no-language = No language
# What a screen reader says of each detail.
info-detail = { $name }: { $value }

shortcut-info = I
shortcut-copy = Ctrl+C
shortcut-delete = Delete

# Saving an image.
file-save-as = Save as
save-title = Save image
save-name = Name
save-folder = Folder
save-change-folder = Change…
save-format = Format
save-quality = Quality
save-smaller = Smaller file
save-better = Better quality
save-size = About { $size }
save-size-pending = Calculating the size…
save-size-unknown = The size isn’t known
save-width = Width
save-height = Height
save-pixels = px
save-locked = Proportion locked
save-unlocked = Proportion unlocked
save-original-size = Original: { $width } × { $height } px
save-edited-size = With your edits: { $width } × { $height } px
save-replace = Replace original…
save-copy = Save as copy
save-saving = Saving…
save-preparing = Preparing the image…
# What goes between brackets after the name of the original.
save-mark-edited = edited
save-mark-copy = copy
save-name-letters = A file name can’t contain \ / : * ? " < > |
save-name-empty = Write a name.
save-name-device = Windows keeps this name for itself. Choose another one.
save-name-long = This name is too long.
save-name-original = This is the name of the original. Choose another one.
save-folder-wrong = Write the whole path of a folder, such as C:\Pictures.
save-sides-wrong = Each side can have from 1 to { $side } px, and the whole picture up to { $megapixels } megapixels.
save-notices = Notices
save-white = { $format } has no transparency. Transparent areas will become white.
save-one-frame = Only the frame shown will be saved, without the animation.
save-one-page = Only the page shown will be saved, without the others.
save-fewer-bits = The original has { $bits } bits per channel. What is saved will have 8.
save-stretched = The picture will be stretched: width and height no longer match the original.
# A photo of a phone can have these besides its picture.
save-without-video = This photo has a short video. What is saved will have only the picture.
save-without-hdr = This photo has HDR data, which makes it brighter on some screens. What is saved won’t have it.
save-without-depth = This photo has a depth map, which some programs use to blur the background. What is saved won’t have it.
save-no-metadata = { $format } keeps no metadata, such as the date, the camera or the place.
save-less-metadata = Some metadata of the original won’t be saved.
save-no-replace-format = The original can’t be replaced because Leview opens { $format } files but can’t write them.
save-no-replace-pages = The original can’t be replaced because its other pages would be lost.
save-no-replace-animation = The original can’t be replaced because its animation would be lost.
save-no-replace-layers = The original can’t be replaced because its layers would be lost.
save-no-replace-channels = The original can’t be replaced because it has channels that aren’t shown, and they would be lost.
save-no-replace-pictures = The original can’t be replaced because it has other pictures that aren’t shown, and they would be lost.
save-no-replace-other = To replace the original, choose { $format }, which is its format.
save-exists-title = That name is already in use
save-exists-text = There is already a file called { $name } in this folder. Do you want to overwrite it?
save-exists-other = Choose another name
save-exists-accept = Overwrite
save-replace-title = Replace { $name }?
save-replace-edited = The original will be overwritten with your edits. You can’t undo this.
save-replace-text = The original will be overwritten. You can’t undo this.
save-replace-changed = The file has changed since you opened it, and those changes will be lost too.
save-replace-video = Its short video will be lost too.
save-replace-hdr = Its HDR data, which makes it brighter on some screens, will be lost too.
save-replace-depth = Its depth map, which some programs use to blur the background, will be lost too.
save-replace-accept = Replace original
save-failed-title = The image wasn’t saved
save-failed-disk-full = Drive { $drive } is full. Free some space or choose another folder.
save-failed-no-permission = You don’t have permission to write in this folder. Choose another one.
save-failed-no-permission-original = You don’t have permission to change { $name }. Save a copy instead.
save-failed-in-use = Another program is using { $name }. Close it there and try again.
save-failed-not-found = This folder isn’t there. Choose another one.
save-failed-memory = There isn’t enough memory for this picture. Try a smaller size.
save-failed-changed = The image has changed since you opened it. Open it again to save it.
save-failed-unknown = Leview couldn’t write the file. Try again in a moment.
save-failed-edits = Your edits are still here and the original hasn’t changed.
save-failed-original = The original hasn’t changed.
save-failed-editing = Back to editing
save-failed-close = Close
save-failed-folder = Choose another folder
save-failed-again = Try again
# Windows failed halfway and could not undo it.
save-aside-text = Windows moved { $name } aside and couldn’t put it back. The file that was there is now called { $old }, and the new image { $new }. Both are in the same folder: rename the one you want to { $name }.
save-unsure-text = Windows failed while it was replacing { $name }, and Leview couldn’t check how the files were left. If the file that was there isn’t in its place, it is in the same folder as { $old }. The new image is there as { $new }.
save-closing-title = Still saving
save-closing-text = Closing now would cancel the save. The original won’t change either way.
save-closing-replace = Closing now would cancel the save, and the original would stay as it was.
save-closing-edits = Closing now would cancel the save and discard your edits. The original won’t change either way.
save-closing-replace-edits = Closing now would cancel the save and discard your edits, and the original would stay as it was.
save-closing-cancel = Cancel save and close
save-closing-wait = Wait
copy-saved = Copy saved
copy-saved-leftover = Copy saved. The file it replaced couldn’t be deleted and is still in the folder as { $name }.
original-replaced = { $name } was replaced
original-replaced-leftover = { $name } was replaced. Its old version couldn’t be deleted and is still in the folder as { $old }.
saved-exposed = { $name } was saved, but it may still have a small copy of what you hid, which couldn’t be deleted. Before sharing it, save it with another name.
# It follows the one before.
saved-exposed-leftover = The file it replaced couldn’t be deleted and is still in the folder as { $name }.

shortcut-save = Ctrl+S
shortcut-save-frame = Ctrl+Shift+S
shortcut-print = Ctrl+P

# Editor of an image
edit-name = Edit
edit-animated = Animated images can’t be edited
edit-failed = { $name } couldn’t be edited.
print-failed = { $name } couldn’t be printed.
edit-not-drawn = The last change couldn’t be shown. What you see isn’t what would be saved.
edit-undo = Undo
edit-redo = Redo
edit-leave = Leave
edit-save = Save
edit-unsaved = Not saved
edit-tools = Tools
edit-crop = Crop
edit-rotate = Rotate
edit-adjust = Adjust
edit-proportion = Proportion
edit-free = Free
edit-original = Original
edit-1-1 = 1:1
edit-4-3 = 4:3
edit-3-2 = 3:2
edit-16-9 = 16:9
edit-size = Resulting size
edit-size-value = { $width } × { $height } px
edit-reset = Reset
edit-apply = Apply crop
edit-frame = Crop frame
edit-frame-help = The arrows move the frame. With Shift, they change its size.
edit-turn = Turn 90°
edit-left = Left
edit-right = Right
edit-flip = Flip
edit-across = Horizontally
edit-down = Vertically
edit-straighten = Straighten
edit-reset-straighten = Reset straighten
edit-angle = { $angle }°
edit-brightness = Brightness
edit-contrast = Contrast
edit-saturation = Saturation
edit-reset-brightness = Reset brightness
edit-reset-contrast = Reset contrast
edit-reset-saturation = Reset saturation
edit-draw = Draw
edit-text = Text
edit-shapes = Shapes
edit-pixelate = Pixelate
edit-pixelate-help = Drag over the area to hide.
edit-strength = Strength
edit-area = Pixelated area
edit-shape = Shape
edit-rectangle = Rectangle
edit-ellipse = Ellipse
edit-triangle = Triangle
edit-line = Line
edit-arrow = Arrow
edit-stroke = Stroke
edit-text-name = Text: { $text }
edit-style = Style
edit-outline = Outline
edit-solid = Solid
edit-colour = Colour
edit-white = White
edit-black = Black
edit-red = Red
edit-orange = Orange
edit-yellow = Yellow
edit-green = Green
edit-blue = Blue
edit-purple = Purple
edit-thickness = Thickness
edit-outline-thickness = Outline thickness
edit-opacity = Opacity
edit-pixels = { $pixels } px
edit-font = Font
edit-letter-size = Size
edit-bold = Bold
edit-italic = Italic
edit-bold-letter = B
edit-italic-letter = I
edit-to-front = Bring to front
edit-to-back = Send to back
edit-delete = Delete { $object }
edit-stroke-inside = stroke
edit-text-inside = text
edit-rectangle-inside = rectangle
edit-ellipse-inside = ellipse
edit-triangle-inside = triangle
edit-line-inside = line
edit-arrow-inside = arrow
edit-area-inside = area
edit-canvas = Picture
edit-new-text-help = Enter writes a text in the middle of what is seen.
edit-new-shape-help = Enter puts a shape in the middle of what is seen.
edit-new-area-help = Enter pixelates an area in the middle of what is seen.
edit-object-help = The arrows move it. With Shift they change its size, and with Alt they turn it. Delete takes it away.
edit-line-help = The arrows move it. With Shift they move its end. Delete takes it away.
edit-area-help = The arrows move it. With Shift they change its size. Delete takes it away.
edit-leave-title = Save your changes?
edit-leave-text = { $name } has edits you haven’t saved.
edit-leave-stay = Stay
edit-leave-discard = Discard
edit-leave-save = Save…
# Windows shows it when the session is about to end.
session-working = { $name } is still being saved or printed.
shortcut-edit = E
shortcut-undo = Ctrl+Z
shortcut-redo = Ctrl+Y

# Printing. The names of the printers are those of Windows.
print-title = Print
print-preview = Preview
print-printer = Printer
print-copies = Copies
print-copies-wrong = Write a number from 1 to { $most }.
print-orientation = Orientation
print-portrait = Portrait
print-landscape = Landscape
print-size = Size
print-fit = Fit to page
print-actual = Actual size
print-accept = Print
print-close = Close
print-cut = At its actual size the picture is larger than the paper. Only the centre will be printed.
print-no-printer = No printer is available.
print-no-printer-help = Add or connect a printer in Windows, then try again.
print-offline = The printer isn’t connected. It will print when it is.
print-paused = The printer is paused. It will print when you resume it in Windows.
print-no-paper = The printer has no paper.
print-stuck = The printer needs your attention.
print-sending = Sending to the printer…
print-waiting = Waiting for the picture before this one to be sent to the printer…
print-asking = The printer is asking you something in its own window…
print-needs-user = The printer needs to ask you something. Come back to this window.
print-needs-front = The printer needs to ask you something. Press Show to see it.
print-show = Show
print-leaving = The window will close when the printer has everything. Close it again to stop printing.
print-sent = Sent to { $printer }
# It is followed by a reason.
print-not-sent = { $printer } couldn’t print the picture.
print-gone = The printer is no longer available.
print-no-service = The printing service of Windows isn’t running.
print-no-room = There isn’t enough memory or space on the drive.
print-no-folder = The folder for the file isn’t there.
print-no-answer = The printer didn’t say why. Check it in Windows and try again.
print-crashed = The printer’s driver, made by its manufacturer, stopped working.
print-silent = The printer’s driver, made by its manufacturer, isn’t answering.

# Editing a video
trim-title = Edit video
trim-song-title = Edit song
trim-options = Cut, rotate and sound
trim-range = Selected range
trim-start = Start
trim-end = End
trim-position = Current position
trim-help = Drag the ends of the timeline, or set the start and the end where playback is now.
trim-cut = Cut
trim-quick = Quick
trim-exact = Exact
trim-quick-help = Takes seconds and keeps the quality.
trim-exact-help = Starts and ends exactly where you marked. Takes longer.
trim-earlier = It will start at { $time }, slightly before your mark.
trim-turn-slow = To turn this video, its picture has to be compressed again. Saving takes longer.
trim-mute = Remove sound
trim-play = Play selection
trim-preparing = Preparing to save…
trim-playing = Playing selection
trim-selected = Selected
trim-selected-text = Selected: { $start } – { $end }, { $length }
trim-start-here = Start here
trim-end-here = End here
trim-no-length = This video can’t be edited because its length isn’t known or is too short
trim-song-no-length = This song can’t be edited because its length isn’t known or is too short
film-title = Save video
film-song-title = Save song
# Goes in brackets after the name of the original: Bay crossing (trimmed).mp4
film-mark-trimmed = trimmed
film-mark-edited = edited
film-earlier = Quick cut: the copy will start at { $start }, slightly before { $chosen }.
film-format-unwritable = The copy will be { $to }, because Leview can’t write { $from }. For the same reason the original can’t be replaced.
film-only-copy = This file can only be saved as a copy. The original can’t be replaced.
film-format-picture = The copy will be { $to }, because its picture has to be compressed again and { $from } can’t hold it then. For the same reason the original can’t be replaced.
film-format-codec = The copy will be { $to }, because Leview can’t write this kind of picture in { $from }. For the same reason the original can’t be replaced.
film-song-format-codec = The copy will be { $to }, because Leview can’t write this kind of sound in { $from }. For the same reason the original can’t be replaced.
film-compressed = The picture will be compressed again to turn it. It takes longer, and some quality is lost.
film-sound-compressed = The sound will be compressed again, because { $format } can’t have it as it is. Some quality is lost.
film-lost-one = One track can’t be kept: { $tracks }.
film-lost-many = { $count } tracks can’t be kept: { $tracks }.
# subtitles “English (forced)”
film-lost-named = { $kind } “{ $name }”
# Such as “Album artist, Composer”.
film-lost-tags = { $format } has no place for some details of this song: { $tags }.
film-lost-tags-more = { $format } has no place for some details of this song: { $tags } and { $count } more.
film-lost-picture = picture
film-lost-cover = cover
film-lost-sound = sound
film-lost-subtitles = subtitles
film-lost-file = attached file
film-lost-data = camera data
film-no-replace-lost = The original can’t be replaced because what isn’t kept would be lost.
film-replace-cut = The original will be overwritten and the parts you cut will be lost. You can’t undo this.
film-replace-cut-sound = The original will be overwritten, and the parts you cut and the sound will be lost. You can’t undo this.
film-replace-sound = The original will be overwritten and its sound will be lost. You can’t undo this.
film-replace-turn = The original will be overwritten with the turned video. You can’t undo this.
film-replace-tags = These details will be lost too: { $tags }.
film-replace-tags-more = These details will be lost too: { $tags } and { $count } more.
film-cancelled = Save cancelled. No file was left behind.
film-failed-title = The video wasn’t saved
film-failed-memory = There isn’t enough memory for this video. Close other programs and try again.
film-failed-damaged = Part of the video can’t be read. Choose another part of it and try again.
film-failed-changed = The video has changed since you opened it. Open it again to edit it.
film-song-failed-title = The song wasn’t saved
film-song-failed-memory = There isn’t enough memory for this song. Close other programs and try again.
film-song-failed-damaged = Part of the song can’t be read. Choose another part of it and try again.
film-song-failed-changed = The song has changed since you opened it. Open it again to edit it.
film-failed-edits = Your selection is still here and the original hasn’t changed.
film-aside-text = Windows moved { $name } aside and couldn’t put it back. The file that was there is now called { $old }, and the new video { $new }. Both are in the same folder: rename the one you want to { $name }.
film-unsure-text = Windows failed while it was replacing { $name }, and Leview couldn’t check how the files were left. If the file that was there isn’t in its place, it is in the same folder as { $old }. The new video is there as { $new }.
film-song-aside-text = Windows moved { $name } aside and couldn’t put it back. The file that was there is now called { $old }, and the new song { $new }. Both are in the same folder: rename the one you want to { $name }.
film-song-unsure-text = Windows failed while it was replacing { $name }, and Leview couldn’t check how the files were left. If the file that was there isn’t in its place, it is in the same folder as { $old }. The new song is there as { $new }.

# New versions. The name of the version is such as 1.1
settings-updates = Updates
update-daily = Check for updates once a day
update-check = Check now
update-checking = Checking…
update-check-failed = Couldn’t check. Look at your connection and try again.
update-none = Leview is up to date
update-off = Leview won’t connect to the internet by itself
update-last-today = Last checked today
update-last = Last checked: { $date }
update-available = Leview { $version } is available
update-accept = Update
update-to = Update to Leview { $version }
update-downloading = Downloading Leview { $version }
update-again = Try again
update-failed = The update couldn’t be downloaded. Leview keeps working as before.
update-discarded = The update was discarded because it couldn’t be verified. Leview keeps working as before.
# It is not in the design.
update-not-installed = The update couldn’t be installed. Leview keeps working as before.
update-unsaved-title = Save your changes before updating?
update-unsaved-text = Leview has to restart to install version { $version }. { $name } has edits you haven’t saved.
update-later = Update later
update-discard = Discard and update
# Neither are these.
update-working-title = Wait for this before updating?
update-working-text = Leview has to restart to install version { $version }, and it is still working on { $name }.
update-working-wait = Update when it ends
update-agreed-title = Ready to update
update-agreed-text = The edits of { $name } will be discarded when Leview restarts. Another window still has something to ask you.
update-ending-title = Updating Leview
update-ending-text = Leview is about to restart. Your windows will come back.
