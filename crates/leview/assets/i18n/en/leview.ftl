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

shortcut-play = Space
shortcut-mute = M
shortcut-full-screen = F11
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
