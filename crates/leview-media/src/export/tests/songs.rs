//! Songs: where they are cut, and their tags and covers.

use leview_core::export_plan::{NoReplacement, Notice};

use super::*;

const LENGTH: u64 = 12_000;
/// Of what is compared, which has only one channel.
const RATE: f64 = 8_000.0;
const TAGS: [(&str, &str); 6] = [
    ("title", "Marea baja; #2 = \u{E1}"),
    ("artist", "Los Faroles"),
    ("album", "Costa sur"),
    ("date", "2019-05-03"),
    ("track", "4/12"),
    ("genre", "Ambient"),
];

fn cut(cut: Cut, [start, end]: [u64; 2]) -> VideoEdit {
    let mut edit = VideoEdit::new(LENGTH);
    edit.set_start(start);
    edit.set_end(end);
    edit.cut = cut;
    edit
}

/// The format of a song, how FFmpeg writes it, and the format of a quick copy and of an exact one. None of them is one of
/// the other kind of file.
const EACH: [(&str, &str, FormatId, FormatId); 16] = [
    (
        "song.mp3",
        "-c:a libmp3lame -q:a 2",
        FormatId::Mp3,
        FormatId::Mp3,
    ),
    (
        "song.m4a",
        "-c:a aac -b:a 192k -f ipod",
        FormatId::M4a,
        FormatId::M4a,
    ),
    (
        "alac.m4a",
        "-c:a alac -f ipod",
        FormatId::M4a,
        FormatId::M4a,
    ),
    ("song.aac", "-c:a aac", FormatId::M4a, FormatId::M4a),
    ("song.flac", "-c:a flac", FormatId::Flac, FormatId::Flac),
    ("song.wav", "-c:a pcm_s16le", FormatId::Wav, FormatId::Wav),
    ("song.ogg", "-c:a libvorbis", FormatId::Ogg, FormatId::Ogg),
    ("flac.oga", "-c:a flac", FormatId::Ogg, FormatId::Ogg),
    ("song.opus", "-c:a libopus", FormatId::Opus, FormatId::Opus),
    (
        "song.aiff",
        "-c:a pcm_s16be -write_id3v2 1",
        FormatId::Aiff,
        FormatId::Aiff,
    ),
    (
        "song.aifc",
        "-c:a pcm_s16le -write_id3v2 1 -f aiff",
        FormatId::Aiff,
        FormatId::Aiff,
    ),
    ("song.wma", "-c:a wmav2", FormatId::Mka, FormatId::M4a),
    ("song.ac3", "-c:a ac3", FormatId::Mka, FormatId::Mka),
    (
        "song.dts",
        "-c:a dca -strict experimental",
        FormatId::Mka,
        FormatId::M4a,
    ),
    (
        "song.amr",
        "-c:a libopencore_amrnb -ar 8000 -ac 1",
        FormatId::Mka,
        FormatId::M4a,
    ),
    ("song.mka", "-c:a libopus", FormatId::Mka, FormatId::Mka),
];

/// A sound that goes up all the time, so that each moment is different, with tags. The ones that have a cover have two
/// streams, and in an Ogg it goes by the way of Leview.
fn song(folder: &Folder, name: &str, how: &str) -> PathBuf {
    let path = folder.path(name);
    let sound =
        "aevalsrc=0.4*sin(6.2832*(200*t+80*t*t))|0.4*sin(6.2832*(300*t+70*t*t)):s=44100:d=12";
    let sound = if how.contains("libopus") {
        sound.replace("44100", "48000")
    } else {
        sound.to_owned()
    };
    let mut arguments = vec!["-f", "lavfi", "-i", &sound];
    let cover = cover_file(folder);
    let has_cover = ["mp3", "m4a", "flac", "aiff", "aifc"]
        .iter()
        .any(|extension| name.ends_with(extension));
    if has_cover {
        arguments.extend(["-i", text(&cover), "-map", "0:a", "-map", "1:v"]);
        arguments.extend(["-c:v", "copy", "-disposition:v", "attached_pic"]);
        arguments.extend(["-metadata:s:v", "comment=Cover (front)"]);
    }
    let tags = TAGS.map(|(name, value)| format!("{name}={value}"));
    for tag in &tags {
        arguments.extend(["-metadata", tag]);
    }
    arguments.extend(how.split(' '));
    arguments.push(text(&path));
    run(&arguments);
    if !name.ends_with(".ogg") && !name.ends_with(".opus") {
        return path;
    }
    // The program of the test takes no more than a line.
    let cover = Cover {
        index: 1,
        mime: "image/jpeg",
        of: leview_core::export_plan::FRONT,
        size: [500, 500],
        description: "Tapa".to_owned(),
    };
    let cover_path = cover_file(folder);
    let texts = folder.path("cover.txt");
    fs::write(&texts, tags_of(&cover, &fs::read(&cover_path).unwrap())).unwrap();
    let with = folder.path(&format!("with {name}"));
    run(&[
        "-i",
        text(&path),
        "-f",
        "ffmetadata",
        "-i",
        text(&texts),
        "-map",
        "0:a",
        "-map_metadata",
        "1",
        "-c",
        "copy",
        text(&with),
    ]);
    with
}

/// The picture of all of them.
fn cover_file(folder: &Folder) -> PathBuf {
    let path = folder.path("cover.jpg");
    if !path.exists() {
        let picture = target().join("fixtures/image/sample.png");
        run(&["-i", text(&picture), text(&path)]);
    }
    path
}

/// What is heard, in one channel.
fn heard(path: &Path) -> Vec<f32> {
    let bytes = run(&[
        "-i",
        text(path),
        "-map",
        "0:a:0",
        "-ac",
        "1",
        "-ar",
        "8000",
        "-f",
        "f32le",
        "pipe:1",
    ]);
    let samples = bytes.as_chunks::<4>().0.iter();
    samples.map(|bytes| f32::from_le_bytes(*bytes)).collect()
}

/// Where a piece of what is heard is in the whole, in samples, near a place.
fn place(all: &[f32], piece: &[f32], near: usize) -> usize {
    let norm = |of: &[f32]| of.iter().map(|one| one * one).sum::<f32>().sqrt().max(1e-6);
    let from = near.saturating_sub(1_200);
    let to = (near + 1_200).min(all.len() - piece.len());
    let size = norm(piece);
    let alike = |at: &usize| {
        let there = &all[*at..*at + piece.len()];
        let product: f32 = there
            .iter()
            .zip(piece)
            .map(|(one, other)| one * other)
            .sum();
        product / norm(there) / size
    };
    let best = (from..to).max_by(|one, other| alike(one).total_cmp(&alike(other)));
    let best = best.unwrap();
    let how = alike(&best);
    assert!(
        how > 0.8,
        "it is another sound: {how} at {best}, near {near}"
    );
    best
}

/// How much later than what is heard in it a file says that it is, in seconds: some decoders give nothing at the beginning.
fn delay(path: &Path) -> f64 {
    let output = Command::new(tool(PROBE))
        .args([
            "-v",
            "error",
            "-select_streams",
            "a:0",
            "-read_intervals",
            "%0.5",
        ])
        .args(["-show_entries", "format=start_time:frame=pts_time"])
        .args(["-print_format", "json"])
        .arg(path)
        .output()
        .unwrap();
    let said: Value = serde_json::from_slice(&output.stdout).unwrap();
    let number = |of: &Value| of.as_str().and_then(|text| text.parse::<f64>().ok());
    let first = number(&said["frames"][0]["pts_time"]).unwrap_or_default();
    first - number(&said["format"]["start_time"]).unwrap_or_default()
}

/// The moments of the original, in seconds, between which what is saved is.
fn range(original: &(Vec<f32>, f64), saved: &Path, start_us: u64) -> [f64; 2] {
    let (original, delay) = original;
    let saved = heard(saved);
    // Not the first moments, in which some codecs still have nothing.
    let skipped = 1_600;
    let near = ((start_us as f64 / 1e6 - delay) * RATE) as usize + skipped;
    let at = place(original, &saved[skipped..skipped + 4_000], near);
    let start = at as f64 - skipped as f64;
    // The end by itself, because something could be missing in the middle.
    let last = saved.len() - 6_000;
    let near = (start as usize) + last;
    let end = place(original, &saved[last..last + 4_000], near) + saved.len() - last;
    [start / RATE + delay, end as f64 / RATE + delay]
}

/// The bytes of the only cover, and what it is of.
fn cover_in(path: &Path) -> (String, Value) {
    let said = said(path);
    let streams = said["streams"].as_array().unwrap().iter();
    let mut covers = streams.filter(|stream| stream["disposition"]["attached_pic"] == 1);
    let cover = covers
        .next()
        .unwrap_or_else(|| panic!("{}: no cover", path.display()));
    assert!(covers.next().is_none());
    let of = cover["tags"]["comment"].clone();
    (streams_of(path, &format!("0:{}", cover["index"])), of)
}

/// A tag of the file or of its sound.
fn tag(said: &Value, name: &str) -> Option<String> {
    let of = |tags: &Value| {
        let mut tags = tags.as_object()?.iter();
        let (_, value) = tags.find(|(tag, _)| tag.eq_ignore_ascii_case(name))?;
        value.as_str().map(str::to_owned)
    };
    of(&said["format"]["tags"]).or_else(|| of(&said["streams"][0]["tags"]))
}

/// FR-37/AC-1, P18/AC-1 and P18/AC-3.
#[test]
fn both_cuts_have_the_range_the_tags_and_the_cover_in_every_format() {
    let folder = Folder::new();
    for (name, how, quick, exact) in EACH {
        let file = song(&folder, name, how);
        let before = fs::read(&file).unwrap();
        let original = (heard(&file), delay(&file));
        for (way, format) in [(Cut::Quick, quick), (Cut::Exact, exact)] {
            let edit = cut(way, [3_217, 8_754]);
            let (path, plan) = save(&folder, &file, &edit);
            let said_of = format!("{name} {way:?}");
            assert_eq!(plan.format, format, "{said_of}");
            let [start, end] = range(&original, &path, plan.start_us);
            // What is said of the start is true.
            let told = plan.start_us as f64 / 1e6;
            // This one is silent at the beginning.
            let silent = if name == "song.wma" { 0.1 } else { 0.03 };
            let far = (start - told).abs();
            assert!(far < silent, "{said_of}: {start} for {told}");
            assert!((3.115..3.222).contains(&start), "{said_of}: from {start}");
            assert!((8.715..8.86).contains(&end), "{said_of}: to {end}");
            if way == Cut::Exact {
                assert!((start - 3.217).abs() < 0.005, "{said_of}: from {start}");
                assert!((end - 8.754).abs() < 0.03, "{said_of}: to {end}");
            }
            let is_early = |notice: &Notice| matches!(notice, Notice::StartsEarlier { .. });
            let is_said = plan.notices.iter().any(is_early);
            assert_eq!(is_said, 3.217 - told >= 0.1, "{said_of}");
            assert!(!is_said || name == "song.wma", "{said_of}");

            let extension = name.rsplit('.').next().unwrap();
            let is_same = !["aac", "wma", "ac3", "dts", "amr", "mka"].contains(&extension);
            let moved = is_same.then_some(()).ok_or(NoReplacement::OtherFormat);
            assert_eq!(plan.replacement, moved, "{said_of}");
            let is_moved =
                |notice: &Notice| matches!(notice, Notice::OtherFormat { to, .. } if *to == format);
            // This one is copied to its own format, although it never takes the place of the original.
            let is_mka = extension == "mka";
            let is_said = plan.notices.iter().any(is_moved);
            assert_eq!(is_said, !is_same && !is_mka, "{said_of}");
            let is_only_copy = plan.notices.contains(&Notice::OnlyCopy);
            assert_eq!(is_only_copy, is_mka, "{said_of}");

            // What it had is there. Three of them have no tags at all.
            let (original_said, saved_said) = (said(&file), said(&path));
            for (tag_name, value) in TAGS {
                let had = tag(&original_said, tag_name);
                assert_eq!(tag(&saved_said, tag_name), had, "{said_of}: {tag_name}");
                if !["aac", "ac3", "dts", "amr"].contains(&extension) {
                    assert_eq!(had.as_deref(), Some(value), "{said_of}: {tag_name}");
                }
            }
            if ["mp3", "m4a", "flac", "aiff", "aifc", "ogg", "opus"].contains(&extension) {
                assert_eq!(cover_in(&path), cover_in(&file), "{said_of}");
            }
            let facts = crate::probe(&tool(PROBE), &path, || false).unwrap();
            assert_eq!(facts.container, Some(format), "{said_of}");
            // What a player says that it lasts.
            let length = facts.duration_ms.unwrap() as f64 / 1e3;
            assert!((length - (end - start)).abs() < 0.06, "{said_of}: {length}");
        }
        assert!(fs::read(&file).unwrap() == before, "{name} has changed");
    }
}

/// The samples of a song, with all their bits.
fn samples(path: &Path) -> Vec<[u8; 4]> {
    let bytes = run(&["-i", text(path), "-map", "0:a:0", "-f", "s32le", "pipe:1"]);
    bytes.as_chunks().0.to_vec()
}

/// P18/AC-2, and the same in the others that lose nothing.
#[test]
fn an_exact_cut_of_a_song_that_loses_nothing_has_the_same_samples() {
    let folder = Folder::new();
    for (name, how) in [
        ("16.flac", "-c:a flac"),
        ("24.flac", "-c:a flac -sample_fmt s32 -ar 96000"),
        (
            "32.flac",
            "-c:a flac -sample_fmt s32 -bits_per_raw_sample 32 -strict experimental",
        ),
        ("16.wav", "-c:a pcm_s16le"),
        ("24.wav", "-c:a pcm_s24le"),
        ("float.wav", "-c:a pcm_f32le"),
        ("16.aiff", "-c:a pcm_s16be"),
        ("alac.m4a", "-c:a alac -sample_fmt s32p -f ipod"),
        ("flac.oga", "-c:a flac"),
    ] {
        let file = song(&folder, name, how);
        let all = samples(&file);
        let rate = said(&file)["streams"][0]["sample_rate"]
            .as_str()
            .unwrap()
            .to_owned();
        let rate: f64 = rate.parse().unwrap();
        for way in [Cut::Quick, Cut::Exact] {
            // This one is a copy, from where one of its packets starts.
            if way == Cut::Quick && name == "alac.m4a" {
                continue;
            }
            let (path, plan) = save(&folder, &file, &cut(way, [3_217, 8_754]));
            assert_eq!(plan.replacement, Ok(()), "{name}");
            let saved = samples(&path);
            let at = [3.217, 8.754].map(|second| (second * rate).round() as usize * 2);
            let wanted = at[1] - at[0];
            assert!(saved.len().abs_diff(wanted) <= 4, "{name}: {}", saved.len());
            // The point is between two samples.
            let is_there = |start: &usize| all[*start..].starts_with(&saved);
            let found = (at[0] - 4..=at[0] + 4).step_by(2).find(is_there);
            assert!(found.is_some(), "{name} {way:?}: they are others");
            let kind = |path: &Path| {
                let stream = &said(path)["streams"][0];
                let of = |name: &str| stream[name].clone();
                [
                    of("codec_name"),
                    of("sample_rate"),
                    of("channels"),
                    of("bits_per_raw_sample"),
                ]
            };
            assert_eq!(kind(&path), kind(&file), "{name}");
        }
    }
}

/// Without a start or without an end, and all of it.
#[test]
fn a_song_can_keep_its_beginning_or_its_end() {
    let folder = Folder::new();
    for (name, how) in [
        ("song.mp3", "-c:a libmp3lame"),
        ("song.m4a", "-c:a aac -f ipod"),
        ("song.flac", "-c:a flac"),
        ("song.ogg", "-c:a libvorbis"),
        ("song.opus", "-c:a libopus"),
    ] {
        let file = song(&folder, name, how);
        let original = (heard(&file), delay(&file));
        for way in [Cut::Quick, Cut::Exact] {
            for [from, to] in [[0, 4_000], [7_000, LENGTH]] {
                let (path, plan) = save(&folder, &file, &cut(way, [from, to]));
                let [start, end] = range(&original, &path, plan.start_us);
                let [from, to] = [from, to].map(|ms| ms as f64 / 1e3);
                assert!(
                    (from - 0.1..from + 0.005).contains(&start),
                    "{name} {way:?} from {from}: {start}"
                );
                assert!(
                    (to - 0.03..to + 0.1).contains(&end),
                    "{name} {way:?} to {to}: {end}"
                );
                assert_eq!(cover_in(&path), cover_in(&file), "{name}");
            }
        }
    }
}

/// The samples of the fixtures, which are how other programs write them. The one of APE has no other here.
#[test]
fn every_song_of_the_samples_can_be_cut() {
    let folder = Folder::new();
    let audio = target().join("fixtures/audio");
    let mut count = 0;
    for entry in fs::read_dir(&audio).unwrap() {
        let file = entry.unwrap().path();
        if !file.is_file() {
            continue;
        }
        let name = file.file_name().unwrap().to_str().unwrap().to_owned();
        let known = crate::probe(&tool(PROBE), &file, || false).unwrap();
        for way in [Cut::Quick, Cut::Exact] {
            let mut edit = VideoEdit::new(3_000);
            edit.set_start(1_000);
            edit.set_end(2_500);
            edit.cut = way;
            let (path, plan) = save(&folder, &file, &edit);
            let facts = crate::probe(&tool(PROBE), &path, || false).unwrap();
            assert_eq!(facts.container, Some(plan.format), "{name}");
            let length = facts.duration_ms.unwrap() as f64 / 1e3;
            let expected = 2.5 - plan.start_us as f64 / 1e6;
            assert!((length - expected).abs() < 0.08, "{name} {way:?}: {length}");
            let tags = |of: &leview_core::facts::MediaFacts| {
                (
                    of.song.title.clone(),
                    of.song.artist.clone(),
                    of.song.album.clone(),
                )
            };
            assert_eq!(tags(&facts), tags(&known), "{name} {way:?}");
        }
        count += 1;
    }
    assert!(count > 20, "{count}");
}

/// FR-37/AC-2.
#[test]
fn a_song_that_is_cancelled_or_cannot_be_read_is_not_saved() {
    let folder = Folder::new();
    for (name, how) in [
        ("song.opus", "-c:a libopus"),
        ("song.flac", "-c:a flac"),
        ("song.mp3", "-c:a libmp3lame"),
    ] {
        let file = song(&folder, name, how);
        let (_, plan) = plan(&file, &cut(Cut::Exact, [1_000, 11_000]));
        let output = File::create(folder.path("out")).unwrap();
        let save = |is_cancelled: &dyn Fn() -> bool| {
            export(&tool(EXPORTER), &file, &plan, &output, is_cancelled, |_| {})
        };
        assert_eq!(save(&|| true), Ok(false), "{name}");
        // Its sound cannot be read from there on.
        let held = File::open(&file).unwrap();
        let length = held.metadata().unwrap().len();
        hold(&held, length * 85 / 100, 5_000).unwrap();
        let kind = save(&|| false).map_err(|error| error.kind);
        assert_eq!(kind, Err(ErrorKind::Damaged), "{name}");
        // Nor its cover.
        drop(held);
        fs::write(&file, "nothing that is a song").unwrap();
        assert!(save(&|| false).is_err(), "{name}");
    }
}

/// FR-37/AC-2, in the middle.
#[test]
fn a_long_song_says_how_much_is_done_and_stops() {
    let folder = Folder::new();
    let file = folder.path("long.flac");
    let sound = "sine=frequency=440:sample_rate=96000:duration=1800";
    run(&["-f", "lavfi", "-i", sound, "-c:a", "flac", text(&file)]);
    let mut edit = VideoEdit::new(1_800_000);
    edit.set_start(1_000);
    edit.cut = Cut::Exact;
    let (_, plan) = plan(&file, &edit);
    let output = File::create(folder.path("out")).unwrap();
    let percent = AtomicU32::new(0);
    let result = export(
        &tool(EXPORTER),
        &file,
        &plan,
        &output,
        || percent.load(Ordering::Relaxed) >= 5,
        |now| {
            let before = percent.swap(now.into(), Ordering::Relaxed);
            assert!(before <= now.into() && now < 100);
        },
    );
    assert_eq!(result, Ok(false));
    assert!(percent.into_inner() < 95, "it did not wait until the end");
    drop(output);
    fs::remove_file(folder.path("out")).unwrap();
}

/// A cover does not fit in the line of a program, nor in a pipe.
#[test]
fn a_large_cover_of_an_ogg_is_the_same() {
    let folder = Folder::new();
    let noise = folder.path("noise.png");
    let picture = "nullsrc=s=1500x1500:d=1,format=rgb24,noise=alls=100";
    run(&["-f", "lavfi", "-i", picture, "-frames:v", "1", text(&noise)]);
    let bytes = fs::read(&noise).unwrap();
    assert!(bytes.len() > 3_000_000);
    let plain = song(&folder, "song.ogg", "-c:a libvorbis");
    let cover = Cover {
        index: 1,
        mime: "image/png",
        of: 4,
        size: [1500, 1500],
        description: String::new(),
    };
    let texts = folder.path("large.txt");
    fs::write(&texts, tags_of(&cover, &bytes)).unwrap();
    let file = folder.path("large.ogg");
    let input = ["-i", text(&plain), "-f", "ffmetadata", "-i", text(&texts)];
    let output = ["-map", "0:a", "-map_metadata", "1", "-c", "copy"];
    run(&[&input[..], &output, &[text(&file)]].concat());
    let (path, plan) = save(&folder, &file, &cut(Cut::Quick, [2_000, 9_000]));
    assert_eq!(plan.replacement, Ok(()));
    let (saved, of) = cover_in(&path);
    assert_eq!(
        (saved, &of),
        (cover_in(&file).0, &Value::from("Cover (back)"))
    );
    assert_eq!(cover_in(&path).0, streams_of(&noise, "0:v"));
}

#[test]
fn the_text_of_a_cover_is_that_of_a_flac() {
    let text = |bytes: &[u8]| {
        let mut text = Vec::new();
        base64(bytes, &mut text);
        String::from_utf8(text).unwrap()
    };
    for (bytes, expected) in [
        ("", ""),
        ("f", "Zg\\=\\="),
        ("fo", "Zm8\\="),
        ("foo", "Zm9v"),
        ("foobar", "Zm9vYmFy"),
        ("\u{FF}\u{FE}?>", "w7/Dvj8+"),
    ] {
        assert_eq!(text(bytes.as_bytes()), expected);
    }
}

/// Those of a book, which are also a track of text.
#[test]
fn the_chapters_of_a_book_move_with_it() {
    let folder = Folder::new();
    let plain = song(&folder, "plain.m4a", "-c:a aac -f ipod");
    let texts = folder.path("chapters.txt");
    let mut lines = ";FFMETADATA1\n".to_owned();
    for (start, end, title) in [(0, 6, "Uno"), (6, 12, "Dos")] {
        lines.push_str(&format!(
            "[CHAPTER]\nTIMEBASE=1/1\nSTART={start}\nEND={end}\ntitle={title}\n"
        ));
    }
    fs::write(&texts, lines).unwrap();
    let book = folder.path("book.m4b");
    let input = ["-i", text(&plain), "-f", "ffmetadata", "-i", text(&texts)];
    let output = ["-map", "0", "-map_chapters", "1", "-c", "copy"];
    let last = ["-disposition:v", "attached_pic", "-f", "ipod", text(&book)];
    run(&[&input[..], &output, &last].concat());
    for way in [Cut::Quick, Cut::Exact] {
        let (path, plan) = save(&folder, &book, &cut(way, [4_000, 10_000]));
        assert_eq!(plan.replacement, Ok(()), "{:?}", plan.notices);
        assert_eq!(plan.extension, "m4b");
        let said = said(&path);
        let chapters = said["chapters"].as_array().unwrap();
        assert_eq!(chapters.len(), 2, "{way:?}");
        assert_eq!(chapters[1]["tags"]["title"], "Dos");
        let start = chapters[1]["start_time"].as_str().unwrap();
        let expected = 6.0 - plan.start_us as f64 / 1e6;
        assert!((start.parse::<f64>().unwrap() - expected).abs() < 0.05);
        assert_eq!(cover_in(&path), cover_in(&book));
    }
}
