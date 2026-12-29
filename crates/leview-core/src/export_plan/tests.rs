use super::*;
use crate::edit::History;
use crate::formats::{FORMATS, Family};

fn stream(index: u32, kind: StreamKind, codec: &str) -> Stream {
    Stream {
        index,
        kind,
        codec: codec.to_owned(),
        size: [1920, 1080],
        channels: 2,
        sample_rate: 48_000,
        ..Stream::default()
    }
}

/// A minute of picture and sound.
fn film(format: FormatId, extension: &str, picture: &str, sound: &str) -> Contents {
    Contents {
        format,
        extension: extension.to_owned(),
        bytes: Some(60_000_000),
        start_us: 0,
        streams: vec![
            stream(0, StreamKind::Video, picture),
            stream(1, StreamKind::Audio, sound),
        ],
        has_chapters: false,
        has_phone_tags: false,
        recorded: None,
    }
}

const LENGTH: u64 = 60_000;

/// From 12.34 s to 25 s, with the key picture at 10 s.
fn cut(cut: Cut) -> VideoEdit {
    let mut edit = VideoEdit::new(LENGTH);
    edit.set_start(12_340);
    edit.set_end(25_000);
    edit.cut = cut;
    edit
}

fn plan(contents: &Contents, edit: &VideoEdit) -> ExportPlan {
    plan_export(contents, edit, 10_000_000).unwrap()
}

fn line(plan: &ExportPlan) -> String {
    plan.arguments(&["-common".to_owned()], "file:x").join(" ")
}

fn has(plan: &ExportPlan, part: &str) -> bool {
    format!(" {} ", line(plan)).contains(&format!(" {part} "))
}

/// One of each container that a video can have, with codecs that are usual in it.
const EACH: [(FormatId, &str, &str, &str); 14] = [
    (FormatId::Mp4, "mp4", "h264", "aac"),
    (FormatId::Mp4, "m4v", "h264", "aac"),
    (FormatId::Mov, "mov", "h264", "aac"),
    (FormatId::ThreeGp, "3gp", "h264", "aac"),
    (FormatId::Mkv, "mkv", "h264", "opus"),
    (FormatId::Webm, "webm", "vp9", "opus"),
    (FormatId::Avi, "avi", "mpeg4", "mp3"),
    (FormatId::Ts, "ts", "h264", "aac"),
    (FormatId::Ts, "m2ts", "h264", "ac3"),
    (FormatId::Wmv, "wmv", "wmv2", "wmav2"),
    (FormatId::Flv, "flv", "h264", "aac"),
    (FormatId::Mpeg, "mpg", "mpeg2video", "mp2"),
    (FormatId::Vob, "vob", "mpeg2video", "ac3"),
    (FormatId::Ogv, "ogv", "theora", "vorbis"),
];

#[test]
fn every_video_container_is_here() {
    let videos = FORMATS.iter().filter(|info| info.family == Family::Video);
    for info in videos {
        assert!(EACH.iter().any(|each| each.0 == info.id), "{}", info.name);
    }
}

/// FR-29/AC-2 and AC-6.
#[test]
fn a_quick_cut_copies_everything_from_the_key_picture() {
    for (format, extension, picture, sound) in EACH {
        let contents = film(format, extension, picture, sound);
        let edit = cut(Cut::Quick);
        let plan = plan(&contents, &edit);
        let copies = [(0, Action::Copy), (1, Action::Copy)];
        assert_eq!(plan.tracks, copies, "{extension}");
        assert_eq!(plan.start_us, 10_000_000);
        assert!(has(&plan, "-ss 9.999999 -i file:x"), "{}", line(&plan));
        assert!(has(&plan, "-t 15.000000") && has(&plan, "-copypriorss 0"));
        assert_eq!(plan.bytes, Some(15_000_000));
        let earlier = Notice::StartsEarlier {
            at_ms: 10_000,
            chosen_ms: 12_340,
        };
        assert_eq!(plan.notices[0], earlier);
        if FormatInfo::of(format).writable {
            assert_eq!((plan.format, &plan.extension[..]), (format, extension));
            assert_eq!(plan.replacement, Ok(()));
            assert_eq!(plan.notices.len(), 1);
        } else {
            // Theirs is a codec that an MP4 has, or not.
            let to = if extension == "flv" {
                FormatId::Mp4
            } else {
                FormatId::Mkv
            };
            let notice = Notice::OtherFormat {
                to,
                from: format,
                because: Because::Unwritable,
            };
            assert_eq!(plan.format, to, "{extension}");
            assert_eq!(plan.notices[1], notice);
            assert_eq!(plan.replacement, Err(NoReplacement::OtherFormat));
        }
    }
}

/// FR-29/AC-3.
#[test]
fn an_exact_cut_compresses_the_picture_and_the_sound() {
    for (format, extension, picture, sound) in EACH {
        let contents = film(format, extension, picture, sound);
        let edit = cut(Cut::Exact);
        let plan = plan(&contents, &edit);
        assert_eq!(plan.start_us, 12_340_000, "{extension}");
        assert_eq!(plan.tracks[0].1, Action::Encode("libx264"));
        assert!(matches!(plan.tracks[1].1, Action::Encode(_)));
        assert!(plan.bytes.is_none());
        // From the key picture to the start, and from there on.
        assert!(has(&plan, "-ss 9.999999 -i file:x"));
        assert!(has(&plan, "-ss 2.340001 -t 12.660000"), "{}", line(&plan));
        assert!(has(&plan, "-c:0 libx264") && has(&plan, "-crf:0 18"));
        let starts = |notice: &Notice| matches!(notice, Notice::StartsEarlier { .. });
        assert!(!plan.notices.iter().any(starts));
        // A WebM cannot have H.264.
        let is_same = FormatInfo::of(format).writable && format != FormatId::Webm;
        assert_eq!(plan.format == format, is_same, "{extension}");
        assert_eq!(plan.replacement.is_ok(), is_same);
    }
    let webm = film(FormatId::Webm, "webm", "vp9", "opus");
    let plan = plan(&webm, &cut(Cut::Exact));
    let notice = Notice::OtherFormat {
        to: FormatId::Mp4,
        from: FormatId::Webm,
        because: Because::Picture,
    };
    assert_eq!(plan.notices, [notice]);
}

#[test]
fn a_sound_is_written_again_in_its_own_codec_if_there_is_one() {
    let encoder = |codec: &str, channels: u32| {
        let mut contents = film(FormatId::Mkv, "mkv", "h264", codec);
        contents.streams[1].channels = channels;
        let plan = plan(&contents, &cut(Cut::Exact));
        match plan.tracks[1].1.clone() {
            Action::Encode(encoder) => encoder,
            other => panic!("{other:?}"),
        }
    };
    for (codec, expected) in [
        ("aac", "aac"),
        ("mp3", "libmp3lame"),
        ("ac3", "ac3"),
        ("eac3", "eac3"),
        ("opus", "libopus"),
        ("vorbis", "libvorbis"),
        ("flac", "flac"),
        ("pcm_s24le", "pcm_s24le"),
        ("dts", "aac"),
        ("truehd", "aac"),
    ] {
        assert_eq!(encoder(codec, 2), expected);
    }
    // Eight channels, which that encoder does not write.
    assert_eq!(encoder("eac3", 8), "aac");
    let dts = film(FormatId::Mkv, "mkv", "h264", "dts");
    assert!(has(&plan(&dts, &cut(Cut::Exact)), "-b:1 256k"));
}

#[test]
fn a_picture_with_more_colours_keeps_them() {
    let mut contents = film(FormatId::Mp4, "mp4", "hevc", "aac");
    contents.streams[0].bits = 10;
    let deep = plan(&contents, &cut(Cut::Exact));
    for part in [
        "-c:0 libx265",
        "-crf:0 20",
        "-pix_fmt:0 yuv420p10le",
        "-tag:0 hvc1",
    ] {
        assert!(has(&deep, part), "{part}");
    }
    contents.format = FormatId::Avi;
    contents.streams[0].codec = "ffv1".to_owned();
    let moved = plan(&contents, &cut(Cut::Exact));
    assert_eq!(moved.format, FormatId::Mp4, "an AVI does not have it");
    // An odd side.
    contents.streams[0].size = [1919, 1080];
    let odd = plan(&contents, &cut(Cut::Exact));
    assert!(has(&odd, "-filter:0 crop=trunc(iw/2)*2:trunc(ih/2)*2"));
}

/// FR-30/AC-1 and P17/AC-4.
#[test]
fn turning_only_changes_a_mark_where_there_is_one() {
    for (format, extension, picture, sound) in EACH {
        let contents = film(format, extension, picture, sound);
        let mut edit = VideoEdit::new(LENGTH);
        edit.turn(1);
        let plan = plan(&contents, &edit);
        let has_mark = ["mp4", "m4v", "mov", "3gp"].contains(&extension);
        assert_eq!(contents.turning_compresses(), !has_mark, "{extension}");
        let is_encoded = matches!(plan.tracks[0].1, Action::Encode(_));
        assert_eq!(is_encoded, !has_mark);
        assert_eq!(plan.notices.contains(&Notice::Compressed), !has_mark);
        assert!(has(&plan, "-display_rotation:v:0 270"), "{}", line(&plan));
        assert!(!has(&plan, "-ss") && !has(&plan, "-t"));
        assert_eq!(plan.start_us, 0);
        if has_mark {
            assert_eq!(plan.replacement, Ok(()));
            assert_eq!(plan.tracks, [(0, Action::Copy), (1, Action::Copy)]);
        }
    }
}

#[test]
fn a_turn_adds_to_that_of_the_file() {
    let mut contents = film(FormatId::Mp4, "mp4", "h264", "aac");
    contents.streams[0].rotation = 90;
    let mut edit = VideoEdit::new(LENGTH);
    edit.turn(1);
    assert!(has(&plan(&contents, &edit), "-display_rotation:v:0 180"));
    edit.turn(-2);
    assert_eq!(edit.rotation(), 270);
    assert!(has(&plan(&contents, &edit), "-display_rotation:v:0 0"));
    contents.streams[0].is_mirrored = true;
    let mirrored = plan(&contents, &edit);
    assert!(has(
        &mirrored,
        "-display_rotation:v:0 180 -display_hflip:v:0"
    ));
    // Without a turn, the file says it by itself.
    let whole = plan(&contents, &VideoEdit::new(LENGTH));
    assert!(!line(&whole).contains("display_"));
}

/// FR-30/AC-2.
#[test]
fn without_sound_there_is_no_track_of_it_and_the_picture_is_the_same() {
    for (format, extension, picture, sound) in EACH {
        let mut contents = film(format, extension, picture, sound);
        contents.streams.push(stream(2, StreamKind::Audio, sound));
        contents.streams[2].title = Some("Notes".to_owned());
        assert!(contents.has_sound());
        let mut edit = VideoEdit::new(LENGTH);
        edit.mute = true;
        let plan = plan(&contents, &edit);
        assert_eq!(plan.tracks[0].1, Action::Copy, "{extension}");
        assert_eq!(plan.tracks[1].1, Action::Drop);
        assert_eq!(plan.tracks[2].1, Action::Drop);
        assert!(!has(&plan, "0:1") && !has(&plan, "0:2"));
        // The user has asked for it, so it is not news.
        let lost = |notice: &Notice| matches!(notice, Notice::Lost(_));
        assert!(!plan.notices.iter().any(lost));
        assert_eq!(plan.replacement.is_ok(), FormatInfo::of(format).writable);
    }
}

fn lost(plan: &ExportPlan) -> Vec<StreamKind> {
    let of = |notice: &Notice| match notice {
        Notice::Lost(lost) => Some(lost.iter().map(|lost| lost.kind).collect()),
        _ => None,
    };
    plan.notices.iter().find_map(of).unwrap_or_default()
}

/// FR-29/AC-5.
#[test]
fn a_track_that_cannot_be_kept_is_said_before() {
    let with = |format, extension: &str, kind, codec: &str| {
        let mut contents = film(format, extension, "h264", "aac");
        contents.streams.push(Stream {
            title: Some("Signs".to_owned()),
            language: Some("eng".to_owned()),
            ..stream(2, kind, codec)
        });
        contents
    };
    let edit = cut(Cut::Quick);
    use StreamKind::{Attachment, Audio, Cover, Data, Subtitle};
    for (format, extension, kind, codec, expected) in [
        (FormatId::Mp4, "mp4", Subtitle, "mov_text", Action::Copy),
        (
            FormatId::Mp4,
            "mp4",
            Subtitle,
            "hdmv_pgs_subtitle",
            Action::Drop,
        ),
        (FormatId::Mp4, "mp4", Cover, "mjpeg", Action::Copy),
        (FormatId::Mp4, "mp4", Data, "bin_data", Action::Drop),
        (FormatId::Mov, "mov", Cover, "mjpeg", Action::Drop),
        (FormatId::Mkv, "mkv", Subtitle, "ass", Action::Copy),
        (
            FormatId::Mkv,
            "mkv",
            Subtitle,
            "hdmv_pgs_subtitle",
            Action::Copy,
        ),
        (FormatId::Mkv, "mkv", Attachment, "ttf", Action::Copy),
        (FormatId::Mkv, "mkv", Cover, "mjpeg", Action::Drop),
        (FormatId::Ts, "ts", Subtitle, "dvb_subtitle", Action::Copy),
        (
            FormatId::Ts,
            "ts",
            Subtitle,
            "hdmv_pgs_subtitle",
            Action::Drop,
        ),
        (
            FormatId::Ts,
            "m2ts",
            Subtitle,
            "hdmv_pgs_subtitle",
            Action::Copy,
        ),
        (FormatId::Avi, "avi", Subtitle, "subrip", Action::Drop),
        // A sound that nobody knows how to read.
        (FormatId::Mkv, "mkv", Audio, "", Action::Drop),
    ] {
        let contents = with(format, extension, kind, codec);
        let plan = plan(&contents, &edit);
        assert_eq!(plan.tracks[2].1, expected, "{extension} {codec}");
        assert_eq!(plan.format, format);
        if expected == Action::Drop {
            let lost = Lost {
                kind,
                title: Some("Signs".to_owned()),
                language: Some("eng".to_owned()),
            };
            assert_eq!(plan.notices.last(), Some(&Notice::Lost(vec![lost])));
            assert_eq!(plan.replacement, Err(NoReplacement::Lost));
            assert!(!line(&plan).contains(":2"), "{}", line(&plan));
        } else {
            assert!(lost(&plan).is_empty());
            assert_eq!(plan.replacement, Ok(()));
        }
    }
    // The subtitles of a text become those of an MP4, and those of a picture take it to an MKV.
    let text = with(FormatId::Flv, "flv", Subtitle, "subrip");
    let mp4 = plan(&text, &edit);
    assert_eq!(mp4.format, FormatId::Mp4);
    assert_eq!(mp4.tracks[2].1, Action::Encode("mov_text"));
    let picture = with(FormatId::Vob, "vob", Subtitle, "dvd_subtitle");
    let mkv = plan(&picture, &edit);
    assert_eq!(mkv.format, FormatId::Mkv);
    assert_eq!(mkv.tracks[2].1, Action::Copy);
}

#[test]
fn what_the_container_makes_by_itself_is_not_lost() {
    let mut contents = film(FormatId::Mp4, "mp4", "h264", "aac");
    contents.has_chapters = true;
    for (index, tag) in [(2, "text"), (3, "tmcd")] {
        contents.streams.push(Stream {
            tag: tag.to_owned(),
            ..stream(index, StreamKind::Data, "bin_data")
        });
    }
    let kept = plan(&contents, &cut(Cut::Quick));
    assert_eq!(kept.notices.len(), 1, "{:?}", kept.notices);
    assert_eq!(kept.replacement, Ok(()));
    // Without chapters, it is a text of its own.
    contents.has_chapters = false;
    assert_eq!(lost(&plan(&contents, &cut(Cut::Quick))), [StreamKind::Data]);
}

#[test]
fn the_tracks_that_a_player_chooses_are_the_same() {
    let mut contents = film(FormatId::Mkv, "mkv", "h264", "aac");
    contents.streams[0].is_default = true;
    contents.streams.push(Stream {
        is_forced: true,
        ..stream(2, StreamKind::Subtitle, "ass")
    });
    let plan = plan(&contents, &cut(Cut::Quick));
    for part in [
        "-disposition:0 default",
        "-disposition:1 0",
        "-disposition:2 forced",
    ] {
        assert!(has(&plan, part), "{part}");
    }
}

#[test]
fn a_cover_comes_from_the_beginning_of_the_file() {
    let mut contents = film(FormatId::Mp4, "mp4", "h264", "aac");
    contents.streams.push(stream(2, StreamKind::Cover, "mjpeg"));
    let quick = plan(&contents, &cut(Cut::Quick));
    assert!(has(&quick, "-common -i file:x -t"), "{}", line(&quick));
    assert!(has(&quick, "-map 1:2") && has(&quick, "-disposition:2 attached_pic"));
    let exact = plan(&contents, &cut(Cut::Exact));
    assert!(
        has(
            &exact,
            "-ss 12.340000 -i file:x -common -i file:x -t 12.660000"
        ),
        "{}",
        line(&exact)
    );
}

#[test]
fn where_it_starts_is_only_said_if_it_is_another_moment() {
    let contents = film(FormatId::Mp4, "mp4", "h264", "aac");
    let edit = cut(Cut::Quick);
    let near = plan_export(&contents, &edit, 12_320_000).unwrap();
    assert!(near.notices.is_empty());
    assert_eq!(near.start_us, 12_320_000);
    // A key picture after the start would leave something out.
    let after = plan_export(&contents, &edit, 13_000_000).unwrap();
    assert_eq!(after.start_us, 12_340_000);
    let before = plan_export(&contents, &edit, 0).unwrap();
    assert!(!has(&before, "-ss") && !has(&before, "-copypriorss 0"));
    assert!(has(&before, "-t 25.000000"));
    // From the beginning there is nothing to look for.
    let mut first = VideoEdit::new(LENGTH);
    first.set_end(20_000);
    let first = plan_export(&contents, &first, 0).unwrap();
    assert!(!has(&first, "-ss") && has(&first, "-t 20.000000"));
}

#[test]
fn exact_without_a_cut_compresses_nothing() {
    let contents = film(FormatId::Mkv, "mkv", "h264", "aac");
    let mut edit = VideoEdit::new(LENGTH);
    edit.cut = Cut::Exact;
    edit.mute = true;
    assert_eq!(plan(&contents, &edit).tracks[0].1, Action::Copy);
}

#[test]
fn a_file_without_a_picture_is_not_a_video() {
    let mut contents = film(FormatId::Mkv, "mkv", "", "aac");
    let refused = |contents: &Contents| plan_export(contents, &cut(Cut::Quick), 0).unwrap_err();
    assert_eq!(refused(&contents).kind, ErrorKind::Unsupported);
    contents.streams.remove(0);
    assert_eq!(refused(&contents).kind, ErrorKind::Unsupported);
}

#[test]
fn the_part_that_is_kept_is_never_empty() {
    let mut edit = VideoEdit::new(LENGTH);
    assert!(!edit.is_trimmed());
    edit.set_end(0);
    assert_eq!((edit.start_ms(), edit.end_ms()), (0, LEAST_MS));
    edit.set_start(90_000);
    assert_eq!(edit.start_ms(), 0);
    edit.set_end(90_000);
    assert_eq!(edit.end_ms(), LENGTH);
    edit.set_start(90_000);
    assert_eq!(edit.start_ms(), LENGTH - LEAST_MS);
    assert_eq!(edit.selected_ms(), LEAST_MS);
    // One that is shorter than that is kept whole.
    let mut short = VideoEdit::new(40);
    short.set_start(20);
    short.set_end(10);
    assert_eq!((short.start_ms(), short.end_ms()), (0, 40));
}

/// FR-45.
#[test]
fn each_change_can_be_undone() {
    let mut history = History::<VideoEdit, ()>::new(VideoEdit::new(LENGTH));
    let mut steps = vec![*history.now()];
    let acts: [fn(&mut VideoEdit); 5] = [
        |edit| edit.set_start(5_000),
        |edit| edit.set_end(9_000),
        |edit| edit.cut = Cut::Exact,
        |edit| edit.turn(-1),
        |edit| edit.mute = true,
    ];
    for act in acts {
        let mut next = *history.now();
        act(&mut next);
        assert!(history.change(next, None));
        steps.push(next);
    }
    for step in steps.iter().rev().skip(1) {
        assert!(history.undo());
        assert_eq!(history.now(), step);
    }
    assert!(!history.has_changed());
    for step in &steps[1..] {
        assert!(history.redo());
        assert_eq!(history.now(), step);
    }
}

/// A copy says it too when it is not one.
#[test]
fn a_sound_that_a_quick_cut_compresses_is_said_before() {
    let sound = |format, extension: &str, codec: &str| {
        let contents = film(format, extension, "h264", codec);
        let plan = plan(&contents, &cut(Cut::Quick));
        let mut said = plan.notices.iter().filter_map(|notice| match notice {
            Notice::SoundCompressed(format) => Some(*format),
            _ => None,
        });
        (plan.tracks[1].1.clone(), said.next())
    };
    for (format, extension, codec) in [
        (FormatId::Mp4, "mp4", "truehd"),
        (FormatId::Mp4, "mp4", "vorbis"),
        (FormatId::Flv, "flv", "speex"),
        (FormatId::Flv, "flv", "nellymoser"),
    ] {
        let (action, said) = sound(format, extension, codec);
        assert_eq!(action, Action::Encode("aac"), "{extension} {codec}");
        assert!(said.is_some(), "{extension} {codec}");
    }
    // This one loses nothing, and these are copied.
    let (action, said) = sound(FormatId::Mp4, "mp4", "pcm_mulaw");
    assert_eq!((action, said), (Action::Encode("flac"), None));
    for (format, extension, _, codec) in EACH {
        assert_eq!(sound(format, extension, codec), (Action::Copy, None));
    }
    // Who chooses an exact cut or no sound already knows it.
    let contents = film(FormatId::Mp4, "mp4", "h264", "truehd");
    let mut mute = cut(Cut::Quick);
    mute.mute = true;
    for edit in [cut(Cut::Exact), mute] {
        let notices = plan(&contents, &edit).notices;
        let is_said = |notice: &Notice| matches!(notice, Notice::SoundCompressed(_));
        assert!(!notices.iter().any(is_said));
    }
}

#[test]
fn a_picture_that_is_only_copied_is_not_said_to_be_compressed() {
    let phone = film(FormatId::ThreeGp, "3gp", "hevc", "aac");
    let quick = plan(&phone, &cut(Cut::Quick));
    assert_eq!(quick.tracks[0].1, Action::Copy);
    let notice = |because| Notice::OtherFormat {
        to: FormatId::Mp4,
        from: FormatId::ThreeGp,
        because,
    };
    assert_eq!(quick.notices[1], notice(Because::Codec));
    assert_eq!(quick.replacement, Err(NoReplacement::OtherFormat));
    // With more colours, H.265 is what it turns into.
    let mut deep = phone;
    deep.streams[0].bits = 10;
    let exact = plan(&deep, &cut(Cut::Exact));
    assert_eq!(exact.notices, [notice(Because::Picture)]);
}

/// What is not expected of a picture that ends before the sound.
#[test]
fn how_long_the_picture_is_does_not_depend_on_the_other_tracks() {
    let mut contents = film(FormatId::Mp4, "mp4", "h264", "aac");
    let mut mute = VideoEdit::new(LENGTH);
    mute.mute = true;
    let length = |contents: &Contents, edit: &VideoEdit| plan(contents, edit).picture_us;
    assert_eq!(length(&contents, &mute), 60_000_000);
    contents.streams[0].end_us = Some(20_000_000);
    contents.streams[1].end_us = Some(60_000_000);
    assert_eq!(length(&contents, &mute), 20_000_000);
    // From the key picture.
    assert_eq!(length(&contents, &cut(Cut::Quick)), 10_000_000);
    contents.streams[0].end_us = Some(90_000_000);
    assert_eq!(length(&contents, &cut(Cut::Quick)), 15_000_000);
    contents.streams[0].end_us = Some(5_000_000);
    assert_eq!(length(&contents, &cut(Cut::Quick)), 0);
}
