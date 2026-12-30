//! The editor of a song (FR-37), with the real player and the real FFmpeg, from copies of the samples.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

mod common;
#[path = "common/trim.rs"]
mod trim;

use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;

use common::expected;
use leview_e2e::Leview;
use leview_win::identity::ID;
use leview_win::window::ask_to_end_session;
use serde_json::Value;
use trim::{
    Media, choose_part, end_ffmpeg, ffmpeg_of, has, name, probe, said_in_dialog, seconds_at, set,
    tool, tracks, trimmed, wait_for_name, wait_for_title, wait_until_enabled, wait_until_gone,
};
use uiautomation::patterns::UIValuePattern;
use uiautomation::types::ControlType;
use windows::Media::Control::{
    GlobalSystemMediaTransportControlsSession as Session,
    GlobalSystemMediaTransportControlsSessionManager as Sessions,
};

/// With title, artist, album and cover, as all those of its folder.
const SONG: &str = "music/01 Costa sur.mp3";
const HERTZ: usize = 48_000;

fn ffmpeg(args: &[&str], path: &Path) {
    let song = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/fixtures")
        .join(SONG);
    let output = Command::new(tool("ffmpeg.exe"))
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(song)
        .args(args)
        .args(["-map_metadata", "0", "-map", "0:v", "-c:v", "copy"])
        .arg(path)
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
}

/// A song of a minute, with the tags and the cover of the sample, whose tone says the second that sounds.
fn rising(name: &str) -> Media {
    let tone = "aevalsrc=0.5*sin(2*PI*(500*t+50*t*t)):s=48000:d=60";
    let args = ["-f", "lavfi", "-i", tone, "-map", "1:a", "-b:a", "192k"];
    Media::made(name, |path| ffmpeg(&args, path))
}

/// One of forty minutes, long enough to do something while it is saved with an exact cut.
fn heavy() -> Media {
    let args = ["-f", "lavfi", "-i", "sine=440:r=48000:d=2400"];
    Media::made("Bay.mp3", |path| {
        ffmpeg(
            &[&args[..], &["-map", "1:a", "-compression_level", "9"]].concat(),
            path,
        );
    })
}

/// The first track of a file as whole samples of one channel.
fn samples(path: &Path) -> Vec<i16> {
    let output = Command::new(tool("ffmpeg.exe"))
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(path)
        .args(["-map", "0:a:0", "-ac", "1", "-ar", "48000", "-f", "s16le"])
        .arg("-")
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let pairs = output.stdout.as_chunks::<2>().0;
    pairs.iter().map(|pair| i16::from_le_bytes(*pair)).collect()
}

/// The second of [`rising`] that sounds around a second of what was made of it.
fn moment(samples: &[i16], second: f64) -> f64 {
    const LONG: f64 = 0.2;
    let from = ((second - LONG / 2.0) * HERTZ as f64) as usize;
    let part = &samples[from..from + (LONG * HERTZ as f64) as usize];
    let ups = part.windows(2).filter(|two| two[0] < 0 && two[1] >= 0);
    (ups.count() as f64 / LONG - 500.0) / 100.0
}

/// The bytes of the cover.
fn cover(path: &Path) -> Vec<u8> {
    let output = Command::new(tool("ffmpeg.exe"))
        .args(["-v", "error", "-nostdin", "-i"])
        .arg(path)
        .args(["-map", "0:v:0", "-c", "copy", "-f", "image2pipe", "-"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    assert!(!output.stdout.is_empty());
    output.stdout
}

/// Title, artist and album. In Ogg they are of the track and not of the file.
fn tags(path: &Path) -> [String; 3] {
    let told = probe(path);
    ["title", "artist", "album"].map(|key| {
        let of = |tags: &Value| {
            let tags = tags.as_object()?;
            let (_, text) = tags
                .iter()
                .find(|(name, _)| name.eq_ignore_ascii_case(key))?;
            Some(text.as_str()?.to_owned())
        };
        of(&told["format"]["tags"])
            .or_else(|| of(&told["streams"][0]["tags"]))
            .unwrap_or_default()
    })
}

fn seconds_of(path: &Path) -> f64 {
    let told = probe(path);
    told["format"]["duration"]
        .as_str()
        .unwrap()
        .parse()
        .unwrap()
}

/// The seconds that the player says that have passed.
fn elapsed(leview: &Leview) -> Option<u64> {
    let text = leview.find("elapsed").ok()?.get_name().ok()?;
    let clock = text.rsplit(' ').next()?;
    clock.split(':').try_fold(0, |total, part| {
        Some(total * 60 + part.parse::<u64>().ok()?)
    })
}

#[track_caller]
fn wait_until_plays(leview: &Leview) {
    let first = seconds_at(leview, "trim-position");
    let moved = leview.wait_for("playback", || match first {
        Some(first) => (seconds_at(leview, "trim-position")? > first + 0.4).then_some(()),
        None => (elapsed(leview)? >= 1).then_some(()),
    });
    moved.unwrap();
}

fn play_name(is_playing: bool) -> &'static str {
    if is_playing {
        expected("Pausa", "Pause")
    } else {
        expected("Reproducir", "Play")
    }
}

/// Opens the dialog that saves with Ctrl+S, accepts it and waits for the copy in the player.
#[track_caller]
fn save_copy(leview: &Leview, copy: &str) {
    leview.press("{ctrl}s").unwrap();
    leview.find("save-name").unwrap();
    leview.press("{enter}").unwrap();
    wait_for_title(leview, &format!("{copy} - Leview"));
    let saved = expected("Copia guardada", "Copy saved");
    wait_for_name(leview, "file-notice", saved);
    assert!(!has(leview, "trim-start"));
}

/// FR-37/AC-1, P18/AC-1 and P18/AC-2. Every rule of each format is in the tests of `leview-media`.
#[test]
fn a_song_of_each_format_keeps_its_tags_and_its_cover() {
    for (sample, extension) in [
        ("01 Costa sur.mp3", "mp3"),
        ("05 Boya.m4a", "m4a"),
        ("02 Sal en las ventanas.flac", "flac"),
        ("03 Bruma.ogg", "ogg"),
        ("07 Faro sin guardia.opus", "opus"),
        ("09 Viento del este.wav", "wav"),
    ] {
        for is_exact in [false, true] {
            let what = format!("{extension}, exact: {is_exact}");
            let song = Media::of(&format!("music/{sample}"), &format!("Bay.{extension}"));
            let leview = song.edit();
            set(&leview, "trim-start", 1.5);
            set(&leview, "trim-end", 3.5);
            if is_exact {
                leview.click("trim-exact").unwrap();
            }
            let copy = format!("{}.{extension}", trimmed("Bay"));
            save_copy(&leview, &copy);
            let both = [copy.clone(), format!("Bay.{extension}")];
            assert_eq!(song.names(), both, "{what}");
            assert!(song.is_intact(), "{what}");
            let copy = song.beside(&copy);
            let long = seconds_of(&copy);
            println!("{what}: {long} s");
            let margin = if is_exact { 0.06 } else { 0.2 };
            assert!((long - 2.0).abs() < margin, "{what}: {long} s");
            let own = tags(&song.path);
            assert!(own.iter().all(|tag| !tag.is_empty()), "{own:?}");
            assert_eq!(tags(&copy), own, "{what}");
            assert_eq!(tracks(&copy), tracks(&song.path), "{what}");
            // The player plays it, and says what it has.
            wait_for_name(&leview, "song-title", &own[0]);
            leview.find_named(&own[1]).unwrap();
            if extension == "wav" {
                leview.find("no-cover").unwrap();
            } else {
                assert_eq!(cover(&copy), cover(&song.path), "{what}");
                leview.find("cover").unwrap();
            }
            if matches!(extension, "wav" | "flac") {
                let all = samples(&song.path);
                assert_eq!(samples(&copy), all[HERTZ * 3 / 2..HERTZ * 7 / 2], "{what}");
            }
        }
    }
}

/// FR-37/AC-1: what is chosen, and not another part of the same length.
#[test]
fn the_copy_has_the_part_that_was_chosen_and_plays() {
    for is_exact in [false, true] {
        let song = rising("Bay.mp3");
        let leview = song.edit();
        choose_part(&leview);
        if is_exact {
            leview.click("trim-exact").unwrap();
        }
        let copy = format!("{}.mp3", trimmed("Bay"));
        save_copy(&leview, &copy);
        wait_for_name(&leview, "play", play_name(true));
        wait_until_plays(&leview);
        let made = samples(&song.beside(&copy));
        let long = made.len() as f64 / HERTZ as f64;
        let (first, last) = (moment(&made, 0.2), moment(&made, long - 0.2));
        println!("exact: {is_exact}: {long} s, from {first} to {last}");
        // A quick one may begin a little before.
        let before = if is_exact { 0.06 } else { 0.16 };
        assert!((12.2 - before..12.26).contains(&first), "{first}");
        assert!((last - 24.8).abs() < 0.12, "{last}");
    }
}

/// P18/AC-3.
#[test]
fn a_wma_is_only_saved_as_a_copy_in_another_format() {
    for (is_exact, extension) in [(false, "mka"), (true, "m4a")] {
        let song = Media::of("music/08 Resaca.wma", "Bay.wma");
        let leview = song.edit();
        set(&leview, "trim-start", 1.5);
        set(&leview, "trim-end", 3.5);
        if is_exact {
            leview.click("trim-exact").unwrap();
        }
        leview.press("{ctrl}s").unwrap();
        leview.find("save-name").unwrap();
        let said = said_in_dialog(&leview);
        println!("{said}");
        let format = extension.to_uppercase();
        let (spanish, english) = (
            format!("La copia será {format}, porque Leview no puede escribir WMA."),
            format!("The copy will be {format}, because Leview can’t write WMA."),
        );
        assert!(said.contains(expected(&spanish, &english)), "{said}");
        assert!(!leview.find("save-replace").unwrap().is_enabled().unwrap());
        leview.press("{enter}").unwrap();
        let copy = format!("{}.{extension}", trimmed("Bay"));
        wait_for_title(&leview, &format!("{copy} - Leview"));
        assert_eq!(tags(&song.beside(&copy)), tags(&song.path));
        // The player does not read the tags of an MKA, and shows the name of its file.
        if is_exact {
            wait_for_name(&leview, "song-title", "Resaca");
        }
        assert!((seconds_of(&song.beside(&copy)) - 2.0).abs() < 0.2);
        assert!(song.is_intact());
        assert_eq!(song.names().len(), 2);
    }
}

/// The tests of FR-29/AC-1 with a song: the pointer, the buttons, and the part that plays before it is saved.
#[test]
fn a_part_is_chosen_and_played_before_saving() {
    let song = rising("Bay.mp3");
    let leview = song.edit();
    assert_eq!(name(&leview, "play"), play_name(false));
    // The cover and the texts are there while it is edited.
    leview.find("cover").unwrap();
    wait_for_name(&leview, "song-title", "Costa sur");
    leview
        .drag_in("trim-start", [0.5, 0.5], [12.0, 0.5])
        .unwrap();
    let start = seconds_at(&leview, "trim-start").unwrap();
    assert!(start > 1.0, "{start}");
    set(&leview, "trim-position", 14.0);
    leview.click("trim-start-here").unwrap();
    set(&leview, "trim-position", 16.0);
    leview.click("trim-end-here").unwrap();
    assert_eq!(seconds_at(&leview, "trim-start"), Some(14.0));
    assert_eq!(seconds_at(&leview, "trim-end"), Some(16.0));

    set(&leview, "trim-position", 40.0);
    leview.click("trim-play").unwrap();
    let plays = expected("Reproduciendo el tramo", "Playing selection");
    wait_for_name(&leview, "trim-play", plays);
    wait_for_name(
        &leview,
        "trim-play",
        expected("Reproducir el tramo", "Play selection"),
    );
    for _ in 0..2 {
        assert_eq!(name(&leview, "play"), play_name(false));
        let at = seconds_at(&leview, "trim-position").unwrap();
        assert!((at - 16.0).abs() < 0.06, "{at}");
        sleep(Duration::from_millis(500));
    }

    // Playback goes on being that of a player: its button, Space and the arrows.
    set(&leview, "trim-position", 30.0);
    leview.click("play").unwrap();
    wait_until_plays(&leview);
    leview.press(" ").unwrap();
    wait_for_name(&leview, "play", play_name(false));
    let at = seconds_at(&leview, "trim-position").unwrap();
    leview.press("{right}").unwrap();
    leview
        .wait_for("five seconds more", || {
            let now = seconds_at(&leview, "trim-position")?;
            ((now - at - 5.0).abs() < 0.3).then_some(())
        })
        .unwrap();
    song.is_alone();
}

/// FR-37/AC-2, as FR-29/AC-4.
#[test]
fn a_save_that_is_cancelled_leaves_the_editor_as_it_was() {
    let song = heavy();
    let leview = song.about_to_save_for_long();
    song.begin_long_save(&leview);
    leview
        .wait_for("some progress", || {
            seconds_at(&leview, "save-progress").filter(|now| *now > 0.0)
        })
        .unwrap();
    leview.press("{esc}").unwrap();
    let said = expected(
        "Guardado cancelado. No quedó ningún archivo.",
        "Save cancelled. No file was left behind.",
    );
    wait_for_name(&leview, "file-notice", said);
    song.is_alone();
    assert_eq!(ffmpeg_of(&leview), None);
    assert_eq!(seconds_at(&leview, "trim-start"), Some(1.0));
    leview.click("play").unwrap();
    wait_until_plays(&leview);
}

/// As FR-29/AC-7.
#[test]
fn closing_during_a_save_asks_whether_to_wait_or_to_cancel() {
    let song = heavy();
    let mut leview = song.about_to_save_for_long();
    song.begin_long_save(&leview);
    leview.close().unwrap();
    leview.find("save-leave").unwrap();
    leview.invoke("save-leave").unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
    song.is_alone();
    drop(leview);

    let leview = song.about_to_save_for_long();
    song.begin_long_save(&leview);
    leview.close().unwrap();
    leview.find("save-leave").unwrap();
    leview.press("{enter}").unwrap();
    wait_until_gone(&leview, "save-leave");
    let copy = format!("{}.mp3", trimmed("Bay"));
    let title = format!("{copy} - Leview");
    // It takes longer than what is waited for once.
    assert!((0..4).any(|_| leview.titled(&title).is_ok()));
    assert!(song.is_intact());
    assert_eq!(song.names(), [copy.as_str(), "Bay.mp3"]);
}

/// BR-08: a window that nobody sees is not drawn, and it has to notice the end of its save all the same.
#[test]
fn a_minimised_window_lets_the_session_end_once_it_has_saved() {
    const LIMIT: Duration = Duration::from_secs(5);
    let song = heavy();
    for is_asked_before in [false, true] {
        let mut leview = song.about_to_save_for_long();
        song.begin_long_save(&leview);
        leview.minimise(true).unwrap();
        if is_asked_before {
            assert!(!ask_to_end_session(leview.process(), false, LIMIT));
        }
        let copy = format!("{}.mp3", trimmed("Bay"));
        let is_saved = || (song.names() == [copy.as_str(), "Bay.mp3"]).then_some(());
        // It takes longer than what is waited for once.
        assert!((0..4).any(|_| leview.wait_for("the copy", is_saved).is_ok()));
        // Leview may need a moment after the file is there.
        sleep(Duration::from_secs(2));
        assert!(
            ask_to_end_session(leview.process(), true, LIMIT),
            "asked before: {is_asked_before}"
        );
        assert!(leview.wait_for_exit().unwrap().success());
        fs::remove_file(song.path.with_file_name(&copy)).unwrap();
        song.is_alone();
    }
}

/// As FR-29/AC-8. Only the `ffmpeg.exe` of this Leview is ended.
#[test]
fn a_save_that_fails_says_so_and_can_be_tried_again() {
    let song = heavy();
    let leview = song.about_to_save_for_long();
    song.begin_long_save(&leview);
    end_ffmpeg(&leview);
    wait_until_gone(&leview, "save-progress");
    let said = said_in_dialog(&leview);
    println!("{said}");
    let title = expected("La canción no se guardó", "The song wasn’t saved");
    assert!(said.contains(title), "{said}");
    song.is_alone();
    // To try again is to go back to the name and the folder.
    leview.invoke("dialog-accept").unwrap();
    leview.find("save-name").unwrap();
    song.begin_long_save(&leview);
    let title = format!("{}.mp3 - Leview", trimmed("Bay"));
    assert!((0..4).any(|_| leview.titled(&title).is_ok()));
    assert!(song.is_intact());
    assert_eq!(song.names().len(), 2);
}

/// BR-01 with the song that is open. Its row of the queue says its new length.
#[test]
fn a_song_is_replaced_by_its_part() {
    let song = rising("Bay.mp3");
    let (own, picture) = (tags(&song.path), cover(&song.path));
    let leview = song.edit();
    choose_part(&leview);
    leview.press("{ctrl}s").unwrap();
    leview.find("save-name").unwrap();
    leview.click("save-replace").unwrap();
    let question = expected("¿Reemplazar Bay.mp3?", "Replace Bay.mp3?");
    wait_for_name(&leview, "dialog", question);
    assert!(song.is_intact());
    leview.click("dialog-accept").unwrap();
    let said = expected("Se reemplazó Bay.mp3", "Bay.mp3 was replaced");
    wait_for_name(&leview, "file-notice", said);
    assert_eq!(song.names(), ["Bay.mp3"]);
    assert!((seconds_of(&song.path) - 13.0).abs() < 0.2);
    assert_eq!(tags(&song.path), own);
    assert_eq!(cover(&song.path), picture);
    wait_for_title(&leview, "Bay.mp3 - Leview");
    wait_until_plays(&leview);
    leview.toggle("show-queue").unwrap();
    let row = || {
        let row = leview.find("song-1").ok()?;
        row.get_pattern::<UIValuePattern>().ok()?.get_value().ok()
    };
    leview
        .wait_for("the new length", || {
            row().filter(|value| value.contains("0:13")).map(|_| ())
        })
        .unwrap();
}

/// The player had let go of the song to replace it.
#[test]
fn a_replacement_that_is_cancelled_gives_the_song_back() {
    let song = heavy();
    let leview = song.about_to_save_for_long();
    leview.invoke("save-replace").unwrap();
    let question = expected("¿Reemplazar Bay.mp3?", "Replace Bay.mp3?");
    wait_for_name(&leview, "dialog", question);
    song.begin_long_save(&leview);
    leview.press("{esc}").unwrap();
    leview.find("file-notice").unwrap();
    song.is_alone();
    wait_until_enabled(&leview, "trim-start-here");
    assert_eq!(name(&leview, "play"), play_name(false));
    leview.press(" ").unwrap();
    wait_until_plays(&leview);
}

/// Copies of three samples of five seconds: `1.mp3`, `2.mp3` and `3.mp3`.
fn three() -> Media {
    let songs = Media::of(SONG, "2.mp3");
    for name in ["1.mp3", "3.mp3"] {
        fs::copy(&songs.path, songs.beside(name)).unwrap();
    }
    songs
}

/// The queue waits for whoever edits, and then the copy goes after the original.
#[test]
fn the_queue_waits_while_a_song_is_edited_and_then_has_the_copy() {
    let songs = three();
    let leview = songs.edit();
    set(&leview, "trim-position", 4.0);
    leview.click("play").unwrap();
    // To its end and further, and no other song plays.
    leview
        .wait_for("the end", || {
            (seconds_at(&leview, "trim-position")? > 4.9).then_some(())
        })
        .unwrap();
    sleep(Duration::from_secs(2));
    wait_for_title(&leview, "2.mp3 - Leview");
    set(&leview, "trim-start", 1.0);
    set(&leview, "trim-end", 4.5);
    let copy = format!("{}.mp3", trimmed("2"));
    save_copy(&leview, &copy);
    leview.toggle("show-queue").unwrap();
    for place in 1..=4 {
        leview.find(&format!("song-{place}")).unwrap();
    }
    assert!(!has(&leview, "song-5"));
    // The queue goes on from it by itself.
    wait_for_title(&leview, "3.mp3 - Leview");
}

/// Next and Previous while a song is edited, with their keys, which are the only ones that there are then.
#[test]
fn going_to_another_song_asks_about_the_edits() {
    let songs = three();
    let leview = songs.edit();
    // Without edits, it goes.
    leview.press("{pagedown}").unwrap();
    wait_for_title(&leview, "3.mp3 - Leview");
    assert!(!has(&leview, "trim-start"));
    leview.press("{pageup}").unwrap();
    wait_for_title(&leview, "2.mp3 - Leview");
    wait_until_enabled(&leview, "edit");
    leview.press("e").unwrap();
    leview.find("trim-start").unwrap();
    wait_until_enabled(&leview, "trim-start-here");

    // Three seconds after the beginning, Previous is only for this song, and what was done stays.
    set(&leview, "trim-end", 4.5);
    set(&leview, "trim-position", 4.0);
    leview.press("{pageup}").unwrap();
    leview
        .wait_for("the beginning", || {
            (seconds_at(&leview, "trim-position")? < 0.1).then_some(())
        })
        .unwrap();
    assert!(!has(&leview, "dialog"));
    assert_eq!(seconds_at(&leview, "trim-end"), Some(4.5));

    let ask = || {
        leview.press("{pagedown}").unwrap();
        let question = expected("¿Guardar los cambios?", "Save your changes?");
        wait_for_name(&leview, "dialog", question);
    };
    ask();
    leview.invoke("edit-stay").unwrap();
    wait_until_gone(&leview, "dialog");
    assert_eq!(seconds_at(&leview, "trim-end"), Some(4.5));
    wait_for_title(&leview, "2.mp3 - Leview");

    // To save is to go to that one, and not to the copy.
    ask();
    leview.press("{enter}").unwrap();
    leview.find("save-name").unwrap();
    leview.press("{enter}").unwrap();
    wait_for_title(&leview, "3.mp3 - Leview");
    wait_for_name(
        &leview,
        "file-notice",
        expected("Copia guardada", "Copy saved"),
    );
    assert!(songs.beside(&format!("{}.mp3", trimmed("2"))).exists());
    assert!(songs.is_intact());
}

/// What Windows shows of this Leview, which must be the only one that plays something.
fn shown(title: &str) -> Option<Session> {
    let all = Sessions::RequestAsync().ok()?.join().ok()?;
    let all = all.GetSessions().ok()?;
    let mut ours = all.into_iter().filter(|session| {
        let id = session.SourceAppUserModelId();
        id.is_ok_and(|id| id == ID)
    });
    let (session, None) = (ours.next()?, ours.next()) else {
        return None;
    };
    let about = session.TryGetMediaPropertiesAsync().ok()?.join().ok()?;
    (about.Title().ok()? == title).then_some(session)
}

/// Next in the controls of Windows, asked to the player of this test and not with the key, which could be for another.
#[test]
fn windows_goes_to_another_song_asking_about_the_edits() {
    let songs = three();
    let leview = songs.edit();
    set(&leview, "trim-end", 4.5);
    let session = leview
        .wait_for("the song in Windows", || shown("Costa sur"))
        .unwrap();
    session.TryPlayAsync().unwrap().join().unwrap();
    wait_for_name(&leview, "play", play_name(true));
    session.TrySkipNextAsync().unwrap().join().unwrap();
    let question = expected("¿Guardar los cambios?", "Save your changes?");
    wait_for_name(&leview, "dialog", question);
    wait_for_title(&leview, "2.mp3 - Leview");
    leview.press("{esc}").unwrap();
    wait_until_gone(&leview, "dialog");
    assert_eq!(seconds_at(&leview, "trim-end"), Some(4.5));
}

/// The copy plays at once in a shuffled queue too, and the others still sound once each.
#[test]
fn a_shuffled_queue_goes_on_after_the_copy() {
    let songs = three();
    let leview = Leview::start(&[&songs.path]).unwrap();
    leview.toggle("shuffle").unwrap();
    let leview = songs.edit_with(leview);
    set(&leview, "trim-end", 2.0);
    let copy = format!("{}.mp3", trimmed("2"));
    save_copy(&leview, &copy);
    let mut heard = vec![copy];
    while heard.len() < 3 {
        let title = leview
            .wait_for("another song", || {
                let title = leview.window().ok()?.get_name().ok()?;
                let song = title.strip_suffix(" - Leview")?.to_owned();
                (heard.last() != Some(&song)).then_some(song)
            })
            .unwrap();
        heard.push(title);
    }
    println!("{heard:?}");
    heard[1..].sort();
    assert_eq!(heard[1..], ["1.mp3", "3.mp3"]);
}

/// The player goes on where it was, with its speed.
#[test]
fn leaving_gives_the_player_back_as_it_was() {
    let song = rising("Bay.mp3");
    let leview = song.edit();
    set(&leview, "trim-end", 40.0);
    set(&leview, "trim-position", 20.0);
    leview.invoke("edit-leave").unwrap();
    leview.find("edit-stay").unwrap();
    // To discard is the other button.
    let discard = expected("Descartar", "Discard");
    let discard = leview.find_named(discard).unwrap();
    let id = discard.get_automation_id().unwrap();
    leview.click(&id).unwrap();
    wait_until_gone(&leview, "trim-start");
    assert_eq!(elapsed(&leview), Some(20));
    for id in [
        "previous",
        "play",
        "next",
        "shuffle",
        "repeat",
        "mute",
        "show-queue",
        "edit",
    ] {
        leview.find(id).unwrap();
    }
    leview.press(" ").unwrap();
    leview
        .wait_for("playback", || (elapsed(&leview)? >= 22).then_some(()))
        .unwrap();
    // It is the whole song again.
    leview.click_at("timeline", [0.8, 0.5]).unwrap();
    leview
        .wait_for("what is after the end that was discarded", || {
            (elapsed(&leview)? >= 47).then_some(())
        })
        .unwrap();
    song.is_alone();
}

/// FR-45 without the pointer, and what a screen reader is told.
#[test]
fn a_part_is_saved_with_the_keyboard() {
    let song = rising("-y it's 100% & \u{1F3B5}.mp3");
    let leview = song.edit();
    let mut seen = Vec::new();
    while seen.last().map(String::as_str) != Some("trim-end-here") {
        leview.press("{tab}").unwrap();
        sleep(Duration::from_millis(60));
        let part = leview.focused().unwrap();
        assert!(!part.get_name().unwrap().is_empty());
        let id = part.get_automation_id().unwrap();
        if id == "trim-start" {
            leview.press("{home}").unwrap();
            for _ in 0..3 {
                leview.press("{right}").unwrap();
            }
        }
        seen.push(id);
        assert!(seen.len() < 40, "{seen:?}");
    }
    println!("{seen:?}");
    for (id, role) in [
        ("edit-leave", ControlType::Button),
        ("trim-start", ControlType::Slider),
        ("trim-end", ControlType::Slider),
        ("trim-position", ControlType::Slider),
        ("play", ControlType::Button),
        ("trim-play", ControlType::Button),
        ("trim-start-here", ControlType::Button),
        ("trim-end-here", ControlType::Button),
    ] {
        assert!(seen.iter().any(|one| one == id), "{id} is not in {seen:?}");
        let part = leview.find(id).unwrap();
        assert_eq!(part.get_control_type().unwrap(), role, "{id}");
    }
    // What only a video has.
    for id in ["turn-left", "turn-right", "trim-mute"] {
        assert!(!has(&leview, id), "{id}");
    }
    let start_is = |wanted: f64| {
        leview
            .wait_for(&format!("the start at {wanted}"), || {
                ((seconds_at(&leview, "trim-start")? - wanted).abs() < 0.001).then_some(())
            })
            .unwrap();
    };
    start_is(0.3);
    for _ in 0..3 {
        leview.press("{ctrl}z").unwrap();
    }
    start_is(0.0);
    for _ in 0..3 {
        leview.press("{ctrl}y").unwrap();
    }
    start_is(0.3);
    let copy = format!("{}.mp3", trimmed("-y it's 100% & \u{1F3B5}"));
    save_copy(&leview, &copy);
    assert!(song.is_intact() && song.beside(&copy).exists());
    assert_eq!(song.names().len(), 2);
}

/// The least window, in both languages.
#[test]
fn everything_is_inside_the_narrowest_window() {
    let song = rising("Bay.mp3");
    let mut outside = Vec::new();
    for language in ["es", "en"] {
        let settings = format!(
            r#"{{"version":1,"background":false,"volume":0,"default_app_offer_done":true,"language":"{language}"}}"#
        );
        let leview = song.edit_with(Leview::start_with_settings(&[&song.path], &settings).unwrap());
        choose_part(&leview);
        let whole = ["cover", "song-title"];
        let out = trim::outside(&leview, &whole, || {});
        outside.extend(out.iter().map(|one| format!("in {language}, {one}")));
    }
    assert!(outside.is_empty(), "{outside:#?}");
}
