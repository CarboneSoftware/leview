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
