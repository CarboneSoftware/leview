//! What mpv really does with the tracks, the subtitles and the speed. Needs libmpv and the files of
//! `cargo xtask fixtures`. It opens no window and makes no sound.

use std::f64::consts::TAU;
use std::net::TcpListener;
use std::{env, fs};

use leview_core::ipc::WidePath;

use super::*;

pub(super) const LIMIT: Duration = Duration::from_secs(30);

pub(super) fn library() -> PathBuf {
    let library = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../native/cache/mpv/libmpv-2.dll");
    std::path::absolute(library).unwrap()
}

pub(super) fn sample(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures");
    let path = std::path::absolute(path.join(name)).unwrap();
    assert!(
        path.exists(),
        "{name} is missing: run `cargo xtask fixtures`"
    );
    path
}

pub(super) fn mpv(more: &[(&str, &str)]) -> Mpv {
    start_mpv(&library(), &Plays::Video { cache: None }, more).unwrap()
}

/// A player without its process.
pub(super) struct Trial<'a> {
    pub(super) player: Player<'a, Vec<u8>>,
    last_id: u64,
}

impl<'a> Trial<'a> {
    pub(super) fn new(mpv: &'a Mpv) -> Self {
        Self {
            player: Player::new(mpv, None, Vec::new()),
            last_id: 0,
        }
    }

    pub(super) fn open(mpv: &'a Mpv, path: &Path) -> Self {
        let mut trial = Self::new(mpv);
        trial.obey(load(path)).unwrap();
        trial.until("it does not start", |_, file| file.started);
        trial
    }

    pub(super) fn obey(&mut self, command: MediaCommand) -> Result<(), Error> {
        self.last_id += 1;
        self.player.obey(self.last_id, command)
    }

    /// Goes on until that is so.
    #[track_caller]
    pub(super) fn until(&mut self, what: &str, is_so: impl Fn(&Mpv, &OpenFile) -> bool) {
        let start = Instant::now();
        let mpv = self.player.mpv;
        while !self
            .player
            .file
            .as_ref()
            .is_some_and(|file| is_so(mpv, file))
        {
            assert!(start.elapsed() < LIMIT, "{what}");
            self.player.react(mpv.wait(0.02)).unwrap();
        }
    }

    /// Stops it in the middle of that second.
    pub(super) fn stay_at(&mut self, second: u64) {
        self.obey(MediaCommand::Pause).unwrap();
        let ms = second * 1000 + 500;
        self.obey(MediaCommand::Seek { ms, exact: true }).unwrap();
        // The jump has its answer when the picture of that point is out, whichever frame it is.
        self.until_said(&format!("{{\"id\":{},\"ok\"", self.last_id), 1);
    }

    #[track_caller]
    pub(super) fn shows(&mut self, text: &str) {
        self.until(&format!("it does not show {text:?}"), |mpv, _| {
            mpv.text("sub-text").unwrap_or_default() == text
        });
    }

    fn tracks(&self, kind: TrackKind) -> Vec<Track> {
        let tracks = &self.player.file.as_ref().unwrap().tracks;
        let of_kind = tracks.iter().filter(|track| track.kind == kind);
        of_kind.cloned().collect()
    }

    fn selected(&self, kind: TrackKind) -> Option<i64> {
        let mut tracks = self.tracks(kind).into_iter();
        tracks.find(|track| track.selected).map(|track| track.id)
    }

    /// Goes on until it has said that, so many times since the beginning.
    #[track_caller]
    pub(super) fn until_said(&mut self, what: &str, times: usize) {
        let start = Instant::now();
        while self.said().matches(what).count() < times {
            assert!(
                start.elapsed() < LIMIT,
                "it does not say {what} {times} times"
            );
            self.player.react(self.player.mpv.wait(0.02)).unwrap();
        }
    }

    pub(super) fn said(&self) -> String {
        String::from_utf8(self.player.output.clone()).unwrap()
    }
}

pub(super) fn load(path: &Path) -> MediaCommand {
    MediaCommand::Load {
        path: WidePath::from(path),
        paused: false,
        start_ms: 0,
        video: true,
        window: None,
    }
}

fn add(path: &Path) -> MediaCommand {
    MediaCommand::AddSubtitle {
        path: WidePath::from(path),
    }
}

/// mpv says what became of a jump after another file has taken its place, which had already ended the jump.
#[test]
fn a_jump_that_another_file_ends_is_answered_once() {
    let mpv = mpv(&[("ao", "null")]);
    let path = sample("tracks/two-audio.mkv");
    let mut film = Trial::new(&mpv);
    // The first time there is no file to jump in, and mpv says that it cannot.
    for _ in 0..3 {
        film.obey(MediaCommand::Seek {
            ms: 8_000,
            exact: true,
        })
        .unwrap();
        film.obey(load(&path)).unwrap();
        film.until("it does not start", |_, file| file.started);
        // What was asked for later has its answer later.
        film.obey(MediaCommand::Pause).unwrap();
        film.until_said(&format!("{{\"id\":{},\"ok\"", film.last_id), 1);
    }
    let said = film.said();
    for id in 1..=film.last_id {
        let answer = format!("{{\"id\":{id},");
        let answers = said.lines().filter(|line| line.starts_with(&answer));
        assert_eq!(answers.count(), 1, "{id} in {said}");
    }
    assert!(film.player.answered.is_empty());
}

/// FR-25/AC-1.
#[test]
fn another_sound_is_chosen_without_starting_again() {
    let mpv = mpv(&[("ao", "null")]);
    let mut film = Trial::open(&mpv, &sample("tracks/two-audio.mkv"));
    let sounds = film.tracks(TrackKind::Audio);
    let known: Vec<_> = sounds
        .iter()
        .map(|track| (track.language.as_deref(), track.channels))
        .collect();
    assert_eq!(known, [(Some("eng"), Some(6)), (Some("spa"), Some(2))]);
    assert_eq!(film.selected(TrackKind::Audio), Some(1));

    film.obey(MediaCommand::Seek {
        ms: 8_000,
        exact: true,
    })
    .unwrap();
    film.until("it does not arrive", |mpv, _| {
        mpv.number("time-pos").is_some_and(|at| at >= 8.0)
    });
    film.obey(MediaCommand::AudioTrack { track: Some(2) })
        .unwrap();
    film.until("the sound does not change", |mpv, _| {
        mpv.integer("aid") == Some(2) && mpv.integer("audio-params/channel-count") == Some(2)
    });
    film.until("the change is not told", |_, file| {
        file.tracks
            .iter()
            .any(|track| track.id == 2 && track.selected)
    });
    assert_eq!(film.selected(TrackKind::Audio), Some(2));
    let at = mpv.number("time-pos").unwrap();
    assert!((8.0..12.0).contains(&at), "it is at {at}");
    assert!(film.said().contains(r#""event":"tracks""#));
}

/// Whoever chooses a track takes it as chosen until something else is said.
#[test]
fn a_chosen_track_is_always_answered_with_those_that_are_played() {
    const TRACKS: &str = r#""event":"tracks""#;
    const WARNING: &str = r#""sound_unsupported":true"#;
    // The second sound is of a kind that nobody knows.
    let mut film = fs::read(sample("tracks/two-audio.mkv")).unwrap();
    let kinds: Vec<_> = (0..film.len())
        .filter(|at| film[*at..].starts_with(b"A_AAC"))
        .collect();
    film[kinds[1]..][..5].copy_from_slice(b"A_XYZ");
    let path = env::temp_dir().join(format!("leview-no-decoder-{}.mkv", std::process::id()));
    fs::write(&path, film).unwrap();

    let mpv = mpv(&[("ao", "null")]);
    let mut film = Trial::open(&mpv, &path);
    assert_eq!(film.selected(TrackKind::Audio), Some(1));
    // The second time nothing changes: there was no sound before either.
    for _ in 0..2 {
        let [tracks, warnings] = [TRACKS, WARNING].map(|what| film.said().matches(what).count());
        let track = Some(2);
        film.obey(MediaCommand::AudioTrack { track }).unwrap();
        film.until_said(TRACKS, tracks + 1);
        film.until_said(WARNING, warnings + 1);
        assert_eq!(film.selected(TrackKind::Audio), None);
    }
    let track = Some(1);
    film.obey(MediaCommand::AudioTrack { track }).unwrap();
    film.until("the sound does not come back", |_, file| {
        let mut tracks = file.tracks.iter();
        tracks.any(|track| track.kind == TrackKind::Audio && track.selected)
    });
    // All that was asked for has its answer, and then nothing more is said of it.
    let start = Instant::now();
    while start.elapsed() < Duration::from_millis(300) {
        film.player.react(mpv.wait(0.02)).unwrap();
    }
    assert!(film.player.choosing.is_empty());
    let warnings = film.said().matches(WARNING).count();
    for _ in 0..2 {
        let tracks = film.said().matches(TRACKS).count();
        film.obey(MediaCommand::SubtitleTrack { track: Some(1) })
            .unwrap();
        film.until_said(TRACKS, tracks + 1);
    }
    assert_eq!(film.said().matches(WARNING).count(), warnings);
    // It has the file open.
    drop(film);
    drop(mpv);
    fs::remove_file(path).unwrap();
}

/// FR-25/AC-2 and AC-5.
#[test]
fn subtitles_inside_a_video_are_shown_hidden_and_moved() {
    let mpv = mpv(&[("ao", "null")]);
    let mut film = Trial::open(&mpv, &sample("tracks/two-audio.mkv"));
    film.stay_at(5);
    for (id, text) in [(1, "English 5"), (2, "Español 5"), (3, "Notes 5")] {
        film.obey(MediaCommand::SubtitleTrack { track: Some(id) })
            .unwrap();
        film.shows(text);
    }
    for (ms, text) in [(600, "Notes 4"), (0, "Notes 5")] {
        film.obey(MediaCommand::SubtitleDelay { ms }).unwrap();
        film.shows(text);
    }
    // While it is paused, mpv does not always have those that come later.
    film.obey(MediaCommand::SubtitleDelay { ms: -600 }).unwrap();
    film.obey(MediaCommand::Play).unwrap();
    film.until("they are not shown earlier", |mpv, _| {
        let at = mpv.number("time-pos").unwrap_or_default();
        let later = format!("Notes {}", at as u64 + 1);
        (0.5..0.9).contains(&at.fract()) && mpv.text("sub-text") == Some(later)
    });
    film.obey(MediaCommand::SubtitleRoom { percent: 12 })
        .unwrap();
    film.until("they do not go up", |mpv, _| {
        mpv.number("sub-pos") == Some(88.0)
    });
    film.obey(MediaCommand::SubtitleTrack { track: None })
        .unwrap();
    film.shows("");
    film.until("the change is not told", |_, file| {
        let mut tracks = file.tracks.iter();
        !tracks.any(|track| track.kind == TrackKind::Subtitle && track.selected)
    });

    // None of it is for the next file.
    film.obey(MediaCommand::SubtitleDelay { ms: 900 }).unwrap();
    film.obey(MediaCommand::AudioTrack { track: Some(2) })
        .unwrap();
    film.until("the sound does not change", |mpv, _| {
        mpv.integer("aid") == Some(2)
    });
    film.player.file = None;
    film.obey(load(&sample("tracks/film.mp4"))).unwrap();
    film.until("the next one does not start", |_, file| file.started);
    assert_eq!(mpv.number("sub-delay"), Some(0.0));
}

/// FR-25/AC-3 and AC-4.
#[test]
fn subtitles_of_other_files_are_found_or_added() {
    let mpv = mpv(&[("ao", "null")]);
    let mut film = Trial::open(&mpv, &sample("tracks/film.mp4"));
    let beside = film.tracks(TrackKind::Subtitle);
    assert_eq!(beside.len(), 3, "{beside:?}");
    assert!(beside.iter().all(|track| track.external));
    film.stay_at(3);
    for (codec, text) in [
        ("subrip", "Beside 3"),
        ("ass", "Al lado 3"),
        ("webvtt", "Web 3"),
    ] {
        let mut tracks = beside.iter();
        let track = tracks.find(|track| track.codec.as_deref() == Some(codec));
        let track = Some(track.expect(codec).id);
        film.obey(MediaCommand::SubtitleTrack { track }).unwrap();
        film.shows(text);
    }
    for (count, (extension, text)) in (4..).zip([
        ("srt", "Loose SRT 3"),
        ("ass", "Loose ASS 3"),
        ("ssa", "Loose SSA 3"),
        ("vtt", "Loose VTT 3"),
    ]) {
        let path = sample(&format!("tracks/loose.{extension}"));
        // The second time it is the same one.
        for _ in 0..2 {
            film.obey(add(&path)).unwrap();
            film.shows(text);
        }
        film.until("they are not told, or twice", |_, file| {
            let is_subtitle = |track: &&Track| track.kind == TrackKind::Subtitle;
            file.tracks.iter().filter(is_subtitle).count() == count
        });
    }
    // What is not a file of subtitles changes nothing.
    let error = film.obey(add(&sample("tracks/two-audio.mkv"))).unwrap_err();
    assert_eq!(error.kind, ErrorKind::Unsupported);
    for address in ["http://127.0.0.1:9/a.srt", "a.srt", "memory://a.srt"] {
        let error = film.obey(add(Path::new(address))).unwrap_err();
        assert_eq!(error.kind, ErrorKind::Internal, "{address}");
    }
    let error = film
        .obey(add(&sample("tracks").join("none.srt")))
        .unwrap_err();
    assert_eq!(error.kind, ErrorKind::NotFound);
    film.shows("Loose VTT 3");
}

/// Decision 0017: there is no decoder for teletext, so it is not a choice. The others keep the numbers of mpv.
#[test]
fn teletext_is_not_offered_and_the_other_subtitles_work() {
    let path = sample("tracks/teletext.ts");
    // By itself mpv chooses none, and also if it prefers the language of the teletext, it ends without it.
    for more in [("ao", "null"), ("slang", "eng")] {
        let mpv = mpv(&[("ao", "null"), more]);
        let mut film = Trial::open(&mpv, &path);
        assert_eq!(
            mpv.text("track-list/2/codec").as_deref(),
            Some("dvb_teletext"),
            "the sample has no teletext"
        );
        let known: Vec<_> = film.player.file.as_ref().unwrap().tracks.iter().collect();
        let known: Vec<_> = known.iter().map(|one| (one.kind, one.id)).collect();
        let expected = [
            (TrackKind::Video, 1),
            (TrackKind::Audio, 1),
            (TrackKind::Subtitle, 2),
        ];
        assert_eq!(known, expected, "{more:?}");
        assert_eq!(film.selected(TrackKind::Subtitle), None, "{more:?}");
        assert_eq!(mpv.text("sid").as_deref(), Some("no"), "{more:?}");
        assert!(!film.said().contains("teletext"));

        // The white box of the other one is there in the even seconds.
        film.stay_at(4);
        film.obey(MediaCommand::SubtitleTrack { track: Some(2) })
            .unwrap();
        film.until("it is not told", |_, file| {
            file.tracks
                .iter()
                .any(|track| track.id == 2 && track.selected)
        });
        assert_eq!(mpv.integer("sid"), Some(2));
        film.until("it is not shown", |mpv, _| {
            mpv.number("sub-start").is_some()
        });
        film.obey(MediaCommand::SubtitleDelay { ms: 500 }).unwrap();
        film.until("it does not move", |mpv, _| {
            mpv.number("sub-delay") == Some(0.5)
        });
        film.obey(MediaCommand::SubtitleTrack { track: None })
            .unwrap();
        film.until("it does not go away", |_, file| {
            !file
                .tracks
                .iter()
                .any(|track| track.id == 2 && track.selected)
        });
    }
}

/// The picture and the sound of a film whose only subtitles are teletext.
#[test]
fn a_film_with_only_teletext_plays_to_its_end_without_subtitles() {
    let mpv = mpv(&[("ao", "null")]);
    let mut film = Trial::open(&mpv, &sample("tracks/only-teletext.ts"));
    assert!(film.tracks(TrackKind::Subtitle).is_empty());
    film.until_said(r#""ended":true"#, 1);
    let said = film.said();
    assert!(!said.contains(r#""event":"stopped""#), "{said}");
    assert!(!said.contains("teletext"), "{said}");
}

/// Subtitles that name a font, a picture, a sound and a program in `address`, in every way that their formats have.
fn linked(address: &str) -> [(&'static str, String); 4] {
    let events = |marked: &str| {
        let line = |kind: &str, text: &str| {
            format!("{kind}: {marked}0:00:00.00,0:00:20.00,Default,{text}\n")
        };
        [
            line("Picture", address),
            line("Movie", address),
            line("Sound", address),
            line("Command", address),
            line(
                "Dialogue",
                &format!("{{\\fn{address}\\1img(0,{address})\\img({address})}}Hello"),
            ),
        ]
        .concat()
    };
    let ass = format!(
        "[Script Info]\nScriptType: v4.00+\n\n[V4+ Styles]\nFormat: Name, Fontname, Fontsize\n\
         Style: Default,{address},40\n\n[Fonts]\nfontname: {address}\n\n[Graphics]\n\
         filename: {address}\n\n[Events]\nFormat: Layer, Start, End, Style, Text\n{}",
        events("0,")
    );
    let ssa = format!(
        "[Script Info]\nScriptType: v4.00\n\n[V4 Styles]\nFormat: Name, Fontname, Fontsize\n\
         Style: Default,{address},40\n\n[Events]\nFormat: Marked, Start, End, Style, Text\n{}",
        events("Marked=0,")
    );
    let time = "00:00:00.000 --> 00:00:20.000";
    let srt = format!(
        "1\n{}\n<font face=\"{address}\">Hello</font><img src=\"{address}\"/>{{\\fn{address}}}\n",
        time.replace('.', ",")
    );
    let vtt = format!(
        "WEBVTT\n\nSTYLE\n@import url({address});\n@font-face {{ font-family: a; src: url({address}); }}\n\
         ::cue {{ font-family: a; background: url({address}); }}\n\n{time}\n<c.a>Hello</c>\n"
    );
    [("ass", ass), ("ssa", ssa), ("srt", srt), ("vtt", vtt)]
}

/// P15/AC-2. They are drawn, because only then are their fonts looked for.
#[test]
fn subtitles_that_name_fonts_and_pictures_make_no_connection() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let address = format!("http://{}/font.ttf", server.local_addr().unwrap());
    let folder = env::temp_dir().join(format!("leview-linked-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let mpv = mpv(&[("ao", "null")]);
    let mut film = Trial::open(&mpv, &sample("video/long.mkv"));
    film.stay_at(5);
    for (extension, content) in linked(&address) {
        let path = folder.join(format!("linked.{extension}"));
        fs::write(&path, content).unwrap();
        film.obey(add(&path)).unwrap();
        film.until("they are not shown", |mpv, _| {
            mpv.text("sub-text")
                .is_some_and(|text| text.contains("Hello"))
        });
        let picture = folder.join(format!("{extension}.png"));
        let arguments = ["screenshot-to-file", picture.to_str().unwrap(), "subtitles"];
        mpv.command(QUIET, &arguments).unwrap();
        film.until("they are not drawn", |_, _| {
            fs::metadata(&picture).is_ok_and(|file| file.len() > 0)
        });
        assert!(server.accept().is_err(), ".{extension} makes a connection");
        film.obey(MediaCommand::SubtitleTrack { track: None })
            .unwrap();
        film.shows("");
    }
    fs::remove_dir_all(folder).unwrap();
}

/// The tone of a song that is played faster or slower, in hertz, and how long it takes.
fn tone_at(speed: f64) -> (f64, f64) {
    let file = env::temp_dir().join(format!("leview-tone-{}-{speed}.wav", std::process::id()));
    let mpv = start_mpv(
        &library(),
        &Plays::Music,
        &[
            ("ao", "pcm"),
            ("ao-pcm-file", file.to_str().unwrap()),
            ("audio-format", "s16"),
            ("audio-channels", "mono"),
        ],
    )
    .unwrap();
    let mut song = Trial::new(&mpv);
    song.obey(MediaCommand::Speed { value: speed }).unwrap();
    song.obey(MediaCommand::Load {
        path: WidePath::from(sample("audio/pcm.wav").as_path()),
        paused: false,
        start_ms: 0,
        video: false,
        window: None,
    })
    .unwrap();
    song.until("it does not end", |mpv, file| {
        file.started && mpv.flag("eof-reached") == Some(true)
    });
    assert_eq!(mpv.number("speed"), Some(speed));
    drop(mpv);
    let bytes = fs::read(&file).unwrap();
    fs::remove_file(file).unwrap();
    let rate = f64::from(u32::from_le_bytes(bytes[24..28].try_into().unwrap()));
    let samples: Vec<_> = bytes[44..]
        .as_chunks()
        .0
        .iter()
        .map(|sample| f64::from(i16::from_le_bytes(*sample)))
        .collect();
    // The strongest tone near the one of the song, away from both ends.
    let middle = &samples[samples.len() / 4..samples.len() * 3 / 4];
    let strength = |hertz: f64| {
        let (mut across, mut up) = (0.0, 0.0);
        for (at, sample) in middle.iter().enumerate() {
            let angle = TAU * hertz * at as f64 / rate;
            across += sample * angle.cos();
            up += sample * angle.sin();
        }
        across.hypot(up)
    };
    let tones = (100..=1000).step_by(5).map(f64::from);
    let tone = tones.max_by(|one, other| strength(*one).total_cmp(&strength(*other)));
    (tone.unwrap(), samples.len() as f64 / rate)
}

/// FR-26/AC-1.
#[test]
fn the_speed_changes_how_long_it_takes_and_not_the_tone() {
    let (_, whole) = tone_at(1.0);
    for speed in [0.25, 0.5, 1.5, 2.0] {
        let (tone, seconds) = tone_at(speed);
        assert!((430.0..=450.0).contains(&tone), "{tone} Hz at {speed}x");
        let expected = whole / speed;
        assert!(
            (seconds - expected).abs() < expected * 0.05 + 0.2,
            "{seconds} s and not {expected} at {speed}x"
        );
    }
}

/// FR-30: while it is edited, it is seen turned besides how it is turned in the file, and also the next time that it is
/// opened.
#[test]
fn the_picture_is_turned_on_top_of_what_the_file_says() {
    let mpv = mpv(&[("ao", "null")]);
    let upright = sample("video/keyframes-10s.mp4");
    let mut film = Trial::open(&mpv, &upright);
    film.obey(MediaCommand::Pause).unwrap();
    let is_turned = |film: &mut Trial<'_>, degrees: i64| {
        film.until("it is not turned", |mpv, _| {
            mpv.integer("video-params/rotate") == Some(degrees)
        });
    };
    is_turned(&mut film, 0);
    for degrees in [90, 180, 270, 0] {
        film.obey(MediaCommand::Rotate { degrees }).unwrap();
        is_turned(&mut film, i64::from(degrees));
    }
    film.obey(MediaCommand::Rotate { degrees: 270 }).unwrap();
    film.obey(load(&sample("video/rotated.mp4"))).unwrap();
    film.until("it does not start", |_, file| file.started);
    is_turned(&mut film, 0);
}
