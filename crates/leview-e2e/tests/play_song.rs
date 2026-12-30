//! Music with real players: the window of the songs, their queue, and several files at once. The songs are those of
//! `cargo xtask fixtures`, and their volume is 0.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

mod common;

use std::collections::BTreeSet;
use std::num::NonZeroIsize;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};
use std::thread::{scope, sleep};
use std::time::{Duration, Instant};
use std::{env, fs};

use common::expected;
use leview_e2e::{Level, Leview, Picture, now_us};
use leview_win::process::children;
use leview_win::window::answer_time;
use uiautomation::UIElement;
use uiautomation::patterns::{UIRangeValuePattern, UIValuePattern};
use uiautomation::types::UIProperty;

/// P05/AC-4.
const RESPONSE: Duration = Duration::from_millis(100);

/// For the tests that look at the level of the sound: about 70 dB below the loudest, which nobody hears.
const VERY_LOW: &str =
    r#"{"version":1,"background":false,"volume":15,"default_app_offer_done":true}"#;
/// The samples are a tone of 1/8, and mpv multiplies them by the cube of the volume.
const TONE: f32 = 0.125 * 0.15 * 0.15 * 0.15;

fn samples() -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/fixtures")
        .canonicalize()
        .unwrap();
    PathBuf::from(path.to_string_lossy().trim_start_matches(r"\\?\"))
}

/// A folder of a test, which ends with this value.
struct Folder(PathBuf);

impl Folder {
    /// With copies of these samples, each one with its new name.
    fn with(files: &[(&str, &str)]) -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let count = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("leview-e2e-song-{}-{count}", std::process::id());
        let folder = Self(env::temp_dir().join(name));
        fs::create_dir_all(&folder.0).unwrap();
        for (sample, name) in files {
            let copy = folder.file(name);
            // It may be in a folder inside this one.
            fs::create_dir_all(copy.parent().unwrap()).unwrap();
            fs::copy(samples().join(sample), copy).unwrap();
        }
        folder
    }

    /// Songs of three seconds with these names.
    fn of_songs(names: &[&str]) -> Self {
        let files: Vec<_> = names.iter().map(|name| ("audio/mp3.mp3", *name)).collect();
        Self::with(&files)
    }

    fn file(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// The file that the title of the only window says.
fn playing(leview: &Leview) -> Option<String> {
    let title = leview.window().ok()?.get_name().ok()?;
    Some(title.strip_suffix(" - Leview")?.to_owned())
}

#[track_caller]
fn wait_until_plays(leview: &Leview, file: &str) {
    let plays = leview.wait_for(file, || (playing(leview)? == file).then_some(()));
    plays.unwrap();
}

/// The file that plays once it is not `last`: a worker says that a song sounds before the window has its name.
#[track_caller]
fn wait_for_another(leview: &Leview, last: Option<&String>) -> String {
    let another = leview.wait_for("the name of another song", || {
        playing(leview).filter(|name| last != Some(name))
    });
    another.unwrap()
}

/// Windows ends the workers when Leview has ended, which takes it a moment.
#[track_caller]
fn assert_ended(workers: &[u32]) {
    let limit = Instant::now() + Duration::from_secs(2);
    for worker in workers {
        while leview_win::process::is_running(*worker) {
            assert!(Instant::now() < limit, "{worker} lives");
            sleep(Duration::from_millis(20));
        }
    }
}

/// Waits until that many songs have sounded.
#[track_caller]
fn wait_until_sounds(leview: &Leview, count: usize) {
    let sounds = leview.wait_for(&format!("sound number {count}"), || {
        (leview.times_of("audio_started").ok()?.len() >= count).then_some(())
    });
    sounds.unwrap();
}

fn name_of(leview: &Leview, id: &str) -> String {
    leview.find(id).unwrap().get_name().unwrap()
}

#[track_caller]
fn wait_for_name(leview: &Leview, id: &str, name: &str) {
    let named = leview.wait_for(name, || {
        (leview.find(id).ok()?.get_name().ok()? == name).then_some(())
    });
    named.unwrap();
}

/// Seconds that the song says that have passed.
fn elapsed(leview: &Leview) -> u64 {
    let text = name_of(leview, "elapsed");
    let clock = text.rsplit(' ').next().unwrap_or_default().to_owned();
    let parts = clock.split(':').map(|part| part.parse::<u64>().unwrap());
    parts.fold(0, |total, part| total * 60 + part)
}

/// FR-01/AC-4, FR-33/AC-1 and FR-34/AC-1.
#[test]
fn the_fourth_song_of_a_folder_plays_and_the_fifth_follows() {
    let leview = Leview::start(&[samples().join("music/04 Marea baja.flac")]).unwrap();
    wait_until_sounds(&leview, 1);
    wait_until_plays(&leview, "04 Marea baja.flac");
    wait_for_name(&leview, "song-title", "Marea baja");
    for text in ["Los Faroles", "Costa sur"] {
        leview.find_named(text).unwrap();
    }
    let cover = leview.find("cover").unwrap();
    assert_eq!(
        cover.get_name().unwrap(),
        expected("Portada de Costa sur", "Cover of Costa sur")
    );
    // The corners of the card of the samples.
    let picture = Picture::of(&cover).unwrap();
    let [width, height] = picture.size();
    for (at, colour) in [
        ([0.1, 0.1], [220, 40, 40]),
        ([0.9, 0.1], [40, 170, 70]),
        ([0.1, 0.9], [50, 80, 210]),
    ] {
        let [x, y]: [f64; 2] = at;
        let (x, y) = (x * f64::from(width), y * f64::from(height));
        let seen = picture.at(x as u32, y as u32).unwrap();
        let is_like = seen
            .iter()
            .zip(colour)
            .all(|(one, other)| one.abs_diff(other) < 30);
        assert!(is_like, "{seen:?} and not {colour:?} at {at:?}");
    }

    wait_until_plays(&leview, "05 Boya.m4a");
    wait_for_name(&leview, "song-title", "Boya");
    wait_until_sounds(&leview, 2);
    // A song without tags has the name of its file.
    leview.toggle("show-queue").unwrap();
    leview.find("song-5").unwrap().set_focus().unwrap();
    leview.press("{End}").unwrap();
    leview.invoke("song-13").unwrap();
    wait_until_plays(&leview, "voice memo 1.m4a");
    wait_for_name(&leview, "song-title", "voice memo 1");
    leview.find("no-cover").unwrap();
}

/// FR-34/AC-2, with the keys and the buttons.
#[test]
fn previous_goes_back_or_starts_the_song_again() {
    let leview = Leview::start(&[samples().join("music/02 Sal en las ventanas.flac")]).unwrap();
    wait_until_sounds(&leview, 1);
    leview.press("{PageDown}").unwrap();
    wait_until_plays(&leview, "03 Bruma.ogg");
    wait_until_sounds(&leview, 2);
    leview.click("previous").unwrap();
    wait_until_plays(&leview, "02 Sal en las ventanas.flac");
    wait_until_sounds(&leview, 3);
    leview
        .wait_for("three seconds", || (elapsed(&leview) >= 3).then_some(()))
        .unwrap();
    leview.press("{PageUp}").unwrap();
    leview
        .wait_for("the beginning", || (elapsed(&leview) < 2).then_some(()))
        .unwrap();
    assert_eq!(playing(&leview).unwrap(), "02 Sal en las ventanas.flac");
}

/// FR-34/AC-3 and FR-34/AC-4.
#[test]
fn shuffle_plays_all_once_and_repeat_says_what_comes_after() {
    let names = ["1.mp3", "2.mp3", "3.mp3", "4.mp3"];
    let folder = Folder::of_songs(&names);
    let leview = Leview::start(&[folder.file("2.mp3")]).unwrap();
    wait_until_sounds(&leview, 1);
    leview.toggle("shuffle").unwrap();
    let mut heard = vec![playing(&leview).unwrap()];
    for count in 2..=names.len() {
        wait_until_sounds(&leview, count);
        heard.push(wait_for_another(&leview, heard.last()));
    }
    let different: BTreeSet<_> = heard.iter().collect();
    assert_eq!(different.len(), names.len(), "{heard:?}");
    wait_for_name(
        &leview,
        "play",
        expected("Reproducir de nuevo", "Play again"),
    );
    assert!(!leview.find("next").unwrap().is_enabled().unwrap());
    sleep(Duration::from_secs(1));
    assert_eq!(leview.times_of("audio_started").unwrap().len(), names.len());

    // The same song again and again.
    leview.invoke("repeat").unwrap();
    leview.invoke("repeat").unwrap();
    wait_for_name(
        &leview,
        "repeat",
        expected("Repetir esta canción", "Repeat this song"),
    );
    let last = playing(&leview).unwrap();
    leview.press(" ").unwrap();
    wait_until_sounds(&leview, 6);
    assert_eq!(playing(&leview).unwrap(), last);
}

/// FR-34/AC-4.
#[test]
fn repeating_all_goes_back_to_the_first_song() {
    let folder = Folder::of_songs(&["1.mp3", "2.mp3"]);
    let leview = Leview::start(&[folder.file("2.mp3")]).unwrap();
    wait_until_sounds(&leview, 1);
    leview.click("repeat").unwrap();
    wait_until_plays(&leview, "1.mp3");
    wait_until_plays(&leview, "2.mp3");
}

/// FR-34/AC-5 and P05/AC-3.
#[test]
fn songs_that_cannot_be_played_are_passed_over_and_told() {
    let leview = Leview::start(&[samples().join("music-broken/1 Bruma.mp3")]).unwrap();
    wait_until_sounds(&leview, 1);
    wait_until_plays(&leview, "4 Faro.mp3");
    wait_until_sounds(&leview, 2);
    assert_eq!(
        name_of(&leview, "notice"),
        expected(
            "2 canciones no se pueden reproducir, así que se omitieron",
            "2 songs can’t be played, so they were skipped"
        )
    );
    leview.toggle("show-queue").unwrap();
    let failed = expected("No se puede reproducir", "Can’t be played");
    for (row, said) in [("song-1", false), ("song-2", true), ("song-3", true)] {
        let row = leview.find(row).unwrap();
        let description = row.get_property_value(UIProperty::FullDescription).unwrap();
        assert_eq!(description.get_string().unwrap() == failed, said, "{row:?}");
    }
    drop(leview);

    let leview = Leview::start(&[samples().join("music-hopeless/2 Boya.m4a")]).unwrap();
    leview.invoke("repeat").unwrap();
    wait_for_name(
        &leview,
        "notice",
        expected(
            "Ninguna de estas canciones se puede reproducir",
            "None of these songs can be played",
        ),
    );
    let tried = leview.times_of("open_failed").unwrap().len();
    sleep(Duration::from_secs(2));
    assert_eq!(leview.times_of("open_failed").unwrap().len(), tried);
    assert!(leview.times_of("audio_started").unwrap().is_empty());
}

/// FR-33/AC-3.
#[test]
fn it_goes_on_minimised_and_ends_with_its_window() {
    let folder = Folder::of_songs(&["1.mp3", "2.mp3", "3.mp3"]);
    let mut leview = Leview::start(&[folder.file("1.mp3")]).unwrap();
    wait_until_sounds(&leview, 1);
    leview.minimise(true).unwrap();
    wait_until_sounds(&leview, 2);
    wait_until_sounds(&leview, 3);
    leview.minimise(false).unwrap();
    wait_until_plays(&leview, "3.mp3");
    let workers = children(leview.process()).unwrap();
    assert!(!workers.is_empty());
    leview.close().unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
    assert_ended(&workers);
}

/// FR-02/AC-1 and FR-32/AC-1: every kind of song, one after another in the same window.
#[test]
fn songs_that_are_opened_together_play_one_after_another() {
    const NAMES: [&str; 18] = [
        "mp3.mp3",
        "aac.m4a",
        "alac.m4a",
        "flac.flac",
        "pcm.wav",
        "vorbis.ogg",
        "opus.opus",
        "wma.wma",
        "pcm.aiff",
        "adts.aac",
        "deep.flac",
        "little.aifc",
        "ape.ape",
        "ac3.ac3",
        "dts.dts",
        "narrow.amr",
        "wide.amr",
        "flac.mka",
    ];
    let songs = NAMES.map(|name| samples().join("audio").join(name));
    let leview = Leview::start(&songs).unwrap();
    let mut heard = Vec::new();
    for count in 1..=NAMES.len() {
        wait_until_sounds(&leview, count);
        heard.push(wait_for_another(&leview, heard.last()));
    }
    assert_eq!(heard, NAMES);
    wait_for_name(
        &leview,
        "play",
        expected("Reproducir de nuevo", "Play again"),
    );
    assert_eq!(leview.window_count().unwrap(), 1);
    assert!(leview.times_of("open_failed").unwrap().is_empty());
    assert!(leview.times_of("playback_failed").unwrap().is_empty());
}

/// FR-02 and FR-04/AC-2: with the Open command, dropped files and the command line.
#[test]
fn several_files_get_the_windows_that_they_need() {
    let titles = |leview: &Leview, files: &[&str]| {
        let wanted: Vec<_> = files
            .iter()
            .map(|file| format!("{file} - Leview"))
            .collect();
        leview
            .wait_for(&format!("{wanted:?}"), || {
                (leview.titles().ok()? == wanted).then_some(())
            })
            .unwrap();
    };
    let folder = Folder::with(&[
        ("image/sample.png", "a.png"),
        ("image/sample.jpg", "b.jpg"),
        ("image/sample.gif", "c.gif"),
        ("audio/mp3.mp3", "1.mp3"),
        ("audio/mp3.mp3", "2.mp3"),
        ("audio/mp3.mp3", "3.mp3"),
        ("audio/mp3.mp3", "4.mp3"),
    ]);
    let files =
        |names: &[&str]| -> Vec<PathBuf> { names.iter().map(|name| folder.file(name)).collect() };
    const NOTHING: [&str; 0] = [];

    // Two images and four songs, with the Open command.
    let leview = Leview::start(&NOTHING).unwrap();
    leview.find("open").unwrap();
    leview.press("{Ctrl}o").unwrap();
    let chosen = files(&["a.png", "b.jpg", "1.mp3", "2.mp3", "3.mp3", "4.mp3"]);
    let chosen: Vec<_> = chosen.iter().map(PathBuf::as_path).collect();
    leview.choose_all(&chosen).unwrap();
    // The window of the songs goes on with the next one.
    leview
        .wait_for("three windows", || {
            let titles = leview.titles().ok()?;
            let images = titles.iter().filter(|title| title.contains(".mp3")).count();
            (titles.len() == 3 && images == 1).then_some(())
        })
        .unwrap();
    drop(leview);

    // Three images, dropped.
    let leview = Leview::start(&NOTHING).unwrap();
    let images = files(&["a.png", "b.jpg", "c.gif"]);
    let images: Vec<_> = images.iter().map(PathBuf::as_path).collect();
    leview.drop_files(&images, "open", || Ok(())).unwrap();
    titles(&leview, &["a.png", "b.jpg", "c.gif"]);
    drop(leview);

    // And with the command line, while Leview is running with its start screen.
    let leview = Leview::start(&NOTHING).unwrap();
    leview.find("open").unwrap();
    leview
        .start_later(&files(&["a.png", "b.jpg", "c.gif"]))
        .unwrap();
    titles(&leview, &["a.png", "b.jpg", "c.gif"]);
}

/// FR-02/AC-4.
#[test]
fn more_than_ten_windows_are_asked_for_first() {
    let names: Vec<_> = (1..=14).map(|number| format!("{number}.png")).collect();
    let pairs: Vec<_> = names
        .iter()
        .map(|name| ("image/sample.png", name.as_str()))
        .collect();
    let folder = Folder::with(&pairs);
    let files: Vec<_> = names.iter().map(|name| folder.file(name)).collect();
    let leview = Leview::start(&files).unwrap();
    let title = expected("¿Abrir 14 ventanas?", "Open 14 windows?");
    wait_for_name(&leview, "dialog", title);
    assert_eq!(leview.window_count().unwrap(), 1);
    // The focus does not leave the dialog.
    let mut reached = BTreeSet::new();
    for _ in 0..5 {
        leview.press("{Tab}").unwrap();
        sleep(Duration::from_millis(150));
        reached.insert(leview.focused().unwrap().get_automation_id().unwrap());
    }
    assert_eq!(
        reached,
        ["dialog-accept", "dialog-cancel"].map(String::from).into()
    );
    leview.press("{esc}").unwrap();
    leview.find("open").unwrap();
    assert_eq!(leview.window_count().unwrap(), 1);

    leview.start_later(&files).unwrap();
    wait_for_name(&leview, "dialog", title);
    leview.click("dialog-accept").unwrap();
    leview
        .wait_for("fourteen windows", || {
            (leview.window_count().ok()? == 14).then_some(())
        })
        .unwrap();
}

/// An MP4 can be a song.
#[test]
fn a_video_without_picture_opens_the_window_of_the_songs() {
    let leview = Leview::start(&[samples().join("audio/sound-only.mp4")]).unwrap();
    wait_until_sounds(&leview, 1);
    wait_for_name(&leview, "song-title", "sound-only");
    leview.find("show-queue").unwrap();
    // It has sounded only once.
    assert_eq!(leview.times_of("audio_started").unwrap().len(), 1);
}

/// P05/AC-4 with the program that users have.
#[test]
fn a_folder_of_five_thousand_songs_does_not_stop_the_window() {
    let song = samples().join("music-5000/Song 2500.mp3");
    let leview = Leview::start_optimised(&[song]).unwrap();
    let window = leview.window().unwrap().get_native_window_handle().unwrap();
    let window = NonZeroIsize::new(window.into()).unwrap();
    let goes_on = AtomicBool::new(true);
    scope(|scope| {
        let watching = scope.spawn(|| {
            let mut slowest = Duration::ZERO;
            while goes_on.load(Ordering::Relaxed) {
                let time = answer_time(window, Duration::from_secs(5)).unwrap();
                slowest = slowest.max(time);
                sleep(Duration::from_millis(1));
            }
            slowest
        });
        wait_until_sounds(&leview, 1);
        leview.toggle("show-queue").unwrap();
        leview.find("song-2500").unwrap();
        // From one place to another, with the keys and with other orders.
        leview.find("song-2500").unwrap().set_focus().unwrap();
        for keys in ["{End}", "{Home}", "{End}"] {
            leview.press(keys).unwrap();
            let place = if keys == "{Home}" {
                "song-1"
            } else {
                "song-5000"
            };
            leview.find(place).unwrap();
        }
        leview.toggle("shuffle").unwrap();
        leview.find("song-1").unwrap();
        leview.toggle("shuffle").unwrap();
        leview.press("{PageDown}").unwrap();
        sleep(Duration::from_secs(1));
        goes_on.store(false, Ordering::Relaxed);
        let slowest = watching.join().unwrap();
        println!("The window took {slowest:?} at most");
        assert!(slowest < RESPONSE, "the window took {slowest:?}");
    });
    // The time from the press to what is seen, as in the other measurements.
    let start = Instant::now();
    leview.toggle("show-queue").unwrap();
    leview
        .wait_for("the closed queue", || {
            let queue = leview.parts_of_window(&leview.window().ok()?).ok()?;
            let is_open = queue
                .iter()
                .any(|part| part.get_automation_id().is_ok_and(|id| id == "queue"));
            (!is_open).then_some(())
        })
        .unwrap();
    println!("The queue closed in {:?}", start.elapsed());
}

/// How much of the time there was sound, from 0 to 1. Silence is not sound.
fn sounding(levels: &[Level]) -> f64 {
    assert!(!levels.is_empty(), "nobody was listening");
    let sounding = levels.iter().filter(|level| level.peak > Some(TONE / 20.0));
    sounding.count() as f64 / levels.len() as f64
}

fn loudest(levels: &[Level]) -> f32 {
    let peaks = levels.iter().filter_map(|level| level.peak);
    peaks.fold(0.0, f32::max)
}

/// The names in the queue, which has to be open, and the number of the one that plays.
fn rows(leview: &Leview) -> (Vec<String>, Vec<usize>) {
    let is_current = |row: &UIElement| {
        let description = row.get_property_value(UIProperty::FullDescription).ok()?;
        Some(description.get_string().ok()? == expected("En reproducción", "Now playing"))
    };
    let mut names = Vec::new();
    let mut current = Vec::new();
    for part in leview.parts_of("queue").unwrap() {
        let id = part.get_automation_id().unwrap_or_default();
        let Some(Ok(number)) = id.strip_prefix("song-").map(str::parse::<usize>) else {
            continue;
        };
        assert_eq!(number, names.len() + 1, "the rows are not in order");
        names.push(part.get_name().unwrap());
        if is_current(&part) == Some(true) {
            current.push(number);
        }
    }
    (names, current)
}

fn stem(file: &str) -> String {
    file.trim_end_matches(".mp3").to_owned()
}

/// FR-32/AC-1: what each required format gives to Windows is the tone of the samples, and not only a time that
/// goes on.
#[test]
fn each_required_format_really_sounds() {
    const NAMES: [&str; 9] = [
        "mp3.mp3",
        "aac.m4a",
        "alac.m4a",
        "flac.flac",
        "pcm.wav",
        "vorbis.ogg",
        "opus.opus",
        "wma.wma",
        "pcm.aiff",
    ];
    // The first one lasts while the listener starts.
    let mut songs = vec![samples().join("bench/song/Marea baja.mp3")];
    songs.extend(NAMES.map(|name| samples().join("audio").join(name)));
    let leview = Leview::start_with_settings(&songs, VERY_LOW).unwrap();
    wait_until_sounds(&leview, 1);
    let listener = leview.listen().unwrap();
    leview.invoke("next").unwrap();
    for count in 2..=songs.len() {
        wait_until_sounds(&leview, count);
    }
    wait_for_name(
        &leview,
        "play",
        expected("Reproducir de nuevo", "Play again"),
    );
    let starts = leview.times_of("audio_started").unwrap();
    assert_eq!(starts.len(), songs.len());
    for (name, start) in NAMES.iter().zip(&starts[1..]) {
        // Each one lasts three seconds.
        let levels = listener.between(start + 300_000, start + 2_500_000);
        let (part, peak) = (sounding(&levels), loudest(&levels));
        println!(
            "{name}: sound {:.0} % of the time, up to {peak:e}",
            part * 100.0
        );
        assert!(part > 0.95, "{name} sounds {part} of the time");
        assert!(
            (TONE / 2.0..TONE * 2.0).contains(&peak),
            "{name} sounds at {peak:e} and not at {TONE:e}"
        );
    }
    // What Windows had already been given comes out before the silence.
    sleep(Duration::from_millis(500));
    let after = listener.during(Duration::from_secs(1));
    assert!(sounding(&after) == 0.0, "it goes on: {after:?}");
}

/// P05/AC-3, as the window opens: with repeat off, wherever it starts, and with songs that were opened together.
#[test]
fn a_queue_where_nothing_plays_stops_by_itself() {
    let file = |name: &str| samples().join("music-hopeless").join(name);
    let all = ["1 Bruma.mp3", "2 Boya.m4a", "3 Muelle 9.flac"];
    let mut openings: Vec<_> = all.iter().map(|name| vec![file(name)]).collect();
    openings.push(all.iter().map(|name| file(name)).collect());
    for files in openings {
        let leview = Leview::start(&files).unwrap();
        wait_for_name(
            &leview,
            "notice",
            expected(
                "Ninguna de estas canciones se puede reproducir",
                "None of these songs can be played",
            ),
        );
        assert_eq!(
            name_of(&leview, "repeat"),
            expected("Repetición desactivada", "Repeat off")
        );
        sleep(Duration::from_secs(2));
        // Each one was tried once.
        assert_eq!(leview.times_of("open_failed").unwrap().len(), all.len());
        assert_eq!(leview.times_of("queue_stopped").unwrap().len(), 1);
        assert!(leview.times_of("audio_started").unwrap().is_empty());
        assert_eq!(leview.window_count().unwrap(), 1);
    }
}

/// FR-34/AC-3 and FR-35/AC-1: two whole rounds that nobody touches, and the queue says them before.
#[test]
fn every_round_of_a_shuffled_queue_has_every_song_once() {
    let names = [1, 2, 3, 4, 5, 6, 7, 8].map(|number| format!("{number}.mp3"));
    let files = names
        .each_ref()
        .map(|name| ("audio/plain/mp3.mp3", name.as_str()));
    let folder = Folder::with(&files);
    let leview = Leview::start(&[folder.file("3.mp3")]).unwrap();
    wait_until_sounds(&leview, 1);
    leview.toggle("shuffle").unwrap();
    leview.invoke("repeat").unwrap();
    wait_for_name(&leview, "repeat", expected("Repetir todo", "Repeat all"));
    leview.toggle("show-queue").unwrap();
    for round in 0..2 {
        let mut heard = Vec::new();
        let mut said = Vec::new();
        for turn in 1..=names.len() {
            wait_until_sounds(&leview, round * names.len() + turn);
            // The worker says it before the window has the name and the mark.
            let shown = leview.wait_for(&format!("the mark and the name of song {turn}"), || {
                let (rows, current) = rows(&leview);
                let name = stem(&playing(&leview)?);
                (current == [turn] && rows.get(turn - 1) == Some(&name)).then_some((name, rows))
            });
            let (name, rows) = shown.unwrap();
            heard.push(name);
            if turn == 1 {
                said = rows;
            }
        }
        assert_eq!(heard, said, "round {round} is not what the queue said");
        let mut all = heard.clone();
        all.sort();
        assert_eq!(all, names.each_ref().map(|name| stem(name)), "{heard:?}");
        println!("Round {round}: {heard:?}");
    }
}

/// FR-33/AC-3: longer than the worker of the tags lives without requests.
#[test]
fn a_long_song_goes_on_minimised_and_is_silent_once_closed() {
    let folder = Folder::with(&[
        ("bench/song/Marea baja.mp3", "1.mp3"),
        ("music/03 Bruma.ogg", "2.ogg"),
    ]);
    let mut leview = Leview::start_with_settings(&[folder.file("1.mp3")], VERY_LOW).unwrap();
    wait_until_sounds(&leview, 1);
    wait_for_name(&leview, "song-title", "Marea baja");
    let listener = leview.listen().unwrap();
    leview.minimise(true).unwrap();
    let from = now_us();
    sleep(Duration::from_secs(36));
    assert_eq!(leview.times_of("worker_idle").unwrap().len(), 1);
    let left = children(leview.process()).unwrap();
    assert_eq!(left.len(), 1, "only the player goes on");
    let part = sounding(&listener.between(from, now_us()));
    println!("Minimised, it sounds {:.1} % of the time", part * 100.0);
    assert!(part > 0.98, "it sounds {part} of the time");
    leview.minimise(false).unwrap();
    leview
        .wait_for("the time", || (elapsed(&leview) >= 36).then_some(()))
        .unwrap();
    // The worker comes back for the tags of the next one.
    leview.invoke("next").unwrap();
    wait_for_name(&leview, "song-title", "Bruma");
    wait_until_sounds(&leview, 2);
    leview.invoke("previous").unwrap();
    wait_until_sounds(&leview, 3);

    leview.minimise(true).unwrap();
    assert!(sounding(&listener.during(Duration::from_secs(1))) > 0.9);
    let workers = children(leview.process()).unwrap();
    leview.close().unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
    assert_ended(&workers);
    let after = listener.during(Duration::from_secs(1));
    assert!(after.iter().all(|level| level.peak.is_none()), "{after:?}");
}

/// How files get to Leview.
#[derive(Clone, Copy, Debug)]
enum Way {
    OpenCommand,
    Dropped,
    CommandLine,
}

const WAYS: [Way; 3] = [Way::OpenCommand, Way::Dropped, Way::CommandLine];

/// Gives these files to a start screen.
fn give(leview: &Leview, files: &[PathBuf], way: Way) {
    let paths: Vec<_> = files.iter().map(PathBuf::as_path).collect();
    leview.find("open").unwrap();
    match way {
        Way::OpenCommand => {
            leview.press("{Ctrl}o").unwrap();
            leview.choose_all(&paths).unwrap();
        }
        Way::Dropped => leview.drop_files(&paths, "open", || Ok(())).unwrap(),
        Way::CommandLine => leview.start_later(files).unwrap(),
    }
}

fn start_screen() -> Leview {
    const NOTHING: [&str; 0] = [];
    Leview::start(&NOTHING).unwrap()
}

fn wait_for_titles(leview: &Leview, files: &[&str]) {
    let wanted: Vec<_> = files
        .iter()
        .map(|file| format!("{file} - Leview"))
        .collect();
    let mut last = Vec::new();
    let found = leview.wait_for(&format!("{wanted:?}"), || {
        last = leview.titles().ok()?;
        (last == wanted).then_some(())
    });
    if let Err(error) = found {
        panic!("the windows are {last:?}\n{error}");
    }
}

/// FR-02/AC-1, AC-2 and AC-3 and FR-04/AC-2, each one in each way.
#[test]
fn each_way_to_open_several_files_gives_the_same_windows() {
    const LONG: &str = "bench/song/Marea baja.mp3";
    const SONG: &str = "audio/plain/mp3.mp3";
    let numbers =
        ["02", "03", "04", "05", "06", "07", "08", "09", "10"].map(|n| format!("{n}.mp3"));
    let mut files = vec![
        ("image/sample.png", "a.png"),
        ("image/sample.jpg", "b.jpg"),
        ("image/sample.gif", "c.gif"),
        (LONG, "01.mp3"),
        // Two more that nobody chooses.
        (SONG, "00.mp3"),
        (SONG, "11.mp3"),
    ];
    files.extend(numbers.iter().map(|name| (SONG, name.as_str())));
    let folder = Folder::with(&files);
    for way in WAYS {
        println!("{way:?}");
        // Ten songs.
        let mut songs = vec![folder.file("01.mp3")];
        songs.extend(numbers.iter().map(|name| folder.file(name)));
        let leview = start_screen();
        give(&leview, &songs, way);
        wait_until_plays(&leview, "01.mp3");
        wait_until_sounds(&leview, 1);
        assert_eq!(leview.window_count().unwrap(), 1, "{way:?}");
        leview.toggle("show-queue").unwrap();
        let mut wanted = vec!["Marea baja".to_owned()];
        wanted.extend(numbers.iter().map(|name| stem(name)));
        leview
            .wait_for("the ten songs", || {
                (rows(&leview) == (wanted.clone(), vec![1])).then_some(())
            })
            .unwrap();
        drop(leview);

        // Three images.
        let leview = start_screen();
        give(
            &leview,
            &["a.png", "b.jpg", "c.gif"].map(|name| folder.file(name)),
            way,
        );
        wait_for_titles(&leview, &["a.png", "b.jpg", "c.gif"]);
        drop(leview);

        // Two images and four songs.
        let some = ["a.png", "01.mp3", "02.mp3", "b.jpg", "03.mp3", "04.mp3"];
        let leview = start_screen();
        give(&leview, &some.map(|name| folder.file(name)), way);
        wait_for_titles(&leview, &["01.mp3", "a.png", "b.jpg"]);
        wait_until_sounds(&leview, 1);
        let music = leview.titled("01.mp3 - Leview").unwrap();
        assert!(
            leview
                .find_in(&music, "next")
                .unwrap()
                .is_enabled()
                .unwrap()
        );
    }
}

/// FR-02/AC-4 in the ways that `more_than_ten_windows_are_asked_for_first` does not try, and its edges.
#[test]
fn the_question_about_many_windows_comes_in_each_way_and_holds_the_focus() {
    let names: Vec<_> = (1..=11).map(|number| format!("{number}.png")).collect();
    let mut files: Vec<_> = names
        .iter()
        .map(|name| ("image/sample.png", name.as_str()))
        .collect();
    files.extend([("audio/mp3.mp3", "1.mp3"), ("audio/mp3.mp3", "2.mp3")]);
    let folder = Folder::with(&files);
    let all: Vec<_> = files.iter().map(|(_, name)| folder.file(name)).collect();
    // The songs have a window too.
    let title = expected("¿Abrir 12 ventanas?", "Open 12 windows?");
    for way in WAYS {
        println!("{way:?}");
        let leview = start_screen();
        give(&leview, &all, way);
        wait_for_name(&leview, "dialog", title);
        assert_eq!(leview.window_count().unwrap(), 1, "{way:?}");
        assert!(leview.times_of("load_started").unwrap().is_empty());
        leview.window().unwrap().set_focus().unwrap();
        for keys in ["{Tab}", "{Shift}{Tab}"] {
            let mut reached = BTreeSet::new();
            for _ in 0..5 {
                leview.press(keys).unwrap();
                sleep(Duration::from_millis(150));
                reached.insert(leview.focused().unwrap().get_automation_id().unwrap());
            }
            let buttons = ["dialog-accept", "dialog-cancel"].map(String::from);
            assert_eq!(reached, buttons.into(), "{keys}");
        }
        leview.press("{esc}").unwrap();
        wait_for_start_screen(&leview);
        assert_eq!(leview.window_count().unwrap(), 1, "{way:?}");
        // The start screen still answers, and Enter is yes. Dropped files after a key have a test of their own.
        give(&leview, &all, Way::CommandLine);
        wait_for_name(&leview, "dialog", title);
        leview.window().unwrap().set_focus().unwrap();
        leview.press("{enter}").unwrap();
        leview
            .wait_for("twelve windows", || {
                (leview.window_count().ok()? == 12).then_some(())
            })
            .unwrap();
        let titles = leview.titles().unwrap();
        let songs = titles.iter().filter(|title| title.contains(".mp3")).count();
        assert_eq!(songs, 1, "{titles:?}");
    }
    // Ten are not too many.
    let leview = start_screen();
    give(&leview, &all[..10], Way::CommandLine);
    leview
        .wait_for("ten windows", || {
            (leview.window_count().ok()? == 10).then_some(())
        })
        .unwrap();
}

/// P05/AC-5 with FR-21/AC-1, AC-2 and AC-3 and FR-45: the time, the names and what sounds.
#[test]
fn the_keys_play_jump_and_change_the_volume_of_a_song() {
    let song = samples().join("bench/song/Marea baja.mp3");
    let leview = Leview::start_with_settings(&[song], VERY_LOW).unwrap();
    wait_until_sounds(&leview, 1);
    let listener = leview.listen().unwrap();
    // Without the moment in which it changes.
    let hear = || {
        sleep(Duration::from_millis(400));
        listener.during(Duration::from_millis(800))
    };
    let volume_is = |wanted: f64, how: &str| {
        leview
            .wait_for(&format!("volume {wanted} with {how}"), || {
                let volume = leview.find("volume").ok()?;
                let volume = volume.get_pattern::<UIRangeValuePattern>().ok()?;
                (volume.get_value().ok()? == wanted).then_some(())
            })
            .unwrap();
    };
    let moves_to = |wanted: u64, how: &str| {
        leview
            .wait_for(&format!("{wanted} s with {how}"), || {
                (elapsed(&leview) == wanted).then_some(())
            })
            .unwrap();
    };
    let (play, pause) = (expected("Reproducir", "Play"), expected("Pausa", "Pause"));

    assert!(sounding(&hear()) > 0.9);
    leview.press(" ").unwrap();
    wait_for_name(&leview, "play", play);
    assert!(sounding(&hear()) == 0.0, "it sounds while it is paused");
    let stopped = elapsed(&leview);
    sleep(Duration::from_millis(1_500));
    assert_eq!(elapsed(&leview), stopped, "it is paused");
    leview.press("{right}").unwrap();
    moves_to(stopped + 5, "Right");
    leview.press("{right}").unwrap();
    moves_to(stopped + 10, "Right again");
    leview.press("{left}").unwrap();
    moves_to(stopped + 5, "Left");
    wait_for_name(&leview, "play", play);
    leview.press(" ").unwrap();
    wait_for_name(&leview, "play", pause);
    let resumed = elapsed(&leview);
    assert!((stopped + 5..stopped + 7).contains(&resumed), "{resumed} s");
    let before = loudest(&hear());
    assert!((TONE / 2.0..TONE * 2.0).contains(&before), "{before:e}");
    // The button does the same.
    leview.click("play").unwrap();
    wait_for_name(&leview, "play", play);
    leview.click("play").unwrap();
    wait_for_name(&leview, "play", pause);

    volume_is(15.0, "nothing");
    leview.press("{up}").unwrap();
    volume_is(20.0, "Up");
    let louder = loudest(&hear());
    // The cube of 20 / 15.
    let times = louder / before;
    assert!((2.0..2.8).contains(&times), "{times} times louder");
    leview.press("m").unwrap();
    wait_for_name(&leview, "mute", expected("Activar el sonido", "Unmute"));
    volume_is(0.0, "M");
    assert!(sounding(&hear()) == 0.0, "it sounds without sound");
    leview.click("mute").unwrap();
    wait_for_name(&leview, "mute", expected("Silenciar", "Mute"));
    volume_is(20.0, "the button");
    assert!(sounding(&hear()) > 0.9);
    leview.press("{down}{down}").unwrap();
    volume_is(10.0, "Down twice");
    let lower = loudest(&hear());
    let times = before / lower;
    assert!((2.8..4.2).contains(&times), "{times} times lower");
}

/// P05/AC-5 with FR-21/AC-3, FR-22 and FR-23.
#[test]
fn the_timeline_and_the_times_of_a_song_are_those_of_a_video() {
    const TOTAL: u64 = 150;
    let folder = Folder::with(&[
        ("bench/song/Marea baja.mp3", "1.mp3"),
        ("audio/plain/mp3.mp3", "other/2.mp3"),
    ]);
    let leview = Leview::start(&[folder.file("1.mp3")]).unwrap();
    wait_until_sounds(&leview, 1);
    leview.press(" ").unwrap();
    wait_for_name(&leview, "play", expected("Reproducir", "Play"));
    let is_near = |part: f64, how: &str| {
        let wanted = part * TOTAL as f64;
        leview
            .wait_for(&format!("{wanted} s with {how}"), || {
                ((elapsed(&leview) as f64 - wanted).abs() < 3.0).then_some(())
            })
            .unwrap();
    };
    leview.click_at("timeline", [0.5, 0.5]).unwrap();
    is_near(0.5, "a click");
    leview.drag_in("timeline", [0.5, 0.5], [0.8, 0.5]).unwrap();
    is_near(0.8, "a drag");
    leview.drag_in("timeline", [0.8, 0.5], [0.2, 0.5]).unwrap();
    is_near(0.2, "a drag back");

    // The label of the time under the pointer is over the timeline, and moves nothing.
    sleep(Duration::from_secs(1));
    let before = elapsed(&leview);
    leview.hover("song-title").unwrap();
    sleep(Duration::from_millis(700));
    let without = leview.screenshot().unwrap();
    leview.hover_at("timeline", [0.6, 0.5]).unwrap();
    sleep(Duration::from_millis(700));
    let with = leview.screenshot().unwrap();
    let [width, height] = with.size();
    let changed = (0..height)
        .flat_map(|y| (0..width).map(move |x| (x, y)))
        .filter(|(x, y)| with.at(*x, *y) != without.at(*x, *y))
        .count();
    assert!(changed > 300, "only {changed} pixels of the label");
    assert_eq!(elapsed(&leview), before, "the pointer alone moves it");

    // What is left and the total.
    let second = || {
        let time = leview.find("second-time").unwrap();
        let time = time.get_pattern::<UIValuePattern>().unwrap();
        time.get_value().unwrap()
    };
    let left = TOTAL - before;
    assert_eq!(second(), format!("-{}:{:02}", left / 60, left % 60));
    leview.click("second-time").unwrap();
    leview
        .wait_for("the total", || (second() == "2:30").then_some(()))
        .unwrap();
    leview.press(" ").unwrap();
    leview
        .wait_for("playback", || (elapsed(&leview) > before).then_some(()))
        .unwrap();
    assert!(elapsed(&leview) < before + 5);

    // The volume is of each window, and the next one starts with the last choices.
    leview.press("{up}").unwrap();
    leview.start_later(&[folder.file("other/2.mp3")]).unwrap();
    let first = leview.titled("1.mp3 - Leview").unwrap();
    let other = leview.titled("2.mp3 - Leview").unwrap();
    let volume_is = |window: &UIElement, wanted: f64| {
        leview
            .wait_for(&format!("volume {wanted}"), || {
                let volume = leview.find_in(window, "volume").ok()?;
                let volume = volume.get_pattern::<UIRangeValuePattern>().ok()?;
                (volume.get_value().ok()? == wanted).then_some(())
            })
            .unwrap();
    };
    volume_is(&first, 5.0);
    volume_is(&other, 5.0);
    let choice = leview.find_in(&other, "second-time").unwrap();
    assert_eq!(
        choice.get_name().unwrap(),
        expected(
            "Tiempo total. Haz clic para ver el restante",
            "Total time. Click to show the remaining"
        )
    );
    other.set_focus().unwrap();
    leview.press("m").unwrap();
    volume_is(&other, 0.0);
    volume_is(&first, 5.0);
}

/// There is no question over it any more.
fn wait_for_start_screen(leview: &Leview) {
    leview
        .wait_for("the start screen without the question", || {
            let parts = leview.parts_of_window(&leview.window().ok()?).ok()?;
            let ids: Vec<_> = parts
                .iter()
                .filter_map(|part| part.get_automation_id().ok())
                .collect();
            let has = |id: &str| ids.iter().any(|other| other == id);
            (has("open") && !has("dialog")).then_some(())
        })
        .unwrap();
}

/// FR-02 and FR-04/AC-2: a person may press a key in Leview and then drag files from another window, without taking
/// the pointer over Leview before.
#[test]
fn files_can_be_dropped_after_a_key() {
    let folder = Folder::with(&[
        ("image/sample.png", "a.png"),
        ("image/sample.jpg", "b.jpg"),
        ("bench/song/Marea baja.mp3", "1.mp3"),
    ]);
    let images = ["a.png", "b.jpg"].map(|name| folder.file(name));
    let images = images.each_ref().map(PathBuf::as_path);
    // The music window plays, and stops with the key.
    let leview = Leview::start(&[folder.file("1.mp3")]).unwrap();
    wait_until_sounds(&leview, 1);
    leview.press(" ").unwrap();
    wait_for_name(&leview, "play", expected("Reproducir", "Play"));
    leview.drop_files(&images, "song-title", || Ok(())).unwrap();
    wait_for_titles(&leview, &["1.mp3", "a.png", "b.jpg"]);
    drop(leview);

    let leview = start_screen();
    leview.find("open").unwrap();
    leview.press("{Tab}").unwrap();
    leview.drop_files(&images, "open", || Ok(())).unwrap();
    wait_for_titles(&leview, &["a.png", "b.jpg"]);
    drop(leview);

    // The same files again, after Escape in the question about them.
    let names: Vec<_> = (1..=12).map(|number| format!("{number}.png")).collect();
    let many: Vec<_> = names
        .iter()
        .map(|name| ("image/sample.png", name.as_str()))
        .collect();
    let folder = Folder::with(&many);
    let files: Vec<_> = names.iter().map(|name| folder.file(name)).collect();
    let files: Vec<_> = files.iter().map(PathBuf::as_path).collect();
    let leview = start_screen();
    for _ in 0..2 {
        leview.drop_files(&files, "open", || Ok(())).unwrap();
        wait_for_name(
            &leview,
            "dialog",
            expected("¿Abrir 12 ventanas?", "Open 12 windows?"),
        );
        leview.press("{esc}").unwrap();
        wait_for_start_screen(&leview);
        assert_eq!(leview.window_count().unwrap(), 1);
    }
}

/// FR-02 and FR-04/AC-2 for the other selections: after a key, dropped on the start screen.
#[test]
fn songs_can_be_dropped_after_a_key_too() {
    const SONG: &str = "audio/plain/mp3.mp3";
    let numbers = ["02", "03", "04", "05", "06", "07", "08", "09", "10"];
    let numbers = numbers.map(|number| format!("{number}.mp3"));
    let mut files = vec![
        ("image/sample.png", "a.png"),
        ("image/sample.jpg", "b.jpg"),
        ("bench/song/Marea baja.mp3", "01.mp3"),
        (SONG, "11.mp3"),
    ];
    files.extend(numbers.iter().map(|name| (SONG, name.as_str())));
    let folder = Folder::with(&files);
    let drop_all = |names: &[&str]| {
        let paths: Vec<_> = names.iter().map(|name| folder.file(name)).collect();
        let leview = start_screen();
        leview.find("open").unwrap();
        leview.press("{Tab}").unwrap();
        give(&leview, &paths, Way::Dropped);
        leview
    };
    let leview = drop_all(&["a.png", "01.mp3", "02.mp3", "b.jpg", "03.mp3", "04.mp3"]);
    wait_for_titles(&leview, &["01.mp3", "a.png", "b.jpg"]);
    drop(leview);

    let mut ten = vec!["01.mp3"];
    ten.extend(numbers.iter().map(String::as_str));
    let leview = drop_all(&ten);
    wait_until_plays(&leview, "01.mp3");
    wait_until_sounds(&leview, 1);
    leview.toggle("show-queue").unwrap();
    let mut wanted = vec!["Marea baja".to_owned()];
    wanted.extend(numbers.iter().map(|name| stem(name)));
    leview
        .wait_for("the ten songs", || {
            (rows(&leview) == (wanted.clone(), vec![1])).then_some(())
        })
        .unwrap();
    sleep(Duration::from_secs(1));
    assert_eq!(leview.window_count().unwrap(), 1);
}

/// A file opens once, and what is under it is not pressed, with the pointer or a key as the last thing used.
#[test]
fn a_file_opens_once_wherever_it_is_dropped() {
    let folder = Folder::with(&[
        ("image/sample.png", "a.png"),
        ("image/sample.jpg", "b.jpg"),
        ("image/truncated.jpg", "error/broken.jpg"),
        ("bench/song/Marea baja.mp3", "1.mp3"),
        ("bench/song/Marea baja.mp3", "2.mp3"),
        ("video/long.mkv", "video/long.mkv"),
    ]);
    fs::write(folder.file("error/a.prproj"), "").unwrap();
    let image = folder.file("a.png");
    // What is opened, where the file is dropped, and whether the queue is open.
    let places = [
        ("1.mp3", "play", false),
        ("1.mp3", "timeline", false),
        ("1.mp3", "next", false),
        ("1.mp3", "volume", true),
        ("1.mp3", "song-2", true),
        ("1.mp3", "queue-close", true),
        ("video/long.mkv", "play", false),
        ("video/long.mkv", "timeline", false),
        ("error/a.prproj", "file-error", false),
        ("b.jpg", "zoom-in", false),
        ("b.jpg", "image", false),
    ];
    for (file, place, has_queue) in places {
        for with_key in [false, true] {
            println!("{file}, {place}, after a key: {with_key}");
            let leview = Leview::start(&[folder.file(file)]).unwrap();
            let name = Path::new(file).file_name().unwrap().to_str().unwrap();
            let plays = !["error/a.prproj", "b.jpg"].contains(&file);
            if plays {
                leview
                    .wait_for("playback", || {
                        let time = leview.find("timeline").ok()?;
                        let time = time.get_pattern::<UIValuePattern>().ok()?;
                        time.get_value()
                            .ok()
                            .filter(|time| !time.starts_with("0:00:00") && time != "0:00")
                    })
                    .unwrap();
                leview.press(" ").unwrap();
                wait_for_name(&leview, "play", expected("Reproducir", "Play"));
            }
            if has_queue {
                leview.toggle("show-queue").unwrap();
                leview.find("song-2").unwrap();
            }
            if with_key {
                leview.press("{Tab}").unwrap();
            } else if plays {
                leview.hover("mute").unwrap();
            }
            let first = leview.titled(&format!("{name} - Leview")).unwrap();
            let time = || {
                let time = leview.find_in(&first, "timeline").unwrap();
                let time = time.get_pattern::<UIValuePattern>().unwrap();
                time.get_value().unwrap()
            };
            let before = plays.then(time);
            leview.drop_files(&[&image], place, || Ok(())).unwrap();
            let mut wanted = ["a.png", name];
            wanted.sort_unstable();
            wait_for_titles(&leview, &wanted);
            // A second one would come soon after.
            sleep(Duration::from_millis(1_500));
            wait_for_titles(&leview, &wanted);
            if plays {
                assert_eq!(Some(time()), before, "{place} moved it");
                let play = leview.find_in(&first, "play").unwrap();
                assert_eq!(play.get_name().unwrap(), expected("Reproducir", "Play"));
            }
            if has_queue {
                leview.find_in(&first, "queue").unwrap();
            }
        }
    }
}

/// What was held and left the window is forgotten: nothing of it is on screen, and no later press opens it.
#[test]
fn files_that_leave_without_being_dropped_are_forgotten() {
    let folder = Folder::with(&[
        ("image/sample.png", "a.png"),
        ("image/sample.jpg", "b.jpg"),
        ("bench/song/Marea baja.mp3", "1.mp3"),
    ]);
    let image = folder.file("a.png");
    for key in [None, Some("{Tab}")] {
        println!("Start screen, after {key:?}");
        let leview = start_screen();
        leview.find("open").unwrap();
        if let Some(key) = key {
            leview.press(key).unwrap();
        }
        leview
            .drag_files_past(&[&image], "open", || {
                leview.find_named(expected("Suelta para abrir", "Drop to open"))?;
                Ok(())
            })
            .unwrap();
        wait_for_start_screen(&leview);
        // Its button is pressed, and only its dialog comes.
        leview.window().unwrap().set_focus().unwrap();
        leview.click("open").unwrap();
        leview.choose(&folder.file("b.jpg")).unwrap();
        wait_for_titles(&leview, &["b.jpg"]);
        sleep(Duration::from_secs(1));
        wait_for_titles(&leview, &["b.jpg"]);
        drop(leview);

        println!("Music window, after {key:?}");
        let leview = Leview::start(&[folder.file("1.mp3")]).unwrap();
        wait_until_sounds(&leview, 1);
        if let Some(key) = key {
            leview.press(key).unwrap();
        }
        leview
            .drag_files_past(&[&image], "song-title", || Ok(()))
            .unwrap();
        leview.window().unwrap().set_focus().unwrap();
        leview.click("song-title").unwrap();
        leview.click("play").unwrap();
        wait_for_name(&leview, "play", expected("Reproducir", "Play"));
        sleep(Duration::from_secs(1));
        wait_for_titles(&leview, &["1.mp3"]);
        // And the next ones are taken.
        leview
            .drop_files(&[&image], "song-title", || Ok(()))
            .unwrap();
        wait_for_titles(&leview, &["1.mp3", "a.png"]);
    }
}
