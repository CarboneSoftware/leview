//! Editing a song, without any file nor player (FR-37).

use gpui::VisualContext;
use leview_core::export_plan::{Contents, FRONT, NoReplacement, Stream, StreamKind};
use leview_core::formats::FormatId;
use leview_win::file::FileId;

use super::*;
use crate::editor::save_dialog::testing::{FakeSaver, use_fake_saver};
use crate::info::source::testing::FakeFacts;
use crate::saving::Saved;
use crate::ui::testing::announced;
use crate::windows::MIN_SIZE;

const SONGS: [&str; 4] = ["1.flac", "2.flac", "3.flac", "4.flac"];

fn contents(format: FormatId, extension: &str, sound: &str) -> Contents {
    let stream = |index, kind, codec: &str| Stream {
        index,
        kind,
        codec: codec.to_owned(),
        channels: 2,
        sample_rate: 44_100,
        ..Stream::default()
    };
    let cover = Stream {
        cover_of: FRONT,
        ..stream(1, StreamKind::Cover, "mjpeg")
    };
    Contents {
        format,
        extension: extension.to_owned(),
        bytes: Some(1_000_000),
        start_us: 0,
        streams: vec![stream(0, StreamKind::Audio, sound), cover],
        has_chapters: false,
        has_phone_tags: false,
        recorded: None,
        tags: vec!["title".to_owned()],
    }
}

struct Editing<'a> {
    facts: Arc<Mutex<FakeFacts>>,
    saver: Arc<Mutex<FakeSaver>>,
    music: Music<'a>,
}

impl<'a> std::ops::Deref for Editing<'a> {
    type Target = Music<'a>;

    fn deref(&self) -> &Self::Target {
        &self.music
    }
}

impl std::ops::DerefMut for Editing<'_> {
    fn deref_mut(&mut self) -> &mut Self::Target {
        &mut self.music
    }
}

/// The second song of a folder is being edited.
fn editing(cx: &mut TestAppContext) -> Editing<'_> {
    editing_with(
        contents(FormatId::Flac, "flac", "flac"),
        Language::English,
        cx,
    )
}

fn editing_with(contents: Contents, language: Language, cx: &mut TestAppContext) -> Editing<'_> {
    let mut facts = None;
    let prepare = |fakes: &Fakes| {
        facts = Some(fakes.facts.clone());
        fakes.folder.lock().unwrap().names = SONGS.to_vec();
        let known = &mut fakes.tags.lock().unwrap().known;
        known.insert("2.flac", tags("Marea baja"));
    };
    let mut music = open_in(language, "2.flac", &[], prepare, cx);
    let saver = music.cx.update(|_, cx| use_fake_saver(cx));
    {
        let mut saver = saver.lock().unwrap();
        saver.contents = Some(contents);
        saver.there = SONGS.map(|name| (name, FileId::with_number(7))).to_vec();
    }
    music.sounds();
    let facts = facts.unwrap();
    let mut editing = Editing {
        facts,
        saver,
        music,
    };
    editing.press("e");
    assert!(editing.sees("trim"));
    editing.told();
    editing
}

impl Editing<'_> {
    fn press(&mut self, keys: &'static str) {
        press(self.cx, keys);
        self.listen();
    }

    fn says(&mut self, expected: &str) -> bool {
        announced(self.cx).iter().any(|(_, text)| text == expected)
    }

    fn time(&mut self, ms: u64) {
        self.say(News::Arrived);
        self.is_at(ms);
    }

    /// Keeps from 0:12 to 0:25 with the buttons.
    fn trim(&mut self) {
        self.time(12_000);
        self.click("trim-start-here");
        self.time(25_000);
        self.click("trim-end-here");
        self.wait(200);
        self.told();
    }

    fn saved(&self) -> Vec<String> {
        std::mem::take(&mut self.saver.lock().unwrap().saved)
    }

    fn fails(&self, kind: ErrorKind) {
        self.saver.lock().unwrap().ending = Some(Err(kind));
    }

    fn replace(&mut self) {
        self.press("ctrl-s");
        self.click("save-replace");
        self.click("dialog-accept");
    }

    fn close(&mut self) -> bool {
        self.cx.simulate_close()
    }

    /// The files of the queue, in the order in which they play, and which one does.
    fn queue(&mut self) -> (Vec<String>, usize) {
        let root = self.cx.window_handle().downcast::<MediaWindow>().unwrap();
        let queue = root.read_with(self.cx, |media, cx| {
            let queue = media.music().unwrap().read(cx).queue().clone();
            let songs = (0..queue.len()).map(|place| {
                let song = queue.song(place).unwrap().file_name().unwrap();
                song.to_str().unwrap().to_owned()
            });
            (songs.collect(), queue.place())
        });
        queue.unwrap()
    }
}

/// FR-37/AC-1: the same strip, times and buttons as in a video, and nothing that only a video has.
#[gpui::test]
fn a_song_is_cut_as_a_video_is(cx: &mut TestAppContext) {
    let mut song = editing(cx);
    assert!(song.says("Selected: 0:00.0 – 3:20.0, 3:20.0"));
    assert_announced(song.cx, "Heading", "Marea baja");
    assert_announced(song.cx, "Group", "Edit song");
    assert!(song.sees("cover"));
    for id in ["turn-left", "trim-mute", "video", "shuffle", "queue"] {
        assert!(!song.sees(id), "{id}");
    }
    assert!(!can_press(song.cx, "Save"));
    song.trim();
    assert!(song.says("Selected: 0:12.0 – 0:25.0, 0:13.0"));
    song.click("trim-play");
    let start = MediaCommand::Seek {
        ms: 12_000,
        exact: true,
    };
    assert!(song.told().contains(&start));
    song.press("ctrl-z ctrl-z");
    assert!(song.says("Selected: 0:00.0 – 3:20.0, 3:20.0"));
    song.press("ctrl-y ctrl-y");
    song.press("ctrl-s");
    assert_announced(song.cx, "Dialog", "Save song");
    assert!(can_press(song.cx, "Replace original…"));
    assert!(
        !song.sees("film-earlier"),
        "a FLAC starts where it was said"
    );
    song.press("enter");
    assert_eq!(song.saved(), ["2 (trimmed).flac film free"]);
    let film = song.saver.lock().unwrap().films.pop().unwrap();
    let range = (film.plan.start_us, film.plan.length_us);
    assert_eq!(range, (12_000_000, 13_000_000));
}

/// FR-45/AC-3.
#[gpui::test]
fn the_tooltips_of_the_song_editor_say_its_keys(cx: &mut TestAppContext) {
    let mut song = editing(cx);
    song.trim();
    song.press("ctrl-z");
    assert_tooltip(song.cx, "undo", "Undo", "Ctrl+Z");
    assert_tooltip(song.cx, "redo", "Redo", "Ctrl+Y");
    assert_tooltip(song.cx, "edit-save", "Save", "Ctrl+S");
}

/// The queue, its order and what repeats go on being the same, and the copy plays.
#[gpui::test]
fn the_copy_plays_after_the_original_in_the_queue(cx: &mut TestAppContext) {
    let mut song = editing(cx);
    song.click("edit-leave");
    song.click("shuffle");
    song.click("repeat");
    let (before, place) = song.queue();
    song.press("e");
    song.trim();
    let players = song.players.borrow().len();
    song.press("ctrl-s enter");
    assert!(!song.sees("trim"));
    song.plays("2 (trimmed).flac");
    assert_eq!(song.players.borrow().len(), players, "the same player");
    let last = song.told().pop();
    let is_from_start = |command: &MediaCommand| {
        matches!(
            command,
            MediaCommand::Load {
                paused: false,
                start_ms: 0,
                ..
            }
        )
    };
    assert!(last.as_ref().is_some_and(is_from_start), "{last:?}");
    assert!(song.says("Copy saved"));
    assert!(song.sees("file-notice-show"));
    let mut expected = before;
    expected.insert(place + 1, "2 (trimmed).flac".to_owned());
    assert_eq!(song.queue(), (expected, place + 1));
    assert!(can_press(song.cx, "Repeat all"));
    song.sounds();
    song.click("previous");
    song.plays("2.flac");
}

/// What the rest of the folder is can be known later than the copy.
#[gpui::test]
fn a_copy_is_in_a_queue_that_was_not_known(cx: &mut TestAppContext) {
    let mut song = editing(cx);
    song.trim();
    song.press("ctrl-s enter");
    song.sounds();
    song.click("next");
    song.plays("3.flac");
}

/// While it is edited, its end is not that of its turn.
#[gpui::test]
fn the_queue_waits_while_a_song_is_edited(cx: &mut TestAppContext) {
    let mut song = editing(cx);
    let loads = song.loads;
    song.is_at(SONG_MS);
    song.ends();
    assert_eq!(song.loads, loads);
    assert!(song.sees("trim"));
    // Another point of a damaged song may be fine.
    song.event(MediaEvent::Stopped {
        ms: 100_000,
        kind: ErrorKind::Damaged,
    });
    assert_eq!(song.loads, loads);
    assert!(song.sees("trim"));
    song.click("edit-leave");
    assert!(song.sees("play") && song.sees("cover"));
    song.plays("2.flac");
    // Its own turn goes on.
    song.event(MediaEvent::State(PlayState::default()));
    song.ends();
    song.plays("3.flac");
}

/// FR-45: the keys of the next song and of the one before ask about the edits.
#[gpui::test]
fn going_to_another_song_asks_about_the_edits(cx: &mut TestAppContext) {
    let mut song = editing(cx);
    song.trim();
    // Not in its first moments: it only starts again, and nothing is lost.
    song.press("pageup");
    assert!(song.sees("trim") && !song.sees("dialog-accept"));
    let start = MediaCommand::Seek { ms: 0, exact: true };
    assert_eq!(song.told(), [start]);
    song.press("pagedown");
    assert_announced(song.cx, "Dialog", "Save your changes?");
    song.press("escape");
    assert!(song.sees("trim"));
    song.time(1_000);
    song.press("pageup");
    assert_announced(song.cx, "Dialog", "Save your changes?");
    // It goes on playing meanwhile, and it is still the one before that the user wants.
    song.time(9_000);
    song.click("dialog-other");
    assert!(!song.sees("trim"));
    song.plays("1.flac");
    // Before the first one there is nothing.
    song.sounds();
    song.press("e");
    assert!(song.sees("trim"));
    song.time(1_000);
    song.press("pageup");
    assert!(song.sees("trim"));
    song.press("pagedown");
    song.plays("2.flac");
    assert!(!song.sees("trim"), "without edits there is nothing to ask");
}

/// Who saves before going to another song goes to it.
#[gpui::test]
fn a_song_is_saved_before_the_next_one(cx: &mut TestAppContext) {
    let mut song = editing(cx);
    song.trim();
    song.press("pagedown");
    song.click("dialog-accept");
    song.press("enter");
    assert_eq!(song.saved(), ["2 (trimmed).flac film free"]);
    song.plays("3.flac");
    assert!(!song.sees("trim"));
}

/// FR-37/AC-2: the original is let go of before it is replaced, and is open again only if it was not.
#[gpui::test]
fn replacing_a_song_asks_and_lets_go_of_it(cx: &mut TestAppContext) {
    let mut song = editing(cx);
    song.trim();
    song.saver.lock().unwrap().hold = true;
    song.press("ctrl-s");
    song.click("save-replace");
    assert_announced(song.cx, "Dialog", "Replace 2.flac?");
    let text =
        "The original will be overwritten and the parts you cut will be lost. You can’t undo this.";
    assert!(song.says(text));
    let is_let_go = |song: &Editing<'_>| song.players.borrow().last().unwrap().news.is_closed();
    assert!(!is_let_go(&song));
    song.click("dialog-accept");
    assert!(is_let_go(&song));
    assert_eq!(song.saved(), ["2.flac film replace"]);

    song.saver.lock().unwrap().tell(42);
    assert_announced(song.cx, "ProgressIndicator", "Saving…");
    // What it says of the original is what would happen to it.
    assert!(!song.close());
    let text = "Closing now would cancel the save and discard your edits, and the original would stay as it was.";
    assert!(song.says(text));
    song.click("dialog-accept");
    song.click("dialog-cancel");
    song.saver.lock().unwrap().end(Saved::Cancelled);
    assert!(song.says("Save cancelled. No file was left behind."));
    assert!(song.says("Selected: 0:12.0 – 0:25.0, 0:13.0"));
    song.listen();
    let told = song.told();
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
    assert_eq!(song.players.borrow().len(), 2);

    // The same song plays with what it has now, which is read again.
    song.loads = 1;
    song.sounds();
    let asked = song.tags.lock().unwrap().asked.len();
    song.replace();
    song.saver.lock().unwrap().end(Saved::DONE);
    song.loads = 0;
    song.plays("2.flac");
    assert!(!song.sees("trim"));
    assert!(song.says("2.flac was replaced"));
    assert!(song.tags.lock().unwrap().asked.len() > asked);
    assert_eq!(song.queue(), (SONGS.map(str::to_owned).to_vec(), 1));
}

/// The panels do not go on saying what the file had before.
#[gpui::test]
fn the_details_of_a_replaced_song_are_read_again(cx: &mut TestAppContext) {
    let mut song = replaced_with("info", cx);
    assert!(song.sees("info-panel"));
    assert!(!song.facts.lock().unwrap().asked.is_empty());
}

#[gpui::test]
fn the_row_of_a_replaced_song_is_read_again(cx: &mut TestAppContext) {
    let mut song = replaced_with("show-queue", cx);
    assert!(song.sees("queue"));
    // For the view and for the row.
    let asked = song.tags.lock().unwrap().asked.clone();
    let names: Vec<_> = asked.iter().map(|(name, _)| name).collect();
    assert_eq!(names, ["2.flac"; 2]);
}

/// The song has been replaced with a panel open, and what was asked for is only what came after.
fn replaced_with<'a>(panel: &'static str, cx: &'a mut TestAppContext) -> Editing<'a> {
    let mut song = editing(cx);
    song.click("edit-leave");
    song.click(panel);
    song.press("e");
    song.trim();
    song.facts.lock().unwrap().asked.clear();
    song.tags.lock().unwrap().asked.clear();
    song.replace();
    song.loads = 0;
    song.plays("2.flac");
    song.loads = 1;
    song.sounds();
    song
}

#[gpui::test]
fn a_failed_save_of_a_song_goes_on_editing(cx: &mut TestAppContext) {
    let mut song = editing(cx);
    song.trim();
    song.fails(ErrorKind::DiskFull);
    song.press("ctrl-s enter");
    assert_announced(song.cx, "Dialog", "The song wasn’t saved");
    song.press("escape");
    assert_eq!(song.players.borrow().len(), 1, "it was never let go of");
    song.fails(ErrorKind::InUse);
    song.replace();
    assert_announced(song.cx, "Dialog", "The song wasn’t saved");
    song.click("dialog-cancel");
    song.loads = 1;
    song.sounds();
    assert_eq!(song.players.borrow().len(), 2);
    assert!(song.sees("trim") && can_press(song.cx, "Save"));
    assert!(song.says("Selected: 0:12.0 – 0:25.0, 0:13.0"));
    for (ending, text) in [
        (
            Err(ErrorKind::Damaged),
            "Part of the song can’t be read. Choose another part of it and try again.",
        ),
        (
            Ok(Saved::Changed),
            "The song has changed since you opened it. Open it again to edit it.",
        ),
    ] {
        song.saver.lock().unwrap().ending = Some(ending);
        song.press("ctrl-s enter");
        assert!(song.says(text), "{text}");
        song.press("escape");
    }
}

/// If the player ends in the meantime, nobody goes on editing what is not heard.
#[gpui::test]
fn a_song_that_cannot_be_played_any_more_is_not_edited(cx: &mut TestAppContext) {
    let mut song = editing(cx);
    song.trim();
    song.say(News::Failed(Error::new(ErrorKind::Damaged, "a test")));
    assert!(!song.sees("trim"));
    song.loads = 1;
    song.plays("3.flac");
    assert_eq!(song.players.borrow().len(), 2);
}

/// P18/AC-3.
#[gpui::test]
fn a_song_that_leview_does_not_write_is_only_copied(cx: &mut TestAppContext) {
    let mut wma = contents(FormatId::Wma, "wma", "wmav2");
    wma.streams.pop();
    let mut song = editing_with(wma, Language::English, cx);
    song.trim();
    song.press("ctrl-s");
    assert!(song.says(
        "The copy will be MKA, because Leview can’t write WMA. For the same reason the original can’t be replaced."
    ));
    assert!(song.says("Quick cut: the copy will start at 0:10.0, slightly before 0:12.0."));
    assert!(!can_press(song.cx, "Replace original…"));
    song.press("escape");
    // Compressed again, it is what every player knows.
    song.click("trim-exact");
    song.press("ctrl-s enter");
    let film = song.saver.lock().unwrap().films.pop().unwrap();
    assert_eq!(film.plan.format, FormatId::M4a);
    assert_eq!(film.plan.replacement, Err(NoReplacement::OtherFormat));
    assert_eq!(song.saved(), ["2 (trimmed).m4a film free"]);
}

#[gpui::test]
fn what_a_song_loses_is_told_before(cx: &mut TestAppContext) {
    let mut wav = contents(FormatId::Wav, "wav", "pcm_s16le");
    wav.tags = [
        "title",
        "ALBUM_ARTIST",
        "composer",
        "disc",
        "lyrics",
        "TSRC",
    ]
    .map(str::to_owned)
    .into();
    let mut song = editing_with(wav, Language::English, cx);
    song.trim();
    song.press("ctrl-s");
    assert!(song.says("One track can’t be kept: cover."));
    assert!(song.says("The original can’t be replaced because what isn’t kept would be lost."));
    let text = "WAV has no place for some details of this song: Album artist, Composer, Disc, Lyrics and 1 more.";
    assert!(song.says(text));
}

/// An MKA is copied to another MKA, and nothing has to say that Leview cannot write it.
#[gpui::test]
fn a_song_that_keeps_its_format_can_be_only_copied(cx: &mut TestAppContext) {
    let text = "This file can only be saved as a copy. The original can’t be replaced.";
    is_only_copied(Language::English, text, cx);
}

#[gpui::test]
fn a_song_that_keeps_its_format_can_be_only_copied_in_spanish(cx: &mut TestAppContext) {
    let text = "Este archivo solo se puede guardar como copia. No se puede reemplazar el original.";
    is_only_copied(Language::Spanish, text, cx);
}

fn is_only_copied(language: Language, text: &str, cx: &mut TestAppContext) {
    let mut mka = contents(FormatId::Mka, "mka", "opus");
    mka.streams.pop();
    let mut song = editing_with(mka, language, cx);
    song.trim();
    for way in ["trim-quick", "trim-exact"] {
        song.click(way);
        song.press("ctrl-s");
        assert!(song.says(text), "{way}");
        let said = announced(song.cx);
        assert!(
            !said.iter().any(|(_, text)| text.contains("MKA")),
            "{said:?}"
        );
        let replace = match language {
            Language::English => "Replace original…",
            Language::Spanish => "Reemplazar original…",
        };
        assert!(!can_press(song.cx, replace));
        song.press("escape");
    }
    song.press("ctrl-s enter");
    let saved = song.saved().pop().unwrap();
    assert!(saved.ends_with(").mka film free"), "{saved}");
}

/// BR-02: the original can be replaced, but not without knowing which details it would lose.
#[gpui::test]
fn the_details_that_a_replacement_loses_are_asked_about(cx: &mut TestAppContext) {
    let texts = [
        "WAV has no place for some details of this song: Album artist, Composer.",
        "The original will be overwritten and the parts you cut will be lost. You can’t undo this. \
            These details will be lost too: Album artist, Composer.",
    ];
    loses_details(Language::English, &["ALBUM_ARTIST", "composer"], texts, cx);
}

#[gpui::test]
fn the_details_that_a_replacement_loses_are_asked_about_in_spanish(cx: &mut TestAppContext) {
    let tags = ["album_artist", "composer", "disc", "lyrics", "TSRC"];
    let texts = [
        "WAV no tiene lugar para algunos datos de esta canción: Artista del álbum, Composer, Disc, Lyrics y 1 más.",
        "El original se sobrescribirá y se perderán las partes que cortaste. Esto no se puede deshacer. \
            También se perderán estos datos: Artista del álbum, Composer, Disc, Lyrics y 1 más.",
    ];
    loses_details(Language::Spanish, &tags, texts, cx);
}

/// `before` is said in the form, and `question` when asking to replace the original.
fn loses_details(
    language: Language,
    tags: &[&str],
    [before, question]: [&str; 2],
    cx: &mut TestAppContext,
) {
    let mut wav = contents(FormatId::Wav, "wav", "pcm_s16le");
    wav.streams.pop();
    wav.tags = tags.iter().map(|tag| (*tag).to_owned()).collect();
    let mut song = editing_with(wav, language, cx);
    song.trim();
    song.press("ctrl-s");
    assert!(song.says(before), "{:?}", announced(song.cx));
    song.click("save-replace");
    assert!(song.says(question), "{:?}", announced(song.cx));
    song.click("dialog-accept");
    assert_eq!(song.saved(), ["2.flac film replace"]);
}

#[gpui::test]
fn a_song_without_a_known_length_says_so(cx: &mut TestAppContext) {
    let mut music = open("1.mp3", &["1.mp3"], cx);
    assert!(!can_press(music.cx, "Edit"), "it is not open yet");
    music.sounds_for(None);
    assert!(!can_press(music.cx, "Edit"));
    press(music.cx, "e");
    assert!(!music.sees("trim"));
    music.event(MediaEvent::Loaded(MediaInfo {
        duration_ms: Some(SONG_MS),
        ..MediaInfo::default()
    }));
    assert!(can_press(music.cx, "Edit"));
}

/// BR-08.
#[gpui::test]
fn closing_with_edits_of_a_song_asks(cx: &mut TestAppContext) {
    let mut song = editing(cx);
    song.trim();
    assert!(!song.close());
    assert_announced(song.cx, "Dialog", "Save your changes?");
    song.click("edit-stay");
    assert!(song.sees("trim"));
    assert!(!song.close());
    song.click("dialog-accept");
    song.cx.simulate_keystrokes("enter");
    song.cx.run_until_parked();
    assert_eq!(song.cx.windows().len(), 0);
}

/// Everything is inside of the smallest window, also with the options over it.
#[gpui::test]
fn the_editor_of_a_song_is_whole_in_every_window(cx: &mut TestAppContext) {
    is_whole(Language::English, cx);
}

#[gpui::test]
fn the_editor_of_a_song_is_whole_in_spanish(cx: &mut TestAppContext) {
    is_whole(Language::Spanish, cx);
}

fn is_whole(language: Language, cx: &mut TestAppContext) {
    let mut wma = contents(FormatId::Wma, "wma", "wmav2");
    wma.tags = vec!["title".to_owned()];
    let mut song = editing_with(wma, language, cx);
    song.trim();
    for width in [MIN_SIZE.width, 480.0, 639.0, 640.0, 700.0, 900.0, 960.0] {
        let height = MIN_SIZE.height;
        song.cx.simulate_resize(size(px(width), px(height)));
        song.cx.run_until_parked();
        let bar = song.cx.debug_bounds("trim-bar").unwrap();
        let inside = |id: &'static str, song: &mut Editing<'_>| {
            let part = song.cx.debug_bounds(id);
            let part = part.unwrap_or_else(|| panic!("{id} in {width}"));
            let is_inside = part.left() >= px(0.0) && part.right() <= px(width);
            assert!(is_inside && part.bottom() <= px(height), "{id}: {part:?}");
            part
        };
        for id in [
            "undo",
            "edit-leave",
            "edit-save",
            "window-close",
            "trim-start",
            "trim-end",
            "play",
            "trim-now",
            "trim-play",
            "trim-selected",
            "trim-start-here",
            "trim-end-here",
        ] {
            inside(id, &mut song);
        }
        for id in ["cover", "song-title", "song-album"] {
            let part = inside(id, &mut song);
            assert!(part.bottom() <= bar.top(), "{id}: {part:?} in {width}");
            assert!(part.top() >= px(44.0), "{id}: {part:?} in {width}");
        }
        if width < 640.0 {
            assert!(!song.sees("edit-panel"));
            song.click("edit-panel-open");
        }
        let panel = inside("edit-panel", &mut song);
        assert!(panel.bottom() <= bar.top());
        assert!(song.sees("trim-exact"));
        if width < 640.0 {
            song.press("escape");
        } else {
            let title = inside("song-title", &mut song);
            assert!(title.right() <= panel.left(), "{title:?} in {width}");
        }
        song.press("ctrl-s");
        for id in ["dialog", "dialog-accept", "dialog-cancel", "save-replace"] {
            inside(id, &mut song);
        }
        song.press("escape");
        // The player with its new button.
        song.click("edit-leave");
        song.click("dialog-other");
        for id in ["edit", "info", "more", "window-close"] {
            inside(id, &mut song);
        }
        song.press("e");
        song.trim();
    }
}
