//! Saving videos and songs with the real FFmpeg, in new temporary folders and from copies of the files of `cargo xtask fixtures`. It
//! opens no window.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops at what it does not expect"
)]

mod common;

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::{Arc, Mutex, MutexGuard, PoisonError};
use std::thread;
use std::time::Duration;

use common::saving::{Exporter, Film, Saved, Saver, Target, follow};
use common::{mark, names, next, sample, wait};
use leview_core::ErrorKind;
use leview_core::export_plan::{Contents, Cut, Stream, VideoEdit, plan_export};
use leview_win::process::children;
use leview_win::recycle::TrialFolder;
use leview_win::sandbox::Sandbox;
use leview_win::save_file::{Place, identify};

/// One after the other, so that the only program that runs is that of the test.
static TURN: Mutex<()> = Mutex::new(());

/// A copy of a sample, alone in a folder of its own.
struct Original {
    folder: TrialFolder,
    path: PathBuf,
    mark: String,
    contents: Arc<Contents>,
    exporter: Exporter,
    _turn: MutexGuard<'static, ()>,
}

impl Original {
    fn of(video: &str, name: &str) -> Self {
        Self::from("video", video, name)
    }

    /// That sample of a folder of them, with a name.
    fn from(kind: &str, file: &str, name: &str) -> Self {
        let turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
        let folder = TrialFolder::new("saving-film").unwrap();
        let path = folder.path().join(name);
        fs::copy(sample(kind, file), &path).unwrap();
        let exporter = Exporter::new(env!("CARGO_BIN_EXE_leview").into(), Sandbox::new(false));
        Self {
            mark: mark(&path),
            contents: Arc::new(wait(exporter.contents(path.clone())).unwrap()),
            folder,
            path,
            exporter,
            _turn: turn,
        }
    }

    fn film(&self, edit: &VideoEdit) -> Film {
        let (path, contents) = (self.path.clone(), self.contents.clone());
        let key = self
            .exporter
            .key_before(path, contents, edit.start_ms() * 1000);
        let plan = plan_export(&self.contents, edit, wait(key).unwrap()).unwrap();
        Film {
            file: self.path.clone(),
            known: identify(&self.path).unwrap().unwrap(),
            plan,
        }
    }

    /// A copy with this name, which nothing has.
    fn target(&self, name: &str) -> Target {
        Target {
            path: self.folder.path().join(name),
            place: Place::Free,
            original: identify(&self.path).unwrap(),
        }
    }

    fn save(&self, film: Film, target: Target) -> Result<Saved, ErrorKind> {
        let (_follower, _, followed) = follow();
        let saved = self.exporter.save_film(film, target, followed);
        wait(saved).map_err(|error| error.kind)
    }

    /// The original is as it was, and only these others are beside it.
    #[track_caller]
    fn is_intact_with(&self, others: &[&str]) {
        assert_eq!(mark(&self.path), self.mark);
        let mut expected = others.to_vec();
        expected.push(self.path.file_name().unwrap().to_str().unwrap());
        expected.sort_unstable();
        assert_eq!(names(self.folder.path()), expected);
    }
}

fn cut(way: Cut) -> VideoEdit {
    let mut edit = VideoEdit::new(30_000);
    edit.set_start(1_000);
    edit.cut = way;
    edit
}

/// P17/AC-1 and AC-3.
#[test]
fn a_copy_leaves_the_original_as_it_was() {
    let original = Original::of("counter-1080p60.mp4", "-y it's 100% & \u{1F3AC}.mp4");
    let film = original.film(&cut(Cut::Quick));
    assert_eq!(film.plan.replacement, Ok(()));
    let name = "-i 50% ^ 'copy' \u{1F3AC} (recortado).mp4";
    let target = original.target(name);
    assert_eq!(original.save(film.clone(), target.clone()), Ok(Saved::DONE));
    original.is_intact_with(&[name]);
    let saved = wait(original.exporter.contents(target.path.clone())).unwrap();
    assert_eq!(saved.streams.len(), 2);
    // Again there, without having been asked.
    let there = identify(&target.path).unwrap().unwrap();
    assert_eq!(original.save(film.clone(), target), Ok(Saved::Taken(there)));
    // A copy is never written over its original.
    let own = original.target("-y it's 100% & \u{1F3AC}.mp4");
    assert_eq!(original.save(film, own), Ok(Saved::IsOriginal));
    original.is_intact_with(&[name]);
}

/// FR-29/AC-4 and BR-03.
#[test]
fn a_save_that_is_cancelled_leaves_nothing() {
    let original = Original::of("counter-1080p60.mp4", "film.mp4");
    let film = original.film(&cut(Cut::Exact));
    let (follower, mut progress, followed) = follow();
    let target = original.target("copy.mp4");
    let saved = original.exporter.save_film(film, target, followed);
    let first = next(&mut progress).unwrap();
    assert!(first < 100);
    assert_eq!(
        names(original.folder.path()).len(),
        2,
        "there is a temporary one"
    );
    follower.cancel();
    assert_eq!(wait(saved), Ok(Saved::Cancelled));
    original.is_intact_with(&[]);
    assert!(children(std::process::id()).unwrap().is_empty());
}

/// BR-03.
#[test]
fn nothing_is_left_if_the_program_is_ended_from_outside() {
    let original = Original::of("counter-1080p60.mp4", "film.mp4");
    let film = original.film(&cut(Cut::Exact));
    let (_follower, mut progress, followed) = follow();
    let target = original.target("copy.mp4");
    let saved = original.exporter.save_film(film, target, followed);
    next(&mut progress).unwrap();
    let [ffmpeg] = children(std::process::id()).unwrap()[..] else {
        panic!("only one program works");
    };
    let ended = Command::new("taskkill")
        .args(["/F", "/PID", &ffmpeg.to_string()])
        .output()
        .unwrap();
    assert!(ended.status.success());
    assert_eq!(wait(saved).unwrap_err().kind, ErrorKind::Internal);
    original.is_intact_with(&[]);
}

/// BR-01.
#[test]
fn the_original_is_replaced_only_when_nobody_has_it() {
    let original = Original::of("keyframes-10s.mp4", "film.mp4");
    let mut edit = VideoEdit::new(60_000);
    edit.set_end(20_000);
    edit.turn(1);
    let film = original.film(&edit);
    let target = Target {
        path: original.path.clone(),
        place: Place::Over(identify(&original.path).unwrap().unwrap()),
        original: None,
    };
    // A player that does not let go of it.
    {
        use std::os::windows::fs::OpenOptionsExt;
        let mut options = fs::OpenOptions::new();
        let _held = options.read(true).share_mode(1).open(&original.path);
        let result = original.save(film.clone(), target.clone());
        assert_eq!(result, Err(ErrorKind::InUse));
        original.is_intact_with(&[]);
    }
    assert_eq!(original.save(film, target), Ok(Saved::DONE));
    assert_ne!(mark(&original.path), original.mark);
    assert_eq!(names(original.folder.path()), ["film.mp4"]);
    let saved = wait(original.exporter.contents(original.path.clone())).unwrap();
    assert_eq!(saved.streams[0].rotation, 90);
}

/// What was cut is another video.
#[test]
fn a_video_that_changes_is_not_saved_with_the_plan_of_before() {
    let original = Original::of("counter-1080p60.mp4", "film.mp4");
    let film = original.film(&cut(Cut::Exact));
    // While it works.
    let (_follower, mut progress, followed) = follow();
    let target = original.target("copy.mp4");
    let saved = original
        .exporter
        .save_film(film.clone(), target.clone(), followed);
    next(&mut progress).unwrap();
    let other = fs::OpenOptions::new().write(true).open(&original.path);
    other.unwrap().set_modified(std::time::UNIX_EPOCH).unwrap();
    assert_eq!(wait(saved), Ok(Saved::Changed));
    original.is_intact_with(&[]);
    // And before.
    assert_eq!(original.save(film, target), Ok(Saved::Changed));
    original.is_intact_with(&[]);
}

#[test]
fn what_cannot_be_written_says_why() {
    let original = Original::of("keyframes-10s.mp4", "film.mp4");
    let film = original.film(&cut(Cut::Quick));
    let nowhere = original.target("none").path.join("copy.mp4");
    let target = Target {
        path: nowhere,
        ..original.target("x")
    };
    assert_eq!(
        original.save(film.clone(), target),
        Err(ErrorKind::NotFound)
    );
    // More than any disk has.
    let mut large = film.clone();
    large.plan.bytes = Some(u64::MAX);
    let target = original.target("copy.mp4");
    assert_eq!(
        original.save(large, target.clone()),
        Err(ErrorKind::DiskFull)
    );
    original.is_intact_with(&[]);
    fs::remove_file(&original.path).unwrap();
    assert_eq!(original.save(film, target), Err(ErrorKind::NotFound));
    assert!(names(original.folder.path()).is_empty());
}

/// P17/AC-5.
#[test]
fn a_list_with_the_name_of_a_video_is_refused() {
    let original = Original::of("keyframes-10s.mp4", "film.mp4");
    let list = original.folder.path().join("list.mp4");
    let text = format!("#EXTM3U\n#EXTINF:60,\n{}\n", original.path.display());
    fs::write(&list, text).unwrap();
    assert!(wait(original.exporter.contents(list.clone())).is_err());
    let film = Film {
        known: identify(&list).unwrap().unwrap(),
        file: list,
        ..original.film(&cut(Cut::Quick))
    };
    assert!(original.save(film, original.target("copy.mp4")).is_err());
    original.is_intact_with(&["list.mp4"]);
}

/// FR-37/AC-1, P18/AC-1 and BR-01, from the program that the window has.
#[test]
fn a_song_is_saved_with_its_tags_and_its_cover() {
    for (file, copy) in [
        ("mp3.mp3", "copy.mp3"),
        ("aac.m4a", "copy.m4a"),
        ("flac.flac", "copy.flac"),
        ("vorbis.ogg", "copy.ogg"),
        ("opus.opus", "copy.opus"),
    ] {
        let original = Original::from("audio", file, file);
        for way in [Cut::Quick, Cut::Exact] {
            let mut edit = VideoEdit::new(3_000);
            edit.set_start(1_000);
            edit.set_end(2_000);
            edit.cut = way;
            let film = original.film(&edit);
            let target = original.target(copy);
            let is_told = film.plan.notices.is_empty() && film.plan.replacement.is_ok();
            assert!(is_told, "{file}: {:?}", film.plan.notices);
            assert_eq!(original.save(film.clone(), target.clone()), Ok(Saved::DONE));
            original.is_intact_with(&[copy]);
            let saved = wait(original.exporter.contents(target.path.clone())).unwrap();
            let kinds = |contents: &Contents| {
                let of = |stream: &Stream| (stream.kind, stream.codec.clone(), stream.cover_bytes);
                contents.streams.iter().map(of).collect::<Vec<_>>()
            };
            assert_eq!(kinds(&saved), kinds(&original.contents), "{file}");
            for tag in ["title", "artist", "album"] {
                let has_it = saved.tags.iter().any(|name| name.eq_ignore_ascii_case(tag));
                assert!(has_it, "{file}: {tag}");
            }
            fs::remove_file(&target.path).unwrap();
            // In its place, with the same.
            if way == Cut::Exact {
                let place = Place::Over(identify(&original.path).unwrap().unwrap());
                let target = Target {
                    path: original.path.clone(),
                    place,
                    original: None,
                };
                assert_eq!(original.save(film, target), Ok(Saved::DONE));
                assert_ne!(mark(&original.path), original.mark);
                assert_eq!(names(original.folder.path()), [file]);
                let saved = wait(original.exporter.contents(original.path.clone())).unwrap();
                assert_eq!(kinds(&saved), kinds(&original.contents), "{file}");
            }
        }
    }
}

/// Whoever closes the window while it saves does not leave a program behind.
#[test]
fn a_save_that_nobody_follows_ends() {
    let original = Original::of("counter-1080p60.mp4", "film.mp4");
    let film = original.film(&cut(Cut::Exact));
    let (follower, mut progress, followed) = follow();
    let target = original.target("copy.mp4");
    let saved = original.exporter.save_film(film, target, followed);
    next(&mut progress).unwrap();
    drop((follower, saved));
    for _ in 0..100 {
        if names(original.folder.path()).len() == 1 {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
    original.is_intact_with(&[]);
}
