//! Editing a video, without any file nor player.

use gpui::{Modifiers, MouseButton, Pixels, Point, TestAppContext, VisualContext, point, px, size};
use leview_core::export_plan::{Contents, Stream, StreamKind};
use leview_core::formats::FormatId;
use leview_core::ipc::{MediaCommand, MediaEvent, MediaInfo, PlayState, VideoInfo};
use leview_win::file::FileId;

use super::frame_tests::{Window, open, open_in};
use super::*;
use crate::i18n::Language;
use crate::saving::Saved;
use crate::ui::testing::{announced, assert_announced, assert_tooltip, can_press, focused};
use crate::windows::MIN_SIZE;

const NAME: &str = "Bay crossing.mp4";

fn stream(index: u32, kind: StreamKind, codec: &str) -> Stream {
    let is_picture = kind == StreamKind::Video;
    Stream {
        index,
        kind,
        codec: codec.to_owned(),
        size: if is_picture { [1920, 1080] } else { [0, 0] },
        channels: if kind == StreamKind::Audio { 2 } else { 0 },
        sample_rate: 48_000,
        is_default: true,
        ..Stream::default()
    }
}

fn contents(format: FormatId, extension: &str) -> Contents {
    Contents {
        format,
        extension: extension.to_owned(),
        bytes: Some(1_000_000),
        start_us: 0,
        streams: vec![
            stream(0, StreamKind::Video, "h264"),
            stream(1, StreamKind::Audio, "aac"),
        ],
        has_chapters: false,
        has_phone_tags: false,
        recorded: None,
        tags: Vec::new(),
    }
}

/// The video of ten minutes is being edited, at 4:00.9.
fn editing(cx: &mut TestAppContext) -> Window<'_> {
    editing_with(contents(FormatId::Mp4, "mp4"), Language::English, cx)
}

fn editing_with(contents: Contents, language: Language, cx: &mut TestAppContext) -> Window<'_> {
    let mut window = open_in(language, cx);
    {
        let mut saver = window.saver.lock().unwrap();
        saver.contents = Some(contents);
        saver.there = vec![(NAME, FileId::with_number(7))];
    }
    window.press("e");
    assert!(window.sees("trim"));
    window.told();
    window
}

impl Window<'_> {
    fn wait(&mut self, milliseconds: u64) {
        let executor = self.cx.executor();
        executor.advance_clock(Duration::from_millis(milliseconds));
        self.cx.run_until_parked();
    }

    fn time(&mut self, ms: u64) {
        self.say(News::Arrived);
        self.say(News::Event(MediaEvent::Time { ms }));
    }

    fn turned(&mut self, paused: bool, ended: bool) {
        self.say(News::Event(MediaEvent::State(PlayState {
            paused,
            ended,
            buffering: false,
        })));
    }

    /// Keeps from 0:12 to 0:25 with the buttons, which leaves it at 0:25.
    fn trim(&mut self) {
        self.time(12_000);
        self.click("trim-start-here");
        self.time(25_000);
        self.click("trim-end-here");
        self.wait(200);
        self.told();
    }

    fn middle(&mut self, id: &'static str) -> Point<Pixels> {
        self.cx.run_until_parked();
        self.cx.debug_bounds(id).unwrap().center()
    }

    /// Leaves the pointer there for long enough to see a tooltip.
    fn move_to(&mut self, place: Point<Pixels>) {
        self.cx
            .simulate_mouse_move(place, None, Modifiers::default());
        self.wait(1_000);
    }

    fn selected(&mut self) -> String {
        let said = announced(self.cx);
        let selected = |(role, text): &(String, String)| {
            role == "Status" && (text.starts_with("Selected: ") || text.starts_with("Tramo: "))
        };
        said.into_iter().find(selected).unwrap().1
    }

    /// The player that opened last has the video on screen.
    fn load(&mut self) {
        self.say(News::Event(MediaEvent::Loaded(MediaInfo {
            duration_ms: Some(600_000),
            video: Some(VideoInfo {
                width: 40,
                height: 30,
                rotation: 0,
                fps: None,
            }),
            tracks: Vec::new(),
        })));
        self.say(News::Event(MediaEvent::FirstFrame));
    }

    fn opened(&self) -> usize {
        self.players.borrow().len()
    }
}

/// FR-29/AC-1.
#[gpui::test]
fn the_handles_choose_what_is_kept_and_the_picture_follows(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    assert_eq!(window.selected(), "Selected: 0:00.0 – 10:00.0, 10:00.0");
    assert!(!can_press(window.cx, "Save"));
    assert!(!can_press(window.cx, "Play selection"));

    let rail = window.cx.debug_bounds("trim").unwrap();
    let (left, width) = (rail.left() + px(14.0), rail.size.width - px(28.0));
    let at = |part: f32| point(left + width * part, rail.center().y);
    let from = window.middle("trim-start");
    window
        .cx
        .simulate_mouse_down(from, MouseButton::Left, Modifiers::default());
    let grip = from.x - left;
    for part in [0.1, 0.2] {
        let to = at(part) + point(grip, px(0.0));
        window
            .cx
            .simulate_mouse_move(to, Some(MouseButton::Left), Modifiers::default());
    }
    let to = at(0.2) + point(grip, px(0.0));
    window
        .cx
        .simulate_mouse_up(to, MouseButton::Left, Modifiers::default());
    assert_eq!(window.selected(), "Selected: 2:00.0 – 10:00.0, 8:00.0");
    let told = window.told();
    assert_eq!(
        told,
        [
            MediaCommand::Seek {
                ms: 60_000,
                exact: false
            },
            MediaCommand::Seek {
                ms: 120_000,
                exact: false
            },
            MediaCommand::Seek {
                ms: 120_000,
                exact: true
            },
        ]
    );
    // All of it is one step.
    window.press("ctrl-z");
    assert_eq!(window.selected(), "Selected: 0:00.0 – 10:00.0, 10:00.0");
    window.press("ctrl-y");
    assert_eq!(window.selected(), "Selected: 2:00.0 – 10:00.0, 8:00.0");

    // Only to press a handle moves nothing.
    window.told();
    window.click("trim-end");
    assert_eq!(window.told(), []);
    // The rest of the timeline goes to that point.
    window.cx.simulate_click(at(0.5), Modifiers::default());
    assert_eq!(window.selected(), "Selected: 2:00.0 – 10:00.0, 8:00.0");
    assert_announced(window.cx, "Label", "Current position: 5:00.0");
}

/// FR-29/AC-1, with the keyboard.
#[gpui::test]
fn the_ends_are_set_where_playback_is_or_with_the_arrows(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    window.click("trim-start-here");
    assert_eq!(window.selected(), "Selected: 4:00.9 – 10:00.0, 5:59.1");
    window.time(300_250);
    window.click("trim-end-here");
    assert_eq!(window.selected(), "Selected: 4:00.9 – 5:00.2, 0:59.3");

    while focused(window.cx) != "Start" {
        window.press("tab");
    }
    window.press("right right shift-right left");
    assert_eq!(window.selected(), "Selected: 4:02.0 – 5:00.2, 0:58.2");
    // The arrows are of the handle, and not of the video.
    let last = window.told().pop();
    let exact = MediaCommand::Seek {
        ms: 242_000,
        exact: true,
    };
    assert_eq!(last, Some(exact));
    // It never goes past the other one.
    window.press("end");
    assert_eq!(window.selected(), "Selected: 5:00.1 – 5:00.2, 0:00.1");
    window.press("home");
    assert_eq!(window.selected(), "Selected: 0:00.0 – 5:00.2, 5:00.2");
}

/// FR-29/AC-1.
#[gpui::test]
fn only_what_is_kept_is_played(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    window.trim();
    window.click("trim-play");
    let start = MediaCommand::Seek {
        ms: 12_000,
        exact: true,
    };
    assert_eq!(window.told(), [start, MediaCommand::Play]);
    assert_announced(window.cx, "Button", "Playing selection");
    window.turned(false, false);
    window.time(24_900);
    assert_eq!(window.told(), []);
    window.time(25_010);
    let end = MediaCommand::Seek {
        ms: 25_000,
        exact: true,
    };
    assert_eq!(window.told(), [MediaCommand::Pause, end]);
    assert_announced(window.cx, "Button", "Play selection");

    // Who goes somewhere else in the meantime sees the rest.
    window.click("trim-play");
    window.press("right right right");
    assert_announced(window.cx, "Button", "Play selection");
    window.time(30_000);
    assert!(!window.told().contains(&MediaCommand::Pause));
}

/// FR-29/AC-2: the start of a quick cut is known before saving.
#[gpui::test]
fn a_quick_cut_says_where_it_starts(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    assert!(!window.sees("trim-cut"));
    window.trim();
    let text = "It will start at 0:10.0, slightly before your mark.";
    assert!(window.says(text));
    assert_eq!(window.saver.lock().unwrap().keys, [12_000_000]);
    window.press("ctrl-s");
    assert_announced(window.cx, "Dialog", "Save video");
    assert!(window.says("Quick cut: the copy will start at 0:10.0, slightly before 0:12.0."));
    window.press("escape");

    window.click("trim-exact");
    assert!(!window.says(text));
    window.press("ctrl-s");
    assert!(!window.sees("film-earlier"));
    window.press("enter");
    let film = window.saver.lock().unwrap().films.pop().unwrap();
    assert_eq!(
        (film.plan.start_us, film.plan.length_us),
        (12_000_000, 13_000_000)
    );
    assert!(
        film.plan
            .tracks
            .iter()
            .any(|(_, action)| { matches!(action, leview_core::export_plan::Action::Encode(_)) })
    );
}

/// P17/AC-6: E, two buttons with playback already where it has to be, Save and Enter.
#[gpui::test]
fn a_copy_is_saved_in_few_steps_and_shown(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    window.trim();
    window.press("ctrl-s");
    window.press("enter");
    assert_eq!(window.saved(), ["Bay crossing (trimmed).mp4 film free"]);
    assert_eq!(window.opened(), 2, "another player has the copy");
    window.load();
    assert!(!window.sees("trim"));
    assert!(window.says("Copy saved"));
    assert!(window.sees("file-notice-show"));
    assert_eq!(
        window.cx.window_title().as_deref(),
        Some("Bay crossing (trimmed).mp4 - Leview")
    );
    assert!(!window.told().iter().any(|command| {
        matches!(
            command,
            MediaCommand::Rotate { .. } | MediaCommand::Mute { .. }
        )
    }));
}

/// Who presses Save before the start of the copy is known does not press it again.
#[gpui::test]
fn a_save_waits_until_it_is_known_where_it_starts(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    window.click("trim-start-here");
    window.press("ctrl-s");
    assert!(!window.sees("dialog-accept"));
    assert_announced(window.cx, "Status", "Preparing to save…");
    window.wait(200);
    assert!(window.sees("dialog-accept") && !window.sees("trim-preparing"));
    window.press("escape");
    // Who changes something else in the meantime, or presses Escape, does not want it any more.
    for (keys, ms) in [("ctrl-z", 3_000), ("escape", 5_000)] {
        window.time(ms);
        window.click("trim-start-here");
        window.press("ctrl-s");
        assert!(window.sees("trim-preparing"));
        window.press(keys);
        assert!(!window.sees("trim-preparing"));
        window.wait(200);
        assert!(!window.sees("dialog-accept"));
    }
}

/// FR-30: it is seen and heard as it would be saved.
#[gpui::test]
fn turning_and_silencing_are_seen_in_the_player(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    window.click("turn-right");
    window.click("turn-right");
    window.click("turn-left");
    let turned = |degrees| MediaCommand::Rotate { degrees };
    assert_eq!(window.told(), [turned(90), turned(180), turned(90)]);
    window.click("trim-mute");
    assert_eq!(window.told(), [MediaCommand::Mute { value: true }]);
    // The volume of the user is another thing.
    window.press("m m");
    assert!(!window.told().contains(&MediaCommand::Mute { value: false }));
    window.press("ctrl-z ctrl-z");
    let unmuted = MediaCommand::Mute { value: false };
    assert_eq!(window.told(), [unmuted.clone(), turned(180)]);
    window.press("ctrl-y ctrl-y");
    window.told();

    window.press("ctrl-s enter");
    assert_eq!(window.saved(), ["Bay crossing (edited).mp4 film free"]);
    let film = window.saver.lock().unwrap().films.pop().unwrap();
    // The picture is as it was (P17/AC-4) and there is no sound.
    use leview_core::export_plan::Action;
    assert_eq!(film.plan.tracks, [(0, Action::Copy), (1, Action::Drop)]);
}

#[gpui::test]
fn leaving_puts_the_player_as_it_was(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    window.click("turn-left");
    window.click("trim-mute");
    window.told();
    window.click("edit-leave");
    assert_announced(window.cx, "Dialog", "Save your changes?");
    window.click("dialog-other");
    assert!(!window.sees("trim") && window.sees("play"));
    assert_eq!(
        window.told(),
        [
            MediaCommand::Rotate { degrees: 0 },
            MediaCommand::Mute { value: false }
        ]
    );
    // Without edits there is nothing to ask.
    window.press("e");
    window.click("edit-leave");
    assert!(!window.sees("trim") && !window.sees("dialog-accept"));
}

/// The original is let go of before it is replaced, and is open again only if it was not.
#[gpui::test]
fn replacing_asks_and_lets_go_of_the_original(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    window.trim();
    window.saver.lock().unwrap().hold = true;
    window.press("ctrl-s");
    window.click("save-replace");
    assert_announced(window.cx, "Dialog", "Replace Bay crossing.mp4?");
    assert!(!is_let_go(&window));
    window.click("dialog-accept");
    assert!(is_let_go(&window));
    assert_eq!(window.saved(), ["Bay crossing.mp4 film replace"]);

    // FR-29/AC-4.
    window.saver.lock().unwrap().tell(42);
    assert_announced(window.cx, "ProgressIndicator", "Saving…");
    window.click("dialog-cancel");
    assert!(window.saver.lock().unwrap().is_cancelled());
    window.saver.lock().unwrap().end(Saved::Cancelled);
    assert!(window.says("Save cancelled. No file was left behind."));
    assert!(window.sees("trim"));
    assert_eq!(window.opened(), 2);
    assert_eq!(window.selected(), "Selected: 0:12.0 – 0:25.0, 0:13.0");
    let told = window.told();
    let is_there = |command: &MediaCommand| {
        matches!(
            command,
            MediaCommand::Load {
                paused: true,
                start_ms: 25_000,
                ..
            }
        )
    };
    assert!(told.iter().any(is_there), "{told:?}");

    window.load();
    window.press("ctrl-s");
    window.click("save-replace");
    window.click("dialog-accept");
    window.saver.lock().unwrap().end(Saved::DONE);
    assert!(!window.sees("trim"));
    assert_eq!(window.opened(), 3);
    window.load();
    assert!(window.says("Bay crossing.mp4 was replaced"));
}

/// Nobody is asked to lose what would not be lost.
#[gpui::test]
fn a_video_that_has_changed_is_not_replaced(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    window.trim();
    let refused = |window: &mut Window| {
        assert_announced(window.cx, "Dialog", "The video wasn’t saved");
        let text = "The video has changed since you opened it. Open it again to edit it.";
        assert_announced(window.cx, "Label", text);
        window.press("enter");
        assert!(window.sees("trim") && !window.sees("dialog-accept"));
    };
    // Before asking.
    let there = |number| vec![("Bay crossing.mp4", FileId::with_number(number))];
    window.saver.lock().unwrap().there = there(8);
    window.press("ctrl-s");
    window.click("save-replace");
    refused(&mut window);
    assert!(!is_let_go(&window));
    assert_eq!(window.opened(), 1);
    assert_eq!(window.saved(), [""; 0]);

    // While it was being saved, when the player has already let go of it.
    window.saver.lock().unwrap().there = there(7);
    window.saver.lock().unwrap().ending = Some(Ok(Saved::Taken(FileId::with_number(8))));
    window.press("ctrl-s");
    window.click("save-replace");
    assert_announced(window.cx, "Dialog", "Replace Bay crossing.mp4?");
    window.click("dialog-accept");
    refused(&mut window);
    assert_eq!(window.saved(), ["Bay crossing.mp4 film replace"]);
    assert_eq!(window.opened(), 2, "the video is open again");
}

/// Whether nobody plays the video any more.
fn is_let_go(window: &Window<'_>) -> bool {
    window.players.borrow().last().unwrap().news.is_closed()
}

/// The edits are shown again by the player that takes the place of the one that was let go of.
#[gpui::test]
fn a_failed_replacement_goes_on_editing(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    window.click("turn-right");
    window.click("trim-mute");
    window.press("ctrl-s");
    window.fails(ErrorKind::InUse);
    window.click("save-replace");
    window.click("dialog-accept");
    assert_announced(window.cx, "Dialog", "The video wasn’t saved");
    let mut said = announced(window.cx).into_iter();
    assert!(said.any(|(_, text)| {
        text == "Your selection is still here and the original hasn’t changed."
    }));
    assert_eq!(window.opened(), 1);
    window.click("dialog-cancel");
    assert_eq!(window.opened(), 2);
    let told = window.told();
    assert!(told.contains(&MediaCommand::Rotate { degrees: 90 }));
    assert!(told.contains(&MediaCommand::Mute { value: true }));
    window.load();
    assert!(window.sees("trim") && can_press(window.cx, "Save"));
}

/// FR-29/AC-8.
#[gpui::test]
fn a_failed_copy_says_why_and_lets_try_again(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    window.trim();
    window.fails(ErrorKind::DiskFull);
    window.press("ctrl-s enter");
    let full = "Drive C: is full. Free some space or choose another folder.";
    assert!(window.says(full));
    window.press("escape");
    assert!(window.sees("trim") && !window.sees("dialog-accept"));
    assert_eq!(window.opened(), 1, "it was never let go of");
    window.fails(ErrorKind::Damaged);
    window.press("ctrl-s enter");
    assert_announced(window.cx, "Dialog", "The video wasn’t saved");
    window.press("enter");
    window.saved();
    window.press("enter");
    assert_eq!(window.saved(), ["Bay crossing (trimmed).mp4 film free"]);
}

/// FR-29/AC-6.
#[gpui::test]
fn another_format_is_told_before(cx: &mut TestAppContext) {
    let mut window = editing_with(contents(FormatId::Flv, "flv"), Language::English, cx);
    window.trim();
    window.press("ctrl-s");
    assert!(window.says(
        "The copy will be MP4, because Leview can’t write FLV. For the same reason the original can’t be replaced."
    ));
    assert!(!window.sees("save-no-replace"), "it is already said");
    assert!(!can_press(window.cx, "Replace original…"));
    window.press("enter");
    assert_eq!(window.saved(), ["Bay crossing (trimmed).mp4 film free"]);
}

/// FR-29/AC-5.
#[gpui::test]
fn the_tracks_that_are_lost_are_told_before(cx: &mut TestAppContext) {
    let mut contents = contents(FormatId::Mp4, "mp4");
    contents.streams.push(Stream {
        language: Some("eng".to_owned()),
        title: Some("Forced\u{7}".to_owned()),
        ..stream(2, StreamKind::Subtitle, "hdmv_pgs_subtitle")
    });
    let mut window = editing_with(contents, Language::English, cx);
    window.trim();
    window.press("ctrl-s");
    assert!(window.says("One track can’t be kept: subtitles “English · Forced”."));
    assert!(window.says("The original can’t be replaced because what isn’t kept would be lost."));
    assert!(!can_press(window.cx, "Replace original…"));
    window.press("enter");
    assert_eq!(window.saved(), ["Bay crossing (trimmed).mp4 film free"]);
}

/// Nobody has to think that the video would lose its picture.
#[gpui::test]
fn a_cover_that_is_lost_has_its_own_name(cx: &mut TestAppContext) {
    for (language, text) in [
        (Language::English, "One track can’t be kept: cover."),
        (
            Language::Spanish,
            "Una pista no se puede conservar: portada.",
        ),
    ] {
        let mut contents = contents(FormatId::Mkv, "mkv");
        contents.streams.push(stream(2, StreamKind::Cover, "mjpeg"));
        let mut window = editing_with(contents, language, cx);
        window.trim();
        window.press("ctrl-s");
        assert!(window.says(text));
    }
}

/// FR-29/AC-7 and BR-08.
#[gpui::test]
fn closing_during_a_save_asks(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    window.trim();
    window.saver.lock().unwrap().hold = true;
    window.press("ctrl-s enter");
    assert!(!window.cx.simulate_close());
    assert_announced(window.cx, "Dialog", "Still saving");
    window.click("dialog-accept");
    assert!(!window.saver.lock().unwrap().is_cancelled());
    assert!(!window.cx.simulate_close());
    window.click("save-leave");
    assert!(window.saver.lock().unwrap().is_cancelled());
    window.saver.lock().unwrap().end(Saved::Cancelled);
    window.cx.run_until_parked();
    assert_eq!(window.cx.windows().len(), 0);
}

/// What it says of the original is what would happen to it.
#[gpui::test]
fn closing_during_a_replacement_says_that_the_original_stays(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    window.trim();
    window.saver.lock().unwrap().hold = true;
    window.press("ctrl-s");
    window.click("save-replace");
    window.click("dialog-accept");
    assert!(!window.cx.simulate_close());
    let text = "Closing now would cancel the save and discard your edits, and the original would stay as it was.";
    assert_announced(window.cx, "Label", text);

    // It was already in its place when the user cancelled it, so the window tells it and stays.
    window.click("save-leave");
    window.saver.lock().unwrap().end(Saved::DONE);
    assert!(window.says("Bay crossing.mp4 was replaced"));
    assert!(!window.sees("trim"));
    assert_eq!(window.cx.windows().len(), 1);
    assert!(window.cx.simulate_close());
}

/// The same when the user was already closing the window.
#[gpui::test]
fn what_was_saved_too_late_to_cancel_is_told(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    window.trim();
    window.saver.lock().unwrap().hold = true;
    assert!(!window.cx.simulate_close());
    window.click("dialog-accept");
    window.press("enter");
    assert!(!window.cx.simulate_close());
    window.click("save-leave");
    window.saver.lock().unwrap().end(Saved::DONE);
    assert!(window.says("Copy saved"));
    assert_eq!(window.cx.windows().len(), 1);
}

#[gpui::test]
fn a_video_that_has_changed_is_not_saved(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    window.trim();
    window.saver.lock().unwrap().ending = Some(Ok(Saved::Changed));
    window.press("ctrl-s enter");
    assert_announced(window.cx, "Dialog", "The video wasn’t saved");
    let text = "The video has changed since you opened it. Open it again to edit it.";
    assert_announced(window.cx, "Label", text);
    assert_eq!(
        window.saver.lock().unwrap().films[0].known,
        FileId::with_number(7)
    );
    window.press("enter");
    assert!(window.sees("trim") && !window.sees("dialog-accept"));
}

/// BR-08.
#[gpui::test]
fn closing_with_edits_asks_and_saves_before(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    window.click("trim-start-here");
    assert!(!window.cx.simulate_close());
    assert_announced(window.cx, "Dialog", "Save your changes?");
    // It is not known yet where it starts, and what the user wanted is not forgotten.
    window.click("dialog-accept");
    window.wait(200);
    assert_announced(window.cx, "Dialog", "Save video");
    // The window is not there when the key goes up.
    window.cx.simulate_keystrokes("enter");
    window.cx.run_until_parked();
    assert_eq!(window.cx.windows().len(), 0);
}

/// P17/AC-5: what cannot be read is not edited, and the player goes on.
#[gpui::test]
fn a_video_that_cannot_be_read_is_not_edited(cx: &mut TestAppContext) {
    let mut window = open(cx);
    window.press("e");
    assert!(!window.sees("trim") && window.sees("play"));
    assert!(window.says(
        "Bay crossing.mp4 couldn’t be edited. It’s damaged, or it has changed since it was opened."
    ));
}

#[gpui::test]
fn a_video_without_a_known_length_says_so(cx: &mut TestAppContext) {
    let mut window = open(cx);
    window.say(News::Event(MediaEvent::Loaded(MediaInfo {
        duration_ms: None,
        video: Some(VideoInfo {
            width: 40,
            height: 30,
            rotation: 0,
            fps: None,
        }),
        tracks: Vec::new(),
    })));
    window.say(News::Event(MediaEvent::FirstFrame));
    assert!(!can_press(window.cx, "Edit"));
    window.press("e");
    assert!(!window.sees("trim"));
}

/// The controls of the player neither hide nor take the pointer while its video is being edited.
#[gpui::test]
fn the_editor_does_not_hide(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    window.press("space");
    window.turned(false, false);
    window.wait(5_000);
    assert!(window.sees("trim-bar"));
    let root = window.cx.window_handle().downcast::<MediaWindow>().unwrap();
    let hidden = root.read_with(window.cx, |media, cx| {
        media.player().unwrap().read(cx).are_controls_hidden()
    });
    assert!(!hidden.unwrap());
}

/// The least window, where the words of the title bar do not fit in any language.
#[gpui::test]
fn the_title_bar_is_whole_in_every_narrow_window(cx: &mut TestAppContext) {
    for (language, leave, save) in [
        (Language::English, "Leave", "Save"),
        (Language::Spanish, "Salir", "Guardar"),
    ] {
        let mut window = editing_with(contents(FormatId::Mp4, "mp4"), language, cx);
        for width in (420..=700).step_by(20).map(|width| width as f32) {
            let height = px(MIN_SIZE.height);
            window.cx.simulate_resize(size(px(width), height));
            let ids = [
                "undo",
                "redo",
                "edit-leave",
                "edit-save",
                "window-minimise",
                "window-maximise",
                "window-close",
            ];
            let panel = (width < 640.0).then_some("edit-panel-open");
            let mut areas: Vec<_> = ids
                .into_iter()
                .chain(panel)
                .map(|id| (window.cx.debug_bounds(id).unwrap(), id))
                .collect();
            areas.sort_by(|(one, _), (other, _)| {
                f32::from(one.left()).total_cmp(&other.left().into())
            });
            assert!(areas[0].0.left() >= px(0.0));
            // Each one ends before the next one, and the last one is that which closes the window.
            for pair in areas.windows(2) {
                assert!(pair[0].0.right() <= pair[1].0.left(), "{pair:?} in {width}");
            }
            let last = areas.last().unwrap();
            assert!(last.1 == "window-close" && last.0.right() <= px(width));
        }

        // Without words, the names stay for a screen reader and in the tooltips, also while there is nothing to save.
        let least = size(px(MIN_SIZE.width), px(MIN_SIZE.height));
        window.cx.simulate_resize(least);
        assert!(can_press(window.cx, leave) && !can_press(window.cx, save));
        assert!(window.middle("edit-leave").x < window.middle("undo").x);
        for id in ["edit-leave", "edit-save"] {
            let away = window.middle("video");
            window.move_to(away);
            assert!(!window.sees("tooltip"));
            let there = window.middle(id);
            window.move_to(there);
            assert!(window.sees("tooltip"), "{id}");
        }
        window.click("trim-start-here");
        window.wait(200);
        assert!(can_press(window.cx, save));
        window.click("edit-save");
        assert!(window.sees("dialog-accept"));
        window.press("escape");
        window.click("edit-leave");
        assert!(window.sees("edit-stay"));
    }
}

/// FR-45/AC-3.
#[gpui::test]
fn the_tooltips_of_the_video_editor_say_its_keys(cx: &mut TestAppContext) {
    let mut window = editing(cx);
    window.click("turn-right");
    window.click("turn-right");
    window.press("ctrl-z");
    assert_tooltip(window.cx, "undo", "Undo", "Ctrl+Z");
    assert_tooltip(window.cx, "redo", "Redo", "Ctrl+Y");
    assert_tooltip(window.cx, "edit-save", "Save", "Ctrl+S");
}

/// In Spanish, which is longer, everything is inside of the smallest window.
#[gpui::test]
fn everything_is_whole_in_every_narrow_window(cx: &mut TestAppContext) {
    let mut contents = contents(FormatId::Flv, "flv");
    contents
        .streams
        .push(stream(2, StreamKind::Subtitle, "hdmv_pgs_subtitle"));
    let mut window = editing_with(contents, Language::Spanish, cx);
    window.trim();
    for width in [MIN_SIZE.width, 480.0, 560.0, 639.0, 700.0, 900.0] {
        let height = MIN_SIZE.height;
        window.cx.simulate_resize(size(px(width), px(height)));
        let is_narrow = width < 640.0;
        for id in [
            "undo",
            "edit-leave",
            "edit-save",
            "trim-start",
            "trim-end",
            "play",
            "trim-now",
            "trim-play",
            "trim-selected",
            "trim-start-here",
            "trim-end-here",
            "video",
        ] {
            let part = window.cx.debug_bounds(id).unwrap_or_else(|| panic!("{id}"));
            assert!(
                part.left() >= px(0.0) && part.right() <= px(width) && part.bottom() <= px(height),
                "{id}: {part:?} in {width}"
            );
        }
        assert!(window.middle("video").y > px(44.0));
        if is_narrow {
            assert!(!window.sees("edit-panel"));
            window.click("edit-panel-open");
        }
        let panel = window.cx.debug_bounds("edit-panel").unwrap();
        let bar = window.cx.debug_bounds("trim-bar").unwrap();
        assert!(panel.left() >= px(0.0) && panel.right() <= px(width));
        assert!(panel.bottom() <= bar.top(), "{panel:?} {bar:?}");
        if is_narrow {
            window.press("escape");
            assert!(!window.sees("edit-panel"));
        }
        window.press("ctrl-s");
        for id in ["dialog", "dialog-accept", "dialog-cancel", "save-replace"] {
            let part = window.cx.debug_bounds(id).unwrap();
            assert!(part.left() >= px(0.0) && part.right() <= px(width), "{id}");
            assert!(part.bottom() <= px(height), "{id}: {part:?} in {width}");
        }
        window.press("escape");
    }
}
