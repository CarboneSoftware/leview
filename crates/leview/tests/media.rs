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
use leview_core::ipc::{MediaCommand, MediaEvent, MediaInfo, TrackKind};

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
            News::Failed(_) => Some(false),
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
    let jumps = |name: &str| {
        let mut media = Media::open(&video(name));
        started(&mut media);
        for ms in [1000, 0, 2000] {
            media.send(MediaCommand::Seek { ms, exact: true });
            media.until(|news| matches!(news, News::Arrived).then_some(()));
            let now = media.until_event(|event| match event {
                MediaEvent::Time { ms } => Some(*ms),
                _ => None,
            });
            assert!((ms..ms + 400).contains(&now), "{name}: {now} and not {ms}");
        }
    };
    let names = SAMPLES.map(|(name, ..)| name);
    for names in names.chunks(6) {
        thread::scope(|scope| {
            for name in names {
                scope.spawn(|| jumps(name));
            }
        });
    }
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
                    News::Failed(_) => Some(false),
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
