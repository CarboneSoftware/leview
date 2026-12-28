//! The pictures of the timeline and the frame that is saved, with libmpv and the files of `cargo xtask fixtures`. It opens
//! no window and makes no sound.

use std::os::windows::io::{AsHandle, IntoRawHandle};
use std::sync::{Mutex, MutexGuard, PoisonError};

use leview_core::ipc::HandleValue;
use leview_win::shm::Section;

use super::track_tests::{LIMIT, Trial, library, load, mpv, sample};
use super::*;

/// The size of the film with the time, so that its bars are read as they were drawn.
const WHOLE: Size = [320, 180];

/// These tests use much of the processor, and those of the tracks wait for things that happen in time. So they go one by
/// one.
static ALONE: Mutex<()> = Mutex::new(());

fn alone() -> MutexGuard<'static, ()> {
    ALONE.lock().unwrap_or_else(PoisonError::into_inner)
}

/// What a worker gets: another handle of the same section.
fn lend(section: &Section) -> HandleValue {
    let handle = section.as_handle().try_clone_to_owned().unwrap();
    handle.into_raw_handle() as HandleValue
}

fn pixel(bytes: &[u8], size: Size, [x, y]: [usize; 2]) -> [u8; 4] {
    let at = (y * size[0] as usize + x) * 4;
    bytes[at..at + 4].try_into().unwrap()
}

/// The second that is written in the bars of the film.
fn second(bytes: &[u8]) -> usize {
    let bar = |y: usize| {
        let is_bright = |x: &usize| pixel(bytes, WHOLE, [*x, y])[1] > 150;
        (0..320).take_while(is_bright).count()
    };
    // A picture that is compressed can have one pixel more or less.
    (bar(5) / 3) * 60 + bar(17) / 5
}

/// Who asks for pictures of a video, without its process.
struct Timeline {
    previews: Previews,
    answers: Receiver<Answer>,
    film: Film,
    section: Section,
    size: Size,
    last_id: u64,
}

impl Timeline {
    fn of(name: &str, size: Size) -> Self {
        let mpv = Arc::new(mpv(&[("ao", "null")]));
        let trial = Trial::open(&mpv, &sample(name));
        let film = trial.player.file.as_ref().unwrap().film.clone();
        drop(trial);
        let (sender, answers) = mpsc::channel();
        Self {
            previews: Previews::new(&library(), mpv, sender),
            answers,
            film,
            section: Section::new(byte_length(size)).unwrap(),
            size,
            last_id: 0,
        }
    }

    fn ask(&mut self, ms: u64) -> u64 {
        self.last_id += 1;
        let canvas = Canvas::receive(lend(&self.section), byte_length(self.size)).unwrap();
        let wanted = Wanted {
            id: self.last_id,
            film: self.film.clone(),
            ms,
            size: self.size,
            canvas,
        };
        self.previews.show(wanted).unwrap();
        self.last_id
    }

    fn next(&self) -> Answer {
        self.answers.recv_timeout(LIMIT).expect("no answer")
    }

    fn picture(&mut self, ms: u64) -> (Size, Vec<u8>) {
        let id = self.ask(ms);
        let (answered, size) = self.next();
        assert_eq!(answered, id);
        let size = size.unwrap();
        (size, self.section.copy(size).unwrap())
    }
}

/// FR-24/AC-1.
#[test]
fn the_picture_is_of_a_moment_near_the_point() {
    let _alone = alone();
    let mut film = Timeline::of("video/long-90min.mkv", WHOLE);
    for at in [2_590, 0, 5_399, 61, 3_000, 3_003] {
        let (size, bytes) = film.picture(at * 1000);
        assert_eq!(size, WHOLE);
        let shown = second(&bytes) as u64;
        // There is a key picture every five seconds.
        assert!(shown <= at && at < shown + 6, "{shown} and not {at}");
        assert!(bytes.iter().skip(3).step_by(4).all(|alpha| *alpha == 255));
    }
}

#[test]
fn only_the_last_one_that_is_asked_for_is_drawn() {
    let _alone = alone();
    let mut film = Timeline::of("video/long-90min.mkv", WHOLE);
    let last = (0..200).map(|step| film.ask(step * 20_000)).last().unwrap();
    let mut drawn = 0;
    loop {
        let (id, size) = film.next();
        drawn += usize::from(size.is_ok());
        if id == last {
            size.unwrap();
            break;
        }
    }
    assert!(drawn < 20, "{drawn} were drawn");
    let shown = second(&film.section.copy(WHOLE).unwrap());
    assert!((3_975..=3_980).contains(&shown), "{shown}");
}

#[test]
fn nothing_goes_on_when_nobody_looks_and_it_can_begin_again() {
    let _alone = alone();
    let mut film = Timeline::of("video/long-90min.mkv", WHOLE);
    for _ in 0..20 {
        for ms in [1_000_000, 2_000_000] {
            film.ask(ms);
        }
        film.previews.end();
        // Both have an answer, whether they were drawn or not.
        let mut answered = [film.next().0, film.next().0];
        answered.sort_unstable();
        assert_eq!(answered, [film.last_id - 1, film.last_id]);
        let shown = second(&film.picture(600_000).1);
        assert_eq!(shown, 600);
    }
    film.previews.close();
    assert_eq!(second(&film.picture(1_200_000).1), 1_200);
}

/// It goes upright and with its proportions, also if it lies down in its file.
#[test]
fn the_picture_is_upright_and_fills_its_place() {
    let _alone = alone();
    let place = [336, 189];
    let straight = Timeline::of("video/h264-aac.mp4", place).picture(0);
    let turned = Timeline::of("video/rotated.mp4", place).picture(0);
    assert_eq!((straight.0, turned.0), (place, place));
    for (x, y) in [(5, 5), (330, 5), (5, 183), (330, 183), (168, 60)] {
        let [one, other] =
            [&straight.1, &turned.1].map(|bytes| pixel(bytes, place, [x, y]).map(i32::from));
        let far = one.iter().zip(other).map(|(a, b)| (a - b).abs()).max();
        assert!(far.unwrap() < 30, "{x}, {y}: {one:?} and {other:?}");
    }
    // The corners are different from each other, so none of it would be so by chance.
    let corner = |x, y| pixel(&straight.1, place, [x, y]);
    assert_ne!(corner(5, 5), corner(330, 5));
    assert_ne!(corner(5, 5), corner(5, 183));
}

#[test]
fn every_video_has_pictures_until_its_end() {
    let _alone = alone();
    let folder = sample("video");
    let mut without = Vec::new();
    for file in std::fs::read_dir(folder).unwrap() {
        let name = file.unwrap().file_name().into_string().unwrap();
        let is_whole = !["truncated", "damaged", "empty", "header-only", "no-length"]
            .iter()
            .any(|start| name.starts_with(start));
        if !is_whole {
            continue;
        }
        let mut video = Timeline::of(&format!("video/{name}"), [192, 108]);
        for ms in [0, 1_500, 2_900] {
            video.ask(ms);
            if let (_, Err(error)) = video.next() {
                without.push(format!("{name} at {ms}: {error}"));
            }
        }
    }
    assert!(without.is_empty(), "{without:#?}");
}

/// The last size that was said.
fn said_size(trial: &Trial<'_>) -> Option<Size> {
    let said = trial.said();
    let mut replies = said.lines().filter_map(|line| {
        let reply: Reply<MediaDone> = serde_json::from_str(line).ok()?;
        Result::from(reply.outcome).ok()?.size
    });
    replies.next_back()
}

/// FR-31.
#[test]
fn a_frame_is_the_picture_on_screen_without_its_subtitles() {
    let _alone = alone();
    let mpv = mpv(&[("ao", "null")]);
    let mut trial = Trial::open(&mpv, &sample("video/long-90min.mkv"));
    trial
        .obey(MediaCommand::SubtitleTrack { track: Some(1) })
        .unwrap();
    trial.obey(MediaCommand::Pause).unwrap();
    let (ms, exact) = (2_590_000, true);
    trial.obey(MediaCommand::Seek { ms, exact }).unwrap();
    trial.shows("Subtitle 260");
    trial.obey(MediaCommand::SaveFrame).unwrap();
    let start = Instant::now();
    while said_size(&trial).is_none() {
        assert!(start.elapsed() < LIMIT, "there is no frame");
        trial.player.react(mpv.wait(0.02)).unwrap();
    }
    assert_eq!(said_size(&trial), Some(WHOLE));
    let section = Section::new(byte_length(WHOLE)).unwrap();
    let pixels = |section| MediaCommand::FramePixels { section };
    trial.obey(pixels(lend(&section))).unwrap();
    let bytes = section.copy(WHOLE).unwrap();
    assert_eq!(second(&bytes), 2_590);
    // Where they are read there is only the background.
    let ground = pixel(&bytes, WHOLE, [2, 100]);
    for y in 130..180 {
        for x in 0..320 {
            let far = pixel(&bytes, WHOLE, [x, y])
                .iter()
                .zip(ground)
                .map(|(one, other)| one.abs_diff(other))
                .max();
            assert!(far.unwrap() < 12, "there is something at {x}, {y}");
        }
    }
    // It is given only once.
    assert!(trial.obey(pixels(lend(&section))).is_err());
}

#[test]
fn a_song_has_no_pictures() {
    let _alone = alone();
    let mpv = start_mpv(&library(), &Plays::Music, &[("ao", "null")]).unwrap();
    let mut trial = Trial::new(&mpv);
    let song = sample("audio/large-cover.mp3");
    let MediaCommand::Load { path, .. } = load(&song) else {
        unreachable!()
    };
    trial
        .obey(MediaCommand::Load {
            path,
            paused: true,
            start_ms: 0,
            video: false,
            window: None,
        })
        .unwrap();
    trial.until("it does not open", |_, _| true);
    let section = Section::new(byte_length(WHOLE)).unwrap();
    let preview = MediaCommand::Preview {
        ms: 0,
        size: WHOLE,
        section: lend(&section),
    };
    assert_eq!(
        trial.obey(preview).unwrap_err().kind,
        ErrorKind::Unsupported
    );
}
