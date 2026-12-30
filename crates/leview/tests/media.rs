//! The UI side of the media worker with real workers and libmpv. Needs the files of `cargo xtask fixtures`,
//! opens no window and makes no sound.
#![allow(
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops at what it does not expect"
)]

mod common;

use std::collections::BTreeSet;
use std::net::TcpListener;
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};
use std::{env, fs, thread};

use common::media_worker::News;
use common::{Media, sample, workers};
use leview_core::ErrorKind;
use leview_core::formats::{FORMATS, Family, FormatId, Level};
use leview_core::ipc::{MediaCommand, MediaEvent, MediaInfo, Track, TrackKind, WidePath};
use leview_win::recycle;

fn video(name: &str) -> PathBuf {
    sample("video", name)
}

/// Waits until it plays. Also says what it warned of.
fn started(media: &mut Media) -> MediaInfo {
    let info = media.until_event(|event| match event {
        MediaEvent::Loaded(info) => Some(info.clone()),
        _ => None,
    });
    media.until_event(|event| matches!(event, MediaEvent::FirstFrame).then_some(()));
    info
}

/// The positions that it says, until the end or a stop. `None` is the end.
fn to_the_end(media: &mut Media) -> Option<(u64, ErrorKind)> {
    media.until_event(|event| match event {
        MediaEvent::State(state) if state.ended => Some(None),
        MediaEvent::Stopped { ms, kind } => Some(Some((*ms, *kind))),
        MediaEvent::Warning { .. } => panic!("its sound is not decoded"),
        _ => None,
    })
}

/// The name of each sample says what it has.
const SAMPLES: [(&str, FormatId, &str, &str); 30] = [
    ("h264-aac.mp4", FormatId::Mp4, "h264", "aac"),
    ("hevc-eac3.mp4", FormatId::Mp4, "hevc", "eac3"),
    ("mpeg4-mp3.mp4", FormatId::Mp4, "mpeg4", "mp3"),
    ("av1-aac.mp4", FormatId::Mp4, "av1", "aac"),
    ("h264-alac.m4v", FormatId::Mp4, "h264", "alac"),
    ("h264-pcm.mov", FormatId::Mov, "h264", "pcm_s16le"),
    ("prores-pcm.mov", FormatId::Mov, "prores", "pcm_s24le"),
    ("mjpeg-pcm.mov", FormatId::Mov, "mjpeg", "pcm_s16le"),
    ("h264-flac.mkv", FormatId::Mkv, "h264", "flac"),
    ("h264-dts.mkv", FormatId::Mkv, "h264", "dts"),
    ("hevc10-opus.mkv", FormatId::Mkv, "hevc", "opus"),
    ("av1-opus.webm", FormatId::Webm, "av1", "opus"),
    ("vp8-vorbis.webm", FormatId::Webm, "vp8", "vorbis"),
    ("vp9-opus.webm", FormatId::Webm, "vp9", "opus"),
    ("divx-mp3.avi", FormatId::Avi, "mpeg4", "mp3"),
    ("xvid-ac3.avi", FormatId::Avi, "mpeg4", "ac3"),
    ("wmv1-wma.wmv", FormatId::Wmv, "wmv1", "wmav1"),
    ("wmv2-wma.wmv", FormatId::Wmv, "wmv2", "wmav2"),
    ("vc1-wma.wmv", FormatId::Wmv, "vc1", "wmapro"),
    ("flv1-mp3.flv", FormatId::Flv, "flv1", "mp3"),
    ("h264-aac.flv", FormatId::Flv, "h264", "aac"),
    ("mpeg1-mp2.mpg", FormatId::Mpeg, "mpeg1video", "mp2"),
    ("mpeg2-ac3.mpeg", FormatId::Mpeg, "mpeg2video", "ac3"),
    ("h264-aac.ts", FormatId::Ts, "h264", "aac"),
    ("h264-ac3.mts", FormatId::Ts, "h264", "ac3"),
    ("mpeg2-ac3.m2ts", FormatId::Ts, "mpeg2video", "ac3"),
    ("h264-amr.3gp", FormatId::ThreeGp, "h264", "amr_nb"),
    ("mpeg2-ac3.vob", FormatId::Vob, "mpeg2video", "ac3"),
    ("theora-vorbis.ogv", FormatId::Ogv, "theora", "vorbis"),
    ("hdr10.mp4", FormatId::Mp4, "hevc", "aac"),
];

fn plays_to_its_end((name, format, picture, sound): (&str, FormatId, &str, &str)) {
    let path = video(name);
    assert_eq!(workers::recognise(&path).unwrap().id, format, "{name}");
    let mut media = Media::open(&path);
    let info = started(&mut media);
    let codec = |kind| {
        let track = info.tracks.iter().find(|track| track.kind == kind);
        track.and_then(|track| track.codec.as_deref())
    };
    assert_eq!(codec(TrackKind::Video), Some(picture), "{name}");
    assert_eq!(codec(TrackKind::Audio), Some(sound), "{name}");
    let shown = info.video.unwrap();
    // An MP4 with MPEG-4 Part 2 does not say it.
    if name != "mpeg4-mp3.mp4" {
        assert_eq!([shown.width, shown.height], [640, 360], "{name}");
    }
    let duration = info.duration_ms.unwrap();
    assert!((2_800..3_300).contains(&duration), "{name}: {duration} ms");
    assert_eq!(to_the_end(&mut media), None, "{name}");
}

#[test]
fn every_container_and_codec_plays_to_its_end() {
    let extensions: BTreeSet<_> = SAMPLES
        .iter()
        .filter_map(|(name, ..)| name.rsplit('.').next())
        .collect();
    for format in &FORMATS {
        if format.family == Family::Video && format.level == Level::Required {
            for extension in format.extensions {
                assert!(extensions.contains(extension), "there is no .{extension}");
            }
        }
    }

    // Several at the same time, because each one takes what it lasts.
    for samples in SAMPLES.chunks(6) {
        thread::scope(|scope| {
            for sample in samples {
                scope.spawn(|| plays_to_its_end(*sample));
            }
        });
    }

    // It is from another place, without sound.
    let path = video("wmv3.wmv");
    assert_eq!(workers::recognise(&path).unwrap().id, FormatId::Wmv);
    let info = started(&mut Media::open(&path));
    assert_eq!(info.tracks[0].codec.as_deref(), Some("wmv3"));
}

/// The name of each song says what it has.
const SONGS: [(&str, FormatId, &str); 18] = [
    ("mp3.mp3", FormatId::Mp3, "mp3"),
    ("aac.m4a", FormatId::M4a, "aac"),
    ("alac.m4a", FormatId::M4a, "alac"),
    ("adts.aac", FormatId::Aac, "aac"),
    ("flac.flac", FormatId::Flac, "flac"),
    ("deep.flac", FormatId::Flac, "flac"),
    ("pcm.wav", FormatId::Wav, "pcm_s16le"),
    ("vorbis.ogg", FormatId::Ogg, "vorbis"),
    ("opus.opus", FormatId::Opus, "opus"),
    ("wma.wma", FormatId::Wma, "wmav2"),
    ("pcm.aiff", FormatId::Aiff, "pcm_s16be"),
    ("little.aifc", FormatId::Aiff, "pcm_s16le"),
    ("ape.ape", FormatId::Ape, "ape"),
    ("ac3.ac3", FormatId::Ac3, "ac3"),
    ("dts.dts", FormatId::Dts, "dts"),
    ("narrow.amr", FormatId::Amr, "amr_nb"),
    ("wide.amr", FormatId::Amr, "amr_wb"),
    ("flac.mka", FormatId::Mka, "flac"),
];

fn opened(media: &mut Media) -> MediaInfo {
    media.until_event(|event| match event {
        MediaEvent::Loaded(info) => Some(info.clone()),
        _ => None,
    })
}

#[test]
fn every_kind_of_song_plays_to_its_end() {
    for format in FORMATS
        .iter()
        .filter(|format| format.family == Family::Audio)
    {
        let has_sample = SONGS.iter().any(|(_, id, _)| *id == format.id);
        assert!(has_sample, "there is no {:?}", format.id);
    }
    let plays = |folder: &str, (name, format, sound): (&str, FormatId, &str)| {
        let path = sample(folder, name);
        assert_eq!(workers::recognise(&path).unwrap().id, format, "{name}");
        let mut media = Media::open_song(&path);
        let info = opened(&mut media);
        assert_eq!(info.video, None, "{folder}/{name}: a cover is not a video");
        assert_eq!(info.tracks.len(), 1, "{folder}/{name}");
        assert_eq!(info.tracks[0].codec.as_deref(), Some(sound), "{name}");
        let duration = info.duration_ms.unwrap();
        assert!((2_800..3_700).contains(&duration), "{name}: {duration} ms");
        assert_eq!(to_the_end(&mut media), None, "{folder}/{name}");
    };
    for songs in SONGS.chunks(6) {
        thread::scope(|scope| {
            for song in songs {
                scope.spawn(|| plays("audio", *song));
                scope.spawn(|| plays("audio/plain", *song));
            }
        });
    }
}

#[test]
fn a_whole_song_is_never_damaged_and_one_that_is_cut_may_be() {
    // The first one seems to last twice as long as it does.
    for (name, length) in [
        ("no-length.mp3", 12_000),
        ("no-length.flac", 3_000),
        ("no-length.wav", 3_000),
        ("large-cover.mp3", 3_000),
    ] {
        let mut media = Media::open_song(&sample("audio", name));
        opened(&mut media);
        let mut last = 0;
        let stopped = media.until_event(|event| match event {
            MediaEvent::Time { ms } => {
                last = *ms;
                None
            }
            MediaEvent::State(state) if state.ended => Some(None),
            MediaEvent::Stopped { ms, kind } => Some(Some((*ms, *kind))),
            _ => None,
        });
        assert_eq!(stopped, None, "{name}");
        assert!(last + 500 > length, "{name} ended at {last} ms");
    }

    let folder = env::temp_dir().join(format!("leview-cut-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    let cut = |name: &str| {
        let song = fs::read(sample("music", name)).unwrap();
        let path = folder.join(name);
        fs::write(&path, &song[..song.len() / 2]).unwrap();
        let mut media = Media::open_song(&path);
        opened(&mut media);
        to_the_end(&mut media)
    };
    // These say how long they are.
    for name in ["02 Sal en las ventanas.flac", "10 Sexta ola.aiff"] {
        let (ms, kind) = cut(name).expect(name);
        assert!((1_000..4_000).contains(&ms), "{name} stopped at {ms} ms");
        assert_eq!(kind, ErrorKind::Damaged, "{name}");
    }
    // FFmpeg takes the length of these from what there is of them.
    for name in ["09 Viento del este.wav", "01 Costa sur.mp3"] {
        assert_eq!(cut(name), None, "{name}");
    }
    fs::remove_dir_all(folder).unwrap();
}

#[test]
fn a_file_without_picture_says_so_and_plays() {
    for name in ["sound-only.mp4", "sound-only.mkv", "sound-only.webm"] {
        let mut media = Media::open(&sample("audio", name));
        assert_eq!(opened(&mut media).video, None, "{name}");
        assert_eq!(to_the_end(&mut media), None, "{name}");
    }
}

/// The number of the file that is being opened, and what happens with it.
fn outcome(media: &mut Media, load: u64) -> Result<MediaInfo, ErrorKind> {
    loop {
        match media.next(Duration::from_secs(30)).expect("no news") {
            News::Opening(number) if number == load => break,
            News::Failed(error) => panic!("it failed: {error}"),
            _ => {}
        }
    }
    loop {
        match media.next(Duration::from_secs(30)).expect("no news") {
            News::Event(MediaEvent::Loaded(info)) => return Ok(info),
            News::Refused(error) => return Err(error.kind),
            News::Failed(error) => panic!("it failed: {error}"),
            _ => {}
        }
    }
}

#[test]
fn one_worker_plays_a_song_after_another() {
    let song = |name| sample("audio", name);
    let mut media = Media::open_song(&song("mp3.mp3"));
    outcome(&mut media, 1).unwrap();
    // One that cannot be played does not stop the others.
    media.load(&sample("music-broken", "2 Boya.mp3"), false);
    let refused = outcome(&mut media, 2).unwrap_err();
    assert!(matches!(
        refused,
        ErrorKind::Unsupported | ErrorKind::Damaged
    ));
    media.load(Path::new(r"C:\Leview tests\nothing here.mp3"), false);
    assert_eq!(outcome(&mut media, 3).unwrap_err(), ErrorKind::NotFound);
    // What has the name of a file and is none.
    media.load(Path::new(r"\\.\NUL"), false);
    assert_eq!(outcome(&mut media, 4).unwrap_err(), ErrorKind::Unsupported);
    media.load(&song("flac.flac"), false);
    let info = outcome(&mut media, 5).unwrap();
    assert_eq!(info.tracks[0].codec.as_deref(), Some("flac"));
    assert_eq!(to_the_end(&mut media), None);

    // Of many in a hurry, the last one plays.
    for _ in 0..5 {
        media.load(&song("vorbis.ogg"), false);
        media.load(&song("wma.wma"), false);
    }
    media.load(&song("opus.opus"), false);
    let info = outcome(&mut media, 16).unwrap();
    assert_eq!(info.tracks[0].codec.as_deref(), Some("opus"));
    assert_eq!(to_the_end(&mut media), None);
}

#[test]
fn a_video_of_a_turned_phone_says_how_to_turn_it() {
    let info = started(&mut Media::open(&video("rotated.mp4")));
    let shown = info.video.unwrap();
    assert_eq!([shown.width, shown.height], [360, 640]);
    assert_eq!(shown.rotation, 90);
}

#[test]
fn sound_that_cannot_be_decoded_is_a_warning_and_the_picture_plays() {
    let mut media = Media::open(&video("unknown-sound.avi"));
    started(&mut media);
    media.until_event(|event| match event {
        MediaEvent::Warning { sound_unsupported } => sound_unsupported.then_some(()),
        _ => None,
    });
    assert_eq!(to_the_end(&mut media), None);
    // One without sound has nothing to warn of.
    let mut media = Media::open(&video("silent.mp4"));
    started(&mut media);
    assert_eq!(to_the_end(&mut media), None);
}

#[test]
fn damage_is_passed_over_or_stops_it_where_it_is() {
    let mut media = Media::open(&video("damaged-middle.mpg"));
    started(&mut media);
    assert_eq!(to_the_end(&mut media), None);

    let mut media = Media::open(&video("truncated.mp4"));
    let info = started(&mut media);
    assert!(info.duration_ms.unwrap() > 8_500);
    let (ms, kind) = to_the_end(&mut media).unwrap();
    assert!((2_000..7_000).contains(&ms), "it stopped at {ms} ms");
    assert_eq!(kind, ErrorKind::Damaged);
    // The part that is there can be seen again.
    media.send(MediaCommand::Seek {
        ms: 1_000,
        exact: true,
    });
    media.until(|news| matches!(news, News::Arrived).then_some(()));
    let first = position(&mut media);
    assert!((900..2_000).contains(&first), "it is at {first} ms");

    // What is left of these looks like a whole file, which lasted 9 s.
    for name in ["truncated.avi", "truncated.wmv"] {
        let mut media = Media::open(&video(name));
        started(&mut media);
        let (ms, kind) = to_the_end(&mut media).expect(name);
        assert!((2_000..7_000).contains(&ms), "{name} stopped at {ms} ms");
        assert_eq!(kind, ErrorKind::Damaged);
    }
    // And this one, which does not say how long it is, is whole.
    let mut media = Media::open(&video("no-length.wmv"));
    assert_eq!(started(&mut media).duration_ms, None);
    assert_eq!(to_the_end(&mut media), None);

    // The subtitles of this one last 10 s, and the rest 3 s. It is only damaged if it is also cut.
    let mut media = Media::open(&video("late-subtitles.mkv"));
    assert!(started(&mut media).duration_ms.unwrap() > 9_000);
    assert_eq!(to_the_end(&mut media), None);
    let mut media = Media::open(&video("truncated-subtitles.mkv"));
    started(&mut media);
    let (ms, kind) = to_the_end(&mut media).unwrap();
    assert!((500..2_500).contains(&ms), "it stopped at {ms} ms");
    assert_eq!(kind, ErrorKind::Damaged);

    let kind = |name| Media::open(&video(name)).failure().kind;
    assert_eq!(kind("header-only.mp4"), ErrorKind::Damaged);
    let empty = workers::recognise(&video("empty.mp4")).unwrap_err();
    assert_eq!(empty.kind, ErrorKind::Damaged);
    assert_eq!(
        Media::open(Path::new(r"C:\Leview tests\nothing here.mp4"))
            .failure()
            .kind,
        ErrorKind::NotFound
    );
}

fn position(media: &mut Media) -> u64 {
    media.until_event(|event| match event {
        MediaEvent::Time { ms } => Some(*ms),
        _ => None,
    })
}

fn is_paused(media: &mut Media, wanted: bool) {
    media.until_event(|event| match event {
        MediaEvent::State(state) => (state.paused == wanted).then_some(()),
        _ => None,
    });
}

#[test]
fn it_pauses_jumps_and_plays_again() {
    let mut media = Media::open(&video("long.mkv"));
    let info = started(&mut media);
    assert_eq!(info.duration_ms, Some(3_900_000));

    media.send(MediaCommand::Pause);
    is_paused(&mut media, true);
    // Nothing moves after the last position that was on its way.
    while media.next(Duration::from_millis(500)).is_some() {}

    // Of many jumps, only the last one matters.
    for ms in (0..=3_000_000).step_by(100_000) {
        media.send(MediaCommand::Seek { ms, exact: false });
    }
    media.send(MediaCommand::Seek {
        ms: 3_600_000,
        exact: true,
    });
    let start = Instant::now();
    media.until(|news| matches!(news, News::Arrived).then_some(()));
    assert!(start.elapsed() < Duration::from_secs(5));
    let there = position(&mut media);
    assert!((3_599_000..3_601_000).contains(&there), "it is at {there}");

    media.send(MediaCommand::Seek {
        ms: 3_899_000,
        exact: true,
    });
    media.send(MediaCommand::Play);
    assert_eq!(to_the_end(&mut media), None);
    media.send(MediaCommand::Play);
    let ms = media.until_event(|event| match event {
        MediaEvent::Time { ms } if *ms < 60_000 => Some(*ms),
        _ => None,
    });
    assert!(ms < 5_000, "it is at {ms}");
}

#[test]
fn a_jump_from_the_end_plays_only_what_was_playing() {
    let mut media = Media::open(&video("h264-aac.ts"));
    let end = started(&mut media).duration_ms.unwrap();
    let jump = |ms| MediaCommand::Seek { ms, exact: true };
    media.send(jump(end));
    assert_eq!(to_the_end(&mut media), None);
    media.send(jump(0));
    is_paused(&mut media, false);

    media.send(MediaCommand::Pause);
    is_paused(&mut media, true);
    for ms in [end, 0] {
        media.send(jump(ms));
        while let Some(news) = media.next(Duration::from_secs(1)) {
            if let News::Event(MediaEvent::State(state)) = news {
                assert!(state.paused, "it plays from {ms}");
            }
        }
    }
}

/// Files that ask for `address` in every way that a player knows.
fn references(address: &str) -> Vec<(&'static str, Vec<u8>)> {
    let atom = |name: &[u8; 4], content: &[u8]| {
        let length = content.len() as u32 + 8;
        [&length.to_be_bytes()[..], name, content].concat()
    };
    let url = [address.as_bytes(), b"\0"].concat();
    let length = (url.len() as u32).to_be_bytes();
    let reference = [&[0; 4][..], b"url ", &length, &url].concat();
    let movie = atom(
        b"moov",
        &atom(b"rmra", &atom(b"rmda", &atom(b"rdrf", &reference))),
    );
    let quicktime = [atom(b"ftyp", b"qt  \0\0\0\0qt  "), movie].concat();
    let text = |text: String| text.into_bytes();
    vec![
        ("list.m3u8", text(format!("#EXTM3U\n#EXT-X-VERSION:3\n#EXT-X-TARGETDURATION:3\n#EXTINF:3,\n{address}\n#EXT-X-ENDLIST\n"))),
        ("list.m3u", text(format!("#EXTM3U\n#EXTINF:3,A\n{address}\n"))),
        ("list.pls", text(format!("[playlist]\nFile1={address}\nNumberOfEntries=1\n"))),
        ("list.asx", text(format!("<asx version=\"3.0\"><entry><ref href=\"{address}\"/></entry></asx>"))),
        ("list.ffconcat", text(format!("ffconcat version 1.0\nfile '{address}'\n"))),
        ("list.txt", text(format!("{address}\n"))),
        ("list.edl", text(format!("# mpv EDL v0\n{address}\n"))),
        ("list.cue", text(format!("FILE \"{address}\" WAVE\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\n"))),
        ("list.mpd", text(format!("<?xml version=\"1.0\"?><MPD xmlns=\"urn:mpeg:dash:schema:mpd:2011\" type=\"static\" mediaPresentationDuration=\"PT3S\"><Period><AdaptationSet mimeType=\"video/mp4\"><Representation id=\"1\" bandwidth=\"1000\" codecs=\"avc1.42c01e\"><BaseURL>{address}</BaseURL></Representation></AdaptationSet></Period></MPD>"))),
        ("list.sdp", text("v=0\no=- 0 0 IN IP4 127.0.0.1\ns=a\nc=IN IP4 127.0.0.1\nt=0 0\nm=video 5004 RTP/AVP 96\na=rtpmap:96 H264/90000\n".to_owned())),
        ("movie.mov", quicktime),
    ]
}

/// True songs with an address in their tags, instead of a cover or of what they have.
fn linked_songs(address: &str) -> [(&'static str, Vec<u8>); 2] {
    [
        ("cover.mp3", with_linked_cover(address)),
        ("sheet.flac", with_sheet(address)),
    ]
}

/// An MP3 whose cover is an address.
fn with_linked_cover(address: &str) -> Vec<u8> {
    let picture = [b"\0-->\0\x03\0", address.as_bytes()].concat();
    let link = [b"\0\0", address.as_bytes()].concat();
    let mut frames = Vec::new();
    for (name, body) in [(b"APIC", picture), (b"WXXX", link)] {
        frames.extend(name);
        frames.extend((body.len() as u32).to_be_bytes());
        frames.extend([0, 0]);
        frames.extend(body);
    }
    // Seven bits in each byte.
    let length = [21, 14, 7, 0].map(|bits| (frames.len() >> bits & 0x7F) as u8);
    let sound = fs::read(sample("audio/plain", "mp3.mp3")).unwrap();
    [b"ID3\x03\0\0", &length[..], &frames, &sound].concat()
}

/// A FLAC with a cover that is an address, and with the list of a disc whose sound is there.
fn with_sheet(address: &str) -> Vec<u8> {
    let sheet = format!(
        "CUESHEET=FILE \"{address}\" WAVE\n  TRACK 01 AUDIO\n    INDEX 01 00:00:00\n  TRACK 02 AUDIO\n    INDEX 01 00:01:00\n"
    );
    let mut comments = [0; 4].to_vec();
    comments.extend(1_u32.to_le_bytes());
    comments.extend((sheet.len() as u32).to_le_bytes());
    comments.extend(sheet.as_bytes());
    let mut picture = 3_u32.to_be_bytes().to_vec();
    picture.extend(3_u32.to_be_bytes());
    picture.extend(b"-->");
    picture.extend([0; 20]);
    picture.extend((address.len() as u32).to_be_bytes());
    picture.extend(address.as_bytes());
    let block = |kind: u8, body: &[u8]| {
        let length = (body.len() as u32).to_be_bytes();
        [&[kind, length[1], length[2], length[3]], body].concat()
    };
    let song = fs::read(sample("audio/plain", "flac.flac")).unwrap();
    // After the name of the format and its first block, which is not the last one any more.
    let (start, rest) = song.split_at(42);
    let mut start = start.to_vec();
    start[4] &= 0x7F;
    [
        start,
        block(4, &comments),
        block(6, &picture),
        rest.to_vec(),
    ]
    .concat()
}

/// The names with which a file can pass for a song. All the demuxers for sound are behind them.
const SONG_NAMES: [&str; 14] = [
    "mp3", "m4a", "aac", "flac", "wav", "ogg", "opus", "wma", "aiff", "ape", "ac3", "dts", "amr",
    "mka",
];

/// A real movie that says that its picture is in another place.
fn with_external_data(address: &str) -> Vec<u8> {
    let mut movie = fs::read(video("h264-pcm.mov")).unwrap();
    let length = |movie: &[u8], at: usize| {
        u32::from_be_bytes(movie[at..at + 4].try_into().unwrap()) as usize
    };
    // Every box around the reference grows with it.
    let mut at = 0;
    for name in [b"moov", b"trak", b"mdia", b"minf", b"dinf", b"dref"] {
        while &movie[at + 4..at + 8] != name {
            at += length(&movie, at);
        }
        let grown = (length(&movie, at) + address.len() + 1) as u32;
        movie[at..at + 4].copy_from_slice(&grown.to_be_bytes());
        at += 8;
    }
    let entry = at + 8;
    let grown = (length(&movie, entry) + address.len() + 1) as u32;
    movie[entry..entry + 4].copy_from_slice(&grown.to_be_bytes());
    movie[entry + 4..entry + 8].copy_from_slice(b"url ");
    // Without the mark that says that it is this same file.
    movie[entry + 8..entry + 12].fill(0);
    let text = address.bytes().chain([0]);
    movie.splice(entry + 12..entry + 12, text);
    movie
}

#[test]
fn a_file_that_refers_to_an_address_makes_no_connection() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let address = format!("http://{}/video.ts", server.local_addr().unwrap());
    let folder = env::temp_dir().join(format!("leview-references-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();

    let mut files = references(&address);
    files.push(("external.mov", with_external_data(&address)));
    // A video whose subtitles, which mpv does open, are only an address.
    files.push(("subtitled.srt", format!("{address}\n").into_bytes()));
    for (name, content) in &files {
        fs::write(folder.join(name), content).unwrap();
        // With the name of a video, too.
        fs::write(folder.join(format!("{name}.mp4")), content).unwrap();
    }
    fs::copy(video("silent.mp4"), folder.join("subtitled.mp4")).unwrap();

    let asked = |name: &str| {
        let mut media = Media::open(&folder.join(name));
        // Until it fails or plays for a while. One of both always happens.
        media.until(|news| match news {
            News::Failed(_) | News::Refused(_) => Some(false),
            News::Event(MediaEvent::Time { ms }) if *ms > 500 => Some(true),
            _ => None,
        })
    };
    for (name, _) in &files {
        for name in [(*name).to_owned(), format!("{name}.mp4")] {
            // Some play what they have of their own.
            asked(&name);
            assert!(server.accept().is_err(), "{name} makes a connection");
        }
    }
    // And as songs. One worker opens all of them, so each one is a number.
    let mut songs = Vec::new();
    for (name, content) in &files {
        for extension in SONG_NAMES {
            songs.push((format!("{name}.{extension}"), content.clone()));
        }
    }
    songs.extend(linked_songs(&address).map(|(name, content)| (name.to_owned(), content)));
    let mut media: Option<Media> = None;
    for (number, (name, content)) in (1..).zip(&songs) {
        let path = folder.join(name);
        fs::write(&path, content).unwrap();
        match &media {
            Some(media) => media.load(&path, false),
            None => media = Some(Media::open_song(&path)),
        }
        let media = media.as_mut().unwrap();
        if outcome(media, number).is_ok() {
            media.until_event(|event| match event {
                MediaEvent::Time { ms } if *ms > 300 => Some(()),
                MediaEvent::Stopped { .. } => Some(()),
                MediaEvent::State(state) => state.ended.then_some(()),
                _ => None,
            });
        }
        assert!(server.accept().is_err(), "{name} makes a connection");
    }
    assert!(asked("subtitled.mp4"));
    assert!(server.accept().is_err());
    // An address in the place of a file is not one either.
    let mut media = Media::open(Path::new(&address));
    media.failure();
    assert!(server.accept().is_err(), "it opened an address");
    fs::remove_dir_all(folder).unwrap();
}

/// Those of MPEG streams have no index to find the point with.
#[test]
fn a_jump_ends_where_it_was_asked_in_every_container() {
    // After this the worker says that it has arrived although mpv has not, as `JUMP_LIMIT` says there.
    const JUMP_LIMIT: Duration = Duration::from_secs(2);
    let jumps = |name: &str| {
        let mut media = Media::open(&video(name));
        started(&mut media);
        for ms in [1000, 0, 2000] {
            let asked = Instant::now();
            media.send(MediaCommand::Seek { ms, exact: true });
            media.until(|news| matches!(news, News::Arrived).then_some(()));
            let took = asked.elapsed();
            let now = media.until_event(|event| match event {
                MediaEvent::Time { ms } => Some(*ms),
                _ => None,
            });
            let why = if took >= JUMP_LIMIT {
                "it ran out of time"
            } else {
                "it ended in another place"
            };
            assert!(
                (ms..ms + 400).contains(&now),
                "{name}: {now} and not {ms} after {took:?}: {why}"
            );
        }
    };
    let names = SAMPLES.map(|(name, ..)| name);
    // Few at a time: the picture goes on while it is waited for, and with a busy processor it would be too far.
    for names in names.chunks(2) {
        thread::scope(|scope| {
            for name in names {
                scope.spawn(|| jumps(name));
            }
        });
    }
}

/// The jump ends when the other file comes, and what mpv says of it later is not a second answer, which would stop the player.
#[test]
fn another_file_just_after_a_jump_plays() {
    let mut media = Media::open(&video("h264-aac.mp4"));
    started(&mut media);
    for name in ["h264-flac.mkv", "h264-aac.mp4", "vp9-opus.webm"] {
        media.send(MediaCommand::Seek {
            ms: 1_000,
            exact: true,
        });
        media.load(&video(name), true);
        started(&mut media);
    }
    assert_eq!(to_the_end(&mut media), None);
}

/// This one has a picture every 480 ms and nothing between two of them, so a jump ends in one of those: an exact one in the
/// first that is not before the point, and the others in the last that is not after it.
#[test]
fn a_jump_in_an_ogv_with_few_pictures_ends_in_one_of_them() {
    let mut media = Media::open(&video("few-pictures.ogv"));
    started(&mut media);
    // Two in a row never end in the same one, because a position that does not change is not said again.
    const JUMPS: [(u64, u64, u64); 5] = [
        (1_000, 1_440, 960),
        (0, 0, 0),
        (490, 960, 480),
        (2_000, 2_400, 1_920),
        (480, 480, 480),
    ];
    for exact in [true, false] {
        for (ms, next, last) in JUMPS {
            let asked = Instant::now();
            media.send(MediaCommand::Seek { ms, exact });
            media.until(|news| matches!(news, News::Arrived).then_some(()));
            let took = asked.elapsed();
            assert!(took < Duration::from_secs(1), "{ms}, {exact}: {took:?}");
            let now = media.until_event(|event| match event {
                MediaEvent::Time { ms } => Some(*ms),
                _ => None,
            });
            assert_eq!(now, if exact { next } else { last }, "{ms}, {exact}");
        }
    }
    // After the last picture there is only sound, and it still reaches its end.
    media.send(MediaCommand::Seek {
        ms: 2_900,
        exact: true,
    });
    media.until(|news| matches!(news, News::Arrived).then_some(()));
    assert_eq!(to_the_end(&mut media), None);
}

/// Text that passes for a transport stream: the byte that starts each packet is in its comments.
fn padded(text: &[u8]) -> Vec<u8> {
    let mut content = text.to_vec();
    content.extend(b"\n#");
    while content.len() < 188 * 30 {
        // The byte that is not text makes it more credible.
        content.push(match content.len() % 188 {
            187 => b'G',
            100 => b'\n',
            101 => b'#',
            102 => 0xFF,
            _ => b' ',
        });
    }
    content
}

/// The other files are on this computer: none of this uses the network.
#[test]
fn a_file_that_names_another_one_does_not_play_it() {
    let folder = env::temp_dir().join(format!("leview-siblings-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    fs::copy(video("silent.mp4"), folder.join("sibling.mp4")).unwrap();
    fs::copy(video("h264-aac.ts"), folder.join("sibling.ts")).unwrap();
    // A list that is only opened through another one.
    fs::write(
        folder.join("chain.m3u8"),
        "#EXTM3U\n#EXT-X-TARGETDURATION:3\n#EXTINF:3,\nsibling.ts\n#EXT-X-ENDLIST\n",
    )
    .unwrap();
    let whole = folder.join("sibling.ts").to_str().unwrap().to_owned();

    let mut played = Vec::new();
    for (kind, address) in [
        ("mp4", "sibling.mp4"),
        ("ts", "sibling.ts"),
        ("whole", &whole),
        ("chain", "chain.m3u8"),
    ] {
        for (name, content) in references(address) {
            for (name, content) in [
                (format!("{kind}-{name}"), content.clone()),
                (format!("{kind}-{name}.mp4"), content.clone()),
                (format!("{kind}-{name}.ts"), padded(&content)),
            ] {
                let path = folder.join(&name);
                fs::write(&path, content).unwrap();
                let mut media = Media::open(&path);
                let plays = media.until(|news| match news {
                    News::Failed(_) | News::Refused(_) => Some(false),
                    News::Event(MediaEvent::FirstFrame) => Some(true),
                    _ => None,
                });
                if plays {
                    let seen = workers::recognise(&path).map(|format| format.id);
                    played.push(format!("{name} (the window sees {seen:?})"));
                }
            }
        }
    }
    fs::remove_dir_all(folder).unwrap();
    assert!(played.is_empty(), "these play another file: {played:#?}");
}

#[test]
fn a_song_that_names_another_one_does_not_play_it() {
    let folder = env::temp_dir().join(format!("leview-songs-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    // The only one with this codec.
    let sibling = folder.join("sibling.opus");
    fs::copy(sample("audio/plain", "opus.opus"), &sibling).unwrap();
    let mut files = Vec::new();
    for (kind, address) in [
        ("near", "sibling.opus"),
        ("whole", sibling.to_str().unwrap()),
    ] {
        for (name, content) in references(address) {
            for extension in SONG_NAMES {
                files.push((format!("{kind}-{name}.{extension}"), content.clone()));
                files.push((format!("{kind}-{name}-long.{extension}"), padded(&content)));
            }
        }
        for (name, content) in linked_songs(address) {
            files.push((format!("{kind}-{name}"), content));
        }
    }
    let mut media: Option<Media> = None;
    let (mut own, mut others) = (Vec::new(), Vec::new());
    for (number, (name, content)) in (1..).zip(&files) {
        let path = folder.join(name);
        fs::write(&path, content).unwrap();
        match &media {
            Some(media) => media.load(&path, false),
            None => media = Some(Media::open_song(&path)),
        }
        if let Ok(info) = outcome(media.as_mut().unwrap(), number) {
            let is_other = |codec: Option<&str>| codec == Some("opus");
            if info
                .tracks
                .iter()
                .any(|track| is_other(track.codec.as_deref()))
            {
                others.push(name.clone());
            } else {
                own.push((name.clone(), info.duration_ms));
            }
        }
    }
    drop(media);
    fs::remove_dir_all(folder).unwrap();
    assert!(others.is_empty(), "these play another file: {others:#?}");
    // The true songs play what they are.
    for name in ["near-cover.mp3", "near-sheet.flac"] {
        let (_, duration) = own.iter().find(|(own, _)| own == name).expect(name);
        assert!((2_900..3_100).contains(&duration.unwrap()), "{name}");
    }
}

const SUBTITLES: [(&str, &str); 3] = [
    ("srt", "1\n00:00:00,000 --> 00:00:03,000\nHello\n"),
    ("vtt", "WEBVTT\n\n00:00.000 --> 00:03.000\nHello\n"),
    (
        "ass",
        "[Script Info]\nScriptType: v4.00+\n\n[Events]\nFormat: Start, End, Text\nDialogue: 0:00:00.00,0:00:03.00,Hello\n",
    ),
];

/// How many of the tracks of `film.mp4` are of other files.
fn external_tracks(folder: &Path) -> usize {
    let info = started(&mut Media::open(&folder.join("film.mp4")));
    info.tracks.iter().filter(|track| track.external).count()
}

#[test]
fn subtitles_beside_a_video_are_read_but_not_the_files_that_they_name() {
    let folder = env::temp_dir().join(format!("leview-subtitles-{}", std::process::id()));
    let mut read = Vec::new();
    for (extension, content) in SUBTITLES {
        let beside = folder.join(extension);
        fs::create_dir_all(&beside).unwrap();
        fs::copy(video("silent.mp4"), beside.join("film.mp4")).unwrap();
        fs::write(beside.join(format!("film.{extension}")), content).unwrap();
        assert_eq!(external_tracks(&beside), 1, "a true .{extension}");

        // Now the true ones have another name, and those of the video name them.
        fs::write(beside.join("sibling.srt"), SUBTITLES[0].1).unwrap();
        fs::write(
            beside.join("list.m3u8"),
            "#EXTM3U\n#EXTINF:3,\nsibling.srt\n",
        )
        .unwrap();
        for address in ["sibling.srt", "list.m3u8"] {
            for (name, content) in references(address) {
                fs::write(beside.join(format!("film.{extension}")), content).unwrap();
                let tracks = external_tracks(&beside);
                if tracks > 0 {
                    read.push(format!("{name} as .{extension}, naming {address}"));
                }
            }
        }
    }
    let _ = fs::remove_dir_all(folder);
    assert!(read.is_empty(), "these read another file: {read:#?}");
}

/// FR-25/AC-1 and AC-2, through the process.
#[test]
fn the_tracks_of_a_film_change_while_it_plays() {
    let mut media = Media::open(&sample("tracks", "two-audio.mkv"));
    let info = started(&mut media);
    let mut change = |command: MediaCommand, kind: TrackKind, wanted: Option<i64>| {
        media.send(command);
        media.until_event(|event| match event {
            MediaEvent::Tracks { tracks } => {
                let mut tracks = tracks.iter().filter(|track| track.kind == kind);
                let selected = tracks.find(|track| track.selected);
                (selected.map(|track| track.id) == wanted).then_some(())
            }
            _ => None,
        });
    };
    assert_eq!(info.tracks.len(), 6);
    for track in [Some(2), Some(1)] {
        change(MediaCommand::AudioTrack { track }, TrackKind::Audio, track);
    }
    for track in [Some(2), Some(3), None, Some(1)] {
        change(
            MediaCommand::SubtitleTrack { track },
            TrackKind::Subtitle,
            track,
        );
    }
    media.send(MediaCommand::SubtitleDelay { ms: -500 });
    media.send(MediaCommand::SubtitleRoom { percent: 10 });
    media.send(MediaCommand::Speed { value: 2.0 });
    // It goes on, and its end is that of the file.
    assert_eq!(to_the_end(&mut media), None);
}

/// FR-25/AC-4 and P15/AC-2: the subtitles that the user adds.
#[test]
fn added_subtitles_are_told_and_what_they_name_is_not_opened() {
    let server = TcpListener::bind("127.0.0.1:0").unwrap();
    server.set_nonblocking(true).unwrap();
    let address = format!("http://{}/a.srt", server.local_addr().unwrap());
    let folder = env::temp_dir().join(format!("leview-added-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    fs::write(folder.join("sibling.srt"), SUBTITLES[0].1).unwrap();

    let mut media = Media::open(&video("long.mkv"));
    started(&mut media);
    let mut add = |name: &str, content: &[u8]| {
        let path = folder.join(name);
        fs::write(&path, content).unwrap();
        media.send(MediaCommand::AddSubtitle {
            path: WidePath::from(path.as_path()),
        });
        media.until(|news| match news {
            News::NotAdded => Some(None),
            News::Event(MediaEvent::Tracks { tracks }) => {
                let is_new = |track: &&Track| track.external && track.selected;
                tracks.iter().find(is_new).map(|track| Some(track.clone()))
            }
            _ => None,
        })
    };
    for (number, (extension, _)) in SUBTITLES.iter().enumerate() {
        for address in [address.as_str(), "sibling.srt"] {
            for (name, content) in references(address) {
                let added = add(&format!("{number}-{name}.{extension}"), &content);
                assert_eq!(added, None, "{name} as .{extension}, naming {address}");
                assert!(server.accept().is_err(), "{name} makes a connection");
            }
        }
    }
    for (extension, content) in SUBTITLES {
        let added = add(&format!("true.{extension}"), content.as_bytes());
        assert_eq!(added.unwrap().kind, TrackKind::Subtitle, "{extension}");
    }
    drop(media);
    fs::remove_dir_all(folder).unwrap();
}

/// P10/AC-1: the files are copies of this test, in a folder of its own.
#[test]
fn what_plays_can_be_deleted_once_its_worker_ends() {
    let folder = env::temp_dir().join(format!("leview-release-{}", std::process::id()));
    fs::create_dir_all(&folder).unwrap();
    for (kind, name) in [("video", "h264-aac.mp4"), ("audio", "mp3.mp3")] {
        let path = folder.join(name);
        fs::copy(sample(kind, name), &path).unwrap();
        let mut media = if kind == "video" {
            Media::open(&path)
        } else {
            Media::open_song(&path)
        };
        media.until_event(|event| matches!(event, MediaEvent::Loaded(_)).then_some(()));
        // It is asked while it plays, so it cannot say that Leview itself is in the way.
        recycle::check(&path).unwrap();
        let file = recycle::fate(&path).unwrap().file;
        drop(media);
        // The process takes a moment to end, and it is waited for this long.
        let start = Instant::now();
        while let Err(error) = recycle::destroy(&path, file) {
            assert!(start.elapsed() < Duration::from_secs(2), "{name}: {error}");
            thread::sleep(Duration::from_millis(50));
        }
        assert!(!path.exists());
    }
    fs::remove_dir_all(folder).unwrap();
}

/// Where the picture of the timeline near a point is asked for.
fn look_at(media: &Media, ms: u64) {
    media.send(MediaCommand::Preview {
        ms,
        size: [320, 180],
        section: 0,
    });
}

/// FR-24/AC-1 and AC-2, through the process.
#[test]
fn the_pictures_of_the_timeline_come_while_it_plays() {
    let mut media = Media::open(&video("long-90min.mkv"));
    started(&mut media);
    // Of many points, only some are drawn, and the last one is.
    for step in 0..300 {
        look_at(&media, step * 10_000);
    }
    let mut drawn = 0;
    let last = media.until(|news| match news {
        News::Preview(ms, picture) => {
            drawn += 1;
            (*ms == 2_990_000).then(|| picture.is_some())
        }
        _ => None,
    });
    assert!(last && drawn < 60, "{drawn} were drawn");

    look_at(&media, 2_590_000);
    let picture = media.until(|news| match news {
        News::Preview(2_590_000, picture) => picture.as_ref().map(|picture| picture.size),
        _ => None,
    });
    assert_eq!(picture, [320, 180]);
    // What plays has not moved from its beginning.
    assert!(position(&mut media) < 60_000);

    // When nobody looks nothing else comes, and it goes on playing.
    look_at(&media, 1_000_000);
    media.send(MediaCommand::PreviewEnd);
    let start = Instant::now();
    while start.elapsed() < Duration::from_secs(2) {
        if let Some(News::Preview(ms, picture)) = media.next(Duration::from_millis(200)) {
            assert_eq!(ms, 1_000_000);
            assert!(picture.is_none() || start.elapsed() < Duration::from_millis(500));
        }
    }
    position(&mut media);
}
