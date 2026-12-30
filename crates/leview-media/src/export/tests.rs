//! With the real FFmpeg and the files of `cargo xtask fixtures`, in folders of their own.

use std::fs;
use std::path::PathBuf;
use std::process::Command;
use std::sync::atomic::{AtomicU32, Ordering};

use leview_core::export_plan::{Action, Contents, Cut, StreamKind, VideoEdit, plan_export};
use leview_core::formats::FormatId;
use leview_win::file::hold;
use serde_json::Value;

use super::*;
use crate::probe::{PROBE, contents, key_before};

mod songs;

const RATE: f64 = 25.0;
/// The number of a picture is written in squares of this side.
const SIDE: usize = 24;
const BITS: usize = 11;
const WIDTH: usize = 320;
const HEIGHT: usize = 180;

fn target() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target")
}

fn tool(name: &str) -> PathBuf {
    target().join("debug").join(name)
}

fn sample(name: &str) -> PathBuf {
    let path = target().join("fixtures/video").join(name);
    assert!(path.exists(), "{name}: run `cargo xtask fixtures`");
    path
}

/// A folder that goes away with everything in it.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        static COUNT: AtomicU32 = AtomicU32::new(0);
        let number = COUNT.fetch_add(1, Ordering::Relaxed);
        let name = format!("leview-export-{}-{number}", std::process::id());
        let path = std::env::temp_dir().join(name);
        fs::create_dir_all(&path).unwrap();
        Self(path)
    }

    fn path(&self, name: &str) -> PathBuf {
        self.0.join(name)
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn run(arguments: &[&str]) -> Vec<u8> {
    let output = Command::new(tool(EXPORTER))
        .args(["-nostdin", "-v", "error", "-y"])
        .args(arguments)
        .output()
        .unwrap();
    let errors = String::from_utf8_lossy(&output.stderr);
    assert!(output.status.success(), "{errors}");
    output.stdout
}

fn text(path: &Path) -> &str {
    path.to_str().unwrap()
}

/// The number that each picture has.
fn numbers(path: &Path) -> Vec<u32> {
    let bytes = run(&[
        "-i",
        text(path),
        "-map",
        "0:v:0",
        "-fps_mode",
        "passthrough",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "gray",
        "pipe:1",
    ]);
    bytes
        .as_chunks::<{ WIDTH * HEIGHT }>()
        .0
        .iter()
        .map(|picture| {
            (0..BITS)
                .filter(|bit| picture[SIDE / 2 * WIDTH + bit * SIDE + SIDE / 2] > 128)
                .map(|bit| 1 << bit)
                .sum()
        })
        .collect()
}

/// When each picture is seen.
fn times(path: &Path) -> Vec<f64> {
    let output = Command::new(tool(PROBE))
        .args(["-v", "error", "-select_streams", "v:0"])
        .args(["-show_entries", "frame=pts_time"])
        .args(["-print_format", "csv=print_section=0"])
        .arg(path)
        .output()
        .unwrap();
    let text = String::from_utf8(output.stdout).unwrap();
    let mut last = 0.0;
    let lines = text.lines().map(|line| {
        // One that does not say it goes after the one before.
        let time = line.trim_end_matches(',').parse();
        last = time.unwrap_or(last + 1.0 / RATE);
        last
    });
    lines.collect()
}

/// What `ffprobe` says of everything.
fn said(path: &Path) -> Value {
    let output = Command::new(tool(PROBE))
        .args(["-v", "error", "-print_format", "json", "-show_format"])
        .args(["-show_streams", "-show_chapters"])
        .arg(path)
        .output()
        .unwrap();
    serde_json::from_slice(&output.stdout).unwrap()
}

fn is_of(stream: &Value, kind: &str) -> bool {
    stream["codec_type"] == kind
}

fn plan(file: &Path, edit: &VideoEdit) -> (Contents, ExportPlan) {
    let contents = contents(&tool(PROBE), file, || false).unwrap();
    let key = if edit.start_ms() > 0 {
        let at = edit.start_ms() * 1000;
        key_before(&tool(PROBE), file, &contents, at, || false).unwrap()
    } else {
        0
    };
    let plan = plan_export(&contents, edit, key).unwrap();
    (contents, plan)
}

/// Saves a file with what was done to it, in a folder.
fn save(folder: &Folder, file: &Path, edit: &VideoEdit) -> (PathBuf, ExportPlan) {
    let (_, plan) = plan(file, edit);
    let path = folder.path(&format!("out {:?}.{}", edit.cut, plan.extension));
    let output = File::create(&path).unwrap();
    let result = export(&tool(EXPORTER), file, &plan, &output, || false, |_| {});
    assert_eq!(result, Ok(true), "{}", file.display());
    (path, plan)
}

const LENGTH: u64 = 60_000;

fn cut(cut: Cut, [start, end]: [u64; 2]) -> VideoEdit {
    let mut edit = VideoEdit::new(LENGTH);
    edit.set_start(start);
    edit.set_end(end);
    edit.cut = cut;
    edit
}

/// The same tracks in other containers, as FFmpeg writes them.
fn in_each_container(folder: &Folder) -> Vec<PathBuf> {
    let film = sample("keyframes-10s.mp4");
    let mut all = vec![film.clone(), sample("keyframes-10s.flv")];
    let old = "-c:v mpeg4 -q:v 4 -g 250 -keyint_min 250 -sc_threshold 1000000000 -c:a";
    for (name, how) in [
        ("film.mov", "-c copy".to_owned()),
        ("film.3gp", "-c copy".to_owned()),
        ("film.mkv", "-c copy".to_owned()),
        ("film.ts", "-c copy".to_owned()),
        ("film.m2ts", "-c copy".to_owned()),
        ("film.avi", format!("{old} libmp3lame")),
        (
            "film.webm",
            "-c:v libvpx-vp9 -deadline realtime -cpu-used 8 -b:v 1M -g 250 -c:a libopus".to_owned(),
        ),
        (
            "film.mpg",
            "-c:v mpeg2video -q:v 4 -g 250 -sc_threshold 1000000000 -c:a mp2".to_owned(),
        ),
        (
            "film.wmv",
            "-c:v wmv2 -q:v 4 -g 250 -sc_threshold 1000000000 -c:a wmav2".to_owned(),
        ),
    ] {
        let path = folder.path(name);
        let mut arguments = vec!["-i", text(&film)];
        arguments.extend(how.split(' '));
        arguments.push(text(&path));
        run(&arguments);
        all.push(path);
    }
    all
}

/// FR-29/AC-2 and AC-3: the first and the last picture of what is saved.
#[test]
fn both_cuts_have_the_pictures_that_were_said_in_every_container() {
    let folder = Folder::new();
    let range = [12_340, 25_000];
    for film in in_each_container(&folder) {
        let name = film.file_name().unwrap().to_str().unwrap();
        // Compressing it again may have changed the squares of a picture, but not their numbers.
        let all = numbers(&film);
        let times = times(&film);
        assert_eq!(all.len(), times.len(), "{name}");
        // The numbers of the first and the last picture of the range.
        let origin = said(&film)["format"]["start_time"]
            .as_str()
            .unwrap()
            .to_owned();
        let origin: f64 = origin.parse().unwrap();
        let is_in = |time: f64| (12.339..24.999).contains(&(time - origin));
        let mut inside = times.iter().zip(&all).filter(|(time, _)| is_in(**time));
        let [first, last] =
            [inside.next(), inside.next_back()].map(|found| f64::from(*found.unwrap().1));

        let (quick, plan) = save(&folder, &film, &cut(Cut::Quick, range));
        let start = plan.start_us as f64 / 1e6;
        assert!((start - 10.0).abs() < 0.1, "{name}: {start}");
        let saved = numbers(&quick);
        let is_first = |time: &f64| (time - origin - start).abs() < 0.001;
        let place = times.iter().position(is_first).unwrap();
        assert_eq!(saved[0], all[place], "{name}: it starts where it was said");
        let end = f64::from(*saved.last().unwrap());
        // All of the range, and not much more.
        assert!(end >= last && end < last + 5.0, "{name}: {end}");
        assert!(saved.is_sorted(), "{name}: {saved:?}");
        let codec = |path: &Path| said(path)["streams"][0]["codec_name"].clone();
        assert_eq!(codec(&quick), codec(&film), "{name}");

        let (exact, plan) = save(&folder, &film, &cut(Cut::Exact, range));
        assert_eq!(plan.start_us, 12_340_000);
        let saved = numbers(&exact);
        let [start, end] = [saved[0], *saved.last().unwrap()].map(f64::from);
        assert!((start - first).abs() <= 1.0, "{name}: {start}");
        assert!((end - last).abs() <= 1.0, "{name}: {end}");
        let length = said(&exact)["format"]["duration"]
            .as_str()
            .unwrap()
            .to_owned();
        let length: f64 = length.parse().unwrap();
        assert!((length - 12.66).abs() < 0.15, "{name}: {length}");
    }
}

/// FR-29/AC-5.
#[test]
fn every_track_that_was_promised_is_there() {
    let folder = Folder::new();
    let film = sample("several-tracks.mkv");
    for way in [Cut::Quick, Cut::Exact] {
        let (path, plan) = save(&folder, &film, &cut(way, [12_340, 45_000]));
        let kinds = plan.notices.iter().find_map(|notice| match notice {
            leview_core::export_plan::Notice::Lost(lost) => {
                Some(lost.iter().map(|lost| lost.kind).collect::<Vec<_>>())
            }
            _ => None,
        });
        assert_eq!(kinds, Some(vec![StreamKind::Cover]));
        let said = said(&path);
        let streams = said["streams"].as_array().unwrap();
        let of = |stream: &Value| {
            let tag = |name: &str| stream["tags"][name].as_str().unwrap_or_default().to_owned();
            let mark = |name: &str| stream["disposition"][name] == 1;
            let codec = stream["codec_name"].as_str().unwrap().to_owned();
            (codec, tag("language"), tag("title"), mark("forced"))
        };
        let expected = [
            ("h264", "", "", false),
            ("aac", "eng", "", false),
            ("ac3", "spa", "Comentarios", false),
            ("subrip", "eng", "", false),
            ("subrip", "eng", "Forced", true),
        ];
        let expected = expected.map(|(codec, language, title, is_forced)| {
            (
                codec.to_owned(),
                language.to_owned(),
                title.to_owned(),
                is_forced,
            )
        });
        assert_eq!(streams.iter().map(of).collect::<Vec<_>>(), expected);
        let chapters = said["chapters"].as_array().unwrap();
        assert_eq!(chapters.len(), 2);
        let start = 30.0 - plan.start_us as f64 / 1e6;
        let of_second = chapters[1]["start_time"]
            .as_str()
            .unwrap()
            .parse::<f64>()
            .unwrap();
        assert!((of_second - start).abs() < 0.05, "{of_second}");
        // The words are where they were: these start at the second 20 of the original.
        let words = run(&["-i", text(&path), "-map", "0:s:0", "-f", "srt", "pipe:1"]);
        let words = String::from_utf8(words).unwrap();
        let second = if way == Cut::Quick { "10," } else { "07,66" };
        assert!(words.contains(&format!("00:00:{second}")), "{words}");
    }
}

/// Decision 0016: the player has no decoder for teletext, but a cut only copies it.
#[test]
fn a_cut_keeps_the_teletext_of_television() {
    let folder = Folder::new();
    let film = target().join("fixtures/tracks/teletext.ts");
    let pages = |path: &Path| {
        let output = Command::new(tool(PROBE))
            .args(["-v", "error", "-select_streams", "s:0"])
            .args(["-show_entries", "packet=data_hash", "-show_data_hash"])
            .args(["md5", "-print_format", "csv=print_section=0"])
            .arg(path)
            .output()
            .unwrap();
        let text = String::from_utf8(output.stdout).unwrap();
        text.lines().map(str::to_owned).collect::<Vec<_>>()
    };
    let all = pages(&film);
    assert_eq!(all.len(), 20);
    for way in [Cut::Quick, Cut::Exact] {
        let mut edit = VideoEdit::new(20_000);
        edit.set_start(5_200);
        edit.set_end(12_000);
        edit.cut = way;
        let (path, plan) = save(&folder, &film, &edit);
        assert_eq!(plan.extension, "ts");
        let said = said(&path);
        let streams = said["streams"].as_array().unwrap();
        let of = |stream: &Value| {
            let text = |value: &Value| value.as_str().unwrap_or_default().to_owned();
            (
                text(&stream["codec_name"]),
                text(&stream["tags"]["language"]),
            )
        };
        let expected = [
            ("h264", ""),
            ("aac", "eng"),
            ("dvb_teletext", "eng"),
            ("dvb_subtitle", "spa"),
        ];
        let expected = expected.map(|(codec, language)| (codec.to_owned(), language.to_owned()));
        assert_eq!(streams.iter().map(of).collect::<Vec<_>>(), expected);
        // The pages are the same bytes, one each second.
        let kept = pages(&path);
        assert!((6..=8).contains(&kept.len()), "{way:?}: {}", kept.len());
        assert!(all.windows(kept.len()).any(|some| some == kept), "{way:?}");
    }
}

/// The bytes of a track, without what the container says of it.
fn streams_of(path: &Path, map: &str) -> String {
    let hash = run(&[
        "-i",
        text(path),
        "-map",
        map,
        "-c",
        "copy",
        "-f",
        "streamhash",
        "pipe:1",
    ]);
    let hash = String::from_utf8(hash).unwrap();
    let lines = hash.lines().filter(|line| !line.starts_with('#'));
    lines
        .map(|line| line.split(", S=").next().unwrap())
        .collect()
}

/// FR-30/AC-1 and P17/AC-4: the pictures are the same bytes, and only how they are seen changes.
#[test]
fn a_turn_of_an_mp4_does_not_compress_it() {
    let folder = Folder::new();
    let film = sample("keyframes-10s.mp4");
    let mut edit = VideoEdit::new(LENGTH);
    edit.turn(1);
    let (path, plan) = save(&folder, &film, &edit);
    assert_eq!(plan.replacement, Ok(()));
    for map in ["0:v", "0:a"] {
        assert_eq!(streams_of(&path, map), streams_of(&film, map));
    }
    let turned = contents(&tool(PROBE), &path, || false).unwrap();
    assert_eq!(turned.streams[0].rotation, 90);
    // Once more, from what was saved.
    let another = Folder::new();
    let (again, _) = save(&another, &path, &edit);
    let turned = contents(&tool(PROBE), &again, || false).unwrap();
    assert_eq!(turned.streams[0].rotation.rem_euclid(360), 180);
}

/// The width of a picture as it is seen, and its pixels, a quarter as large on each side.
fn small(path: &Path) -> (usize, Vec<u8>) {
    let bytes = run(&[
        "-i",
        text(path),
        "-map",
        "0:v:0",
        "-frames:v",
        "1",
        "-vf",
        "scale=iw/4:ih/4:flags=area",
        "-f",
        "rawvideo",
        "-pix_fmt",
        "gray",
        "pipe:1",
    ]);
    let video = &said(path)["streams"][0];
    let width = video["width"].as_u64().unwrap() as usize / 4;
    let is_turned = video["side_data_list"][0]["rotation"].as_i64().unwrap_or(0) % 180 != 0;
    let height = video["height"].as_u64().unwrap() as usize / 4;
    (if is_turned { height } else { width }, bytes)
}

/// Turning one of each kind gives the same picture as turning the pixels.
#[test]
fn a_turn_is_seen_the_same_in_every_container() {
    let folder = Folder::new();
    let film = sample("keyframes-10s.mp4");
    let short = folder.path("short.mp4");
    run(&[
        "-ss",
        "13",
        "-i",
        text(&film),
        "-t",
        "1",
        "-preset",
        "veryfast",
        text(&short),
    ]);
    let mkv = folder.path("short.mkv");
    run(&["-i", text(&short), "-c", "copy", text(&mkv)]);
    // Some phones save what their front camera sees as in a mirror.
    let mirrored = folder.path("mirrored.mp4");
    run(&[
        "-display_rotation:v:0",
        "270",
        "-display_hflip:v:0",
        "-i",
        text(&short),
        "-c",
        "copy",
        text(&mirrored),
    ]);
    for (file, is_copy) in [(&short, true), (&mkv, false), (&mirrored, true)] {
        for (turns, filter) in [
            (1, "transpose=clock"),
            (2, "hflip,vflip"),
            (3, "transpose=cclock"),
        ] {
            let mut edit = VideoEdit::new(1_000);
            edit.turn(turns);
            let (path, plan) = save(&folder, file, &edit);
            assert_eq!(plan.tracks[0].1 == Action::Copy, is_copy);
            let pixels = folder.path("pixels.mkv");
            run(&[
                "-i",
                text(file),
                "-vf",
                filter,
                "-c:v",
                "ffv1",
                "-an",
                text(&pixels),
            ]);
            let ((width, saved), (other, expected)) = (small(&path), small(&pixels));
            assert_eq!((width, saved.len()), (other, expected.len()), "{turns}");
            let far: u64 = saved
                .iter()
                .zip(&expected)
                .map(|(one, other)| u64::from(one.abs_diff(*other)))
                .sum();
            let far = far / saved.len() as u64;
            assert!(far < 4, "{} turned {turns}: {far}", file.display());
        }
    }
}

/// FR-30/AC-2.
#[test]
fn without_sound_the_picture_is_the_same() {
    let folder = Folder::new();
    for name in ["keyframes-10s.mp4", "several-tracks.mkv"] {
        let film = sample(name);
        let mut edit = VideoEdit::new(LENGTH);
        edit.mute = true;
        let (path, _) = save(&folder, &film, &edit);
        let said = said(&path);
        let streams = said["streams"].as_array().unwrap();
        assert!(
            !streams.iter().any(|stream| is_of(stream, "audio")),
            "{name}"
        );
        assert_eq!(streams_of(&path, "0:v:0"), streams_of(&film, "0:v:0"));
    }
}

#[test]
fn a_picture_with_more_colours_and_one_without_a_fixed_rate_stay_so() {
    let folder = Folder::new();
    let deep = sample("keyframes-10bit.mp4");
    let mut edit = VideoEdit::new(12_000);
    edit.set_start(5_000);
    edit.set_end(9_000);
    edit.cut = Cut::Exact;
    let (path, _) = save(&folder, &deep, &edit);
    let video = &said(&path)["streams"][0];
    assert_eq!(video["codec_name"], "hevc");
    assert_eq!(video["pix_fmt"], "yuv420p10le");
    assert_eq!(video["color_transfer"], "smpte2084");
    assert_eq!(video["color_primaries"], "bt2020");
    let numbers_of = numbers(&path);
    assert_eq!((numbers_of[0], numbers_of.len()), (125, 100));

    let variable = sample("variable-rate.mp4");
    let mut edit = VideoEdit::new(20_000);
    edit.set_start(1_000);
    edit.set_end(9_000);
    edit.cut = Cut::Exact;
    let (path, _) = save(&folder, &variable, &edit);
    let expected: Vec<_> = times(&variable)
        .into_iter()
        .filter(|time| (0.999..8.999).contains(time))
        .map(|time| time - 1.0)
        .collect();
    let saved = times(&path);
    assert_eq!(saved.len(), expected.len());
    let is_near = |(one, other): (&f64, &f64)| (one - other).abs() < 0.002;
    assert!(saved.iter().zip(&expected).all(is_near), "{saved:?}");
}

/// P17/AC-3: a name is only a name.
#[test]
fn strange_names_are_only_names() {
    let folder = Folder::new();
    for name in [
        "it's & 100% \u{1F3AC} %d.mp4",
        "-i -y.mp4",
        "a, b; c $(calc) `x` ^ (1).mp4",
        "concat=a.mp4",
        "http%3A ''.mp4",
    ] {
        let path = folder.path(name);
        fs::copy(sample("keyframes-10s.mp4"), &path).unwrap();
        let (saved, _) = save(&folder, &path, &cut(Cut::Quick, [12_000, 22_000]));
        assert_eq!(numbers(&saved)[0], 250, "{name}");
        fs::remove_file(path).unwrap();
        fs::remove_file(saved).unwrap();
        let left = fs::read_dir(&folder.0).unwrap().count();
        assert_eq!(left, 0, "nothing else was written");
    }
}

/// P17/AC-5. FFmpeg would read what these name if it was allowed.
#[test]
fn a_list_with_the_name_of_a_video_is_not_read() {
    let folder = Folder::new();
    let inside = folder.path("inside.ts");
    run(&[
        "-i",
        text(&sample("keyframes-10s.mp4")),
        "-c",
        "copy",
        text(&inside),
    ]);
    let lists = [
        format!(
            "#EXTM3U\n#EXT-X-TARGETDURATION:60\n#EXTINF:60,\n{}\n#EXT-X-ENDLIST\n",
            text(&inside)
        ),
        format!(
            "ffconcat version 1.0\nfile '{}'\n",
            text(&inside).replace('\\', "/")
        ),
    ];
    let (_, plan) = plan(&inside, &cut(Cut::Quick, [12_000, 22_000]));
    for (number, list) in lists.iter().enumerate() {
        let path = folder.path(&format!("list {number}.mp4"));
        fs::write(&path, list).unwrap();
        assert!(contents(&tool(PROBE), &path, || false).is_err());
        let output = File::create(folder.path("out.ts")).unwrap();
        let result = export(&tool(EXPORTER), &path, &plan, &output, || false, |_| {});
        assert!(result.is_err());
        assert_eq!(output.metadata().unwrap().len(), 0);
    }
}

#[test]
fn the_reason_of_a_failure_is_known() {
    let folder = Folder::new();
    let film = folder.path("film.mp4");
    fs::copy(sample("keyframes-10s.mp4"), &film).unwrap();
    let (_, plan) = plan(&film, &cut(Cut::Quick, [12_000, 22_000]));
    let output = File::create(folder.path("out.mp4")).unwrap();
    let kind = || {
        let result = export(&tool(EXPORTER), &film, &plan, &output, || false, |_| {});
        result.map_err(|error| error.kind)
    };
    {
        use std::os::windows::fs::OpenOptionsExt;
        let mut options = fs::OpenOptions::new();
        let _held = options.write(true).share_mode(0).open(&film).unwrap();
        assert_eq!(kind(), Err(ErrorKind::InUse));
    }
    fs::write(&film, "nothing that is a video").unwrap();
    assert_eq!(kind(), Err(ErrorKind::Damaged));
    fs::remove_file(&film).unwrap();
    assert_eq!(kind(), Err(ErrorKind::NotFound));
    for (code, expected) in [
        (-28, ErrorKind::DiskFull),
        (-13, ErrorKind::NoPermission),
        (-22, ErrorKind::Internal),
        (1, ErrorKind::Internal),
    ] {
        assert_eq!(reason(code as u32), expected);
    }
}

/// What is missing at the end of a file is not lost without a word.
#[test]
fn a_file_that_has_lost_its_end_is_not_saved_as_whole() {
    let folder = Folder::new();
    let film = sample("truncated.mp4");
    let mut edit = VideoEdit::new(9_000);
    edit.turn(1);
    let (_, plan) = plan(&film, &edit);
    let output = File::create(folder.path("out.mp4")).unwrap();
    let result = export(&tool(EXPORTER), &film, &plan, &output, || false, |_| {});
    assert_eq!(result.unwrap_err().kind, ErrorKind::Damaged);
    // Also if some of its tracks are not in what is saved, because the user does not want them or because the container makes
    // them again.
    let film_of_camera = folder.path("camera.mov");
    run(&[
        "-i",
        text(&sample("keyframes-10s.mp4")),
        "-c",
        "copy",
        "-movflags",
        "+faststart",
        "-timecode",
        "01:00:00:00",
        text(&film_of_camera),
    ]);
    let bytes = fs::read(&film_of_camera).unwrap();
    fs::write(&film_of_camera, &bytes[..bytes.len() / 2]).unwrap();
    let mut mute = VideoEdit::new(9_000);
    mute.mute = true;
    for (film, edit) in [(&film, &mute), (&film_of_camera, &VideoEdit::new(LENGTH))] {
        let (contents, plan) = self::plan(film, edit);
        let is_dropped = |(_, action): &(u32, Action)| *action == Action::Drop;
        assert!(plan.tracks.iter().any(is_dropped), "{contents:?}");
        assert_eq!(plan.replacement, Ok(()));
        let output = File::create(folder.path("out.mov")).unwrap();
        let result = export(&tool(EXPORTER), film, &plan, &output, || false, |_| {});
        assert_eq!(result.unwrap_err().kind, ErrorKind::Damaged, "{film:?}");
    }
    // What there is can be saved.
    edit.set_end(2_000);
    let (path, _) = save(&folder, &film, &edit);
    assert!(path.metadata().unwrap().len() > 0);
}

/// FFmpeg ends as if it had read everything.
#[test]
fn what_cannot_be_read_is_never_left_out_without_a_word() {
    let folder = Folder::new();
    for film in in_each_container(&folder) {
        let name = film.file_name().unwrap().to_str().unwrap();
        let copy = folder.path(&format!("copy-{name}"));
        fs::copy(&film, &copy).unwrap();
        let length = fs::metadata(&copy).unwrap().len();
        let mut edit = VideoEdit::new(LENGTH);
        edit.mute = true;
        let (_, plan) = plan(&copy, &edit);
        let save = || {
            let output = File::create(folder.path("out")).unwrap();
            export(&tool(EXPORTER), &copy, &plan, &output, || false, |_| {})
        };
        assert_eq!(save(), Ok(true), "{name}");
        let held = File::open(&copy).unwrap();
        // It makes the same errors as a disk that fails. Close to the end, it is easy to take what is written for whole.
        hold(&held, length * 96 / 100, 100_000).unwrap();
        let kind = save().map_err(|error| error.kind);
        assert_eq!(kind, Err(ErrorKind::Damaged), "{name}");
    }
}

/// The sound of many videos ends later, or earlier.
#[test]
fn tracks_of_other_lengths_are_not_a_damage() {
    let folder = Folder::new();
    let film = folder.path("late.mkv");
    run(&[
        "-t",
        "20",
        "-i",
        text(&sample("keyframes-10s.mp4")),
        "-i",
        text(&sample("keyframes-10s.mp4")),
        "-map",
        "0:v",
        "-map",
        "1:a",
        "-c",
        "copy",
        text(&film),
    ]);
    let mut mute = VideoEdit::new(LENGTH);
    mute.mute = true;
    for edit in [mute, cut(Cut::Quick, [12_000, 40_000])] {
        let (path, plan) = save(&folder, &film, &edit);
        assert!(plan.picture_us < 21_000_000, "{}", plan.picture_us);
        assert!(path.metadata().unwrap().len() > 0);
    }
}

/// A film whose picture is in another file, with the places of `h264-pcm.mov`.
fn with_picture_in(other: &Path) -> Vec<u8> {
    let mut film = fs::read(sample("h264-pcm.mov")).unwrap();
    let mut path = text(other).replace('\\', "/").into_bytes();
    path.resize(path.len().next_multiple_of(2), 0);
    let mut name = other
        .file_name()
        .unwrap()
        .to_str()
        .unwrap()
        .as_bytes()
        .to_vec();
    let name_length = name.len() as u8;
    name.resize(63, 0);
    // The alias of an old Mac: its volume, its name, how far they are and the whole path.
    let alias = [
        &b"alis"[..],
        &[0; 14],
        &[1, b'V'],
        &[0; 26 + 12],
        &[name_length],
        &name,
        &[0; 16],
        &[0, 1, 0, 1],
        &[0; 16],
        &[0, 2],
        &(path.len() as u16).to_be_bytes(),
        &path,
        &[0xFF, 0xFF, 0, 0],
    ]
    .concat();
    let length =
        |film: &[u8], at: usize| u32::from_be_bytes(film[at..at + 4].try_into().unwrap()) as usize;
    // Every box around the reference grows with it.
    let mut at = 0;
    let mut around = Vec::new();
    for name in [b"moov", b"trak", b"mdia", b"minf", b"dinf", b"dref"] {
        while &film[at + 4..at + 8] != name {
            at += length(&film, at);
        }
        around.push(at);
        at += 8;
    }
    let entry = at + 8;
    let before = length(&film, entry);
    for at in around {
        let grown = (length(&film, at) + alias.len() + 4 - before) as u32;
        film[at..at + 4].copy_from_slice(&grown.to_be_bytes());
    }
    let whole = [&(alias.len() as u32 + 4).to_be_bytes()[..], &alias].concat();
    film.splice(entry..entry + before, whole);
    film
}

/// P17/AC-5. A film can say that its picture is in another file, which the user has not opened.
#[test]
fn a_film_does_not_lead_to_another_file() {
    let folder = Folder::new();
    let (film, other) = (folder.path("film.mov"), folder.path("other.mov"));
    fs::copy(sample("h264-pcm.mov"), &other).unwrap();
    fs::write(&film, with_picture_in(&other)).unwrap();
    // FFmpeg would read it if it was allowed.
    let copy = folder.path("copy.mov");
    // It looks for the folder of the film with these bars.
    let address = text(&film).replace('\\', "/");
    let read = ["-enable_drefs", "1", "-i", &address, "-map", "0:v"];
    run(&[&read[..], &["-c", "copy", text(&copy)]].concat());
    let picture = streams_of(&other, "0:v");
    assert_eq!(streams_of(&copy, "0:v"), picture);

    // Neither of them needs it: nothing changes when it is not there.
    let edit = VideoEdit::new(1_000);
    let ask = || {
        let contents = contents(&tool(PROBE), &film, || false);
        let key = contents
            .as_ref()
            .ok()
            .map(|contents| key_before(&tool(PROBE), &film, contents, 500_000, || false));
        (contents, key)
    };
    let (contents, key) = ask();
    let plan = plan_export(&contents.clone().unwrap(), &edit, 0).unwrap();
    let path = folder.path("out.mov");
    let save = || {
        let output = File::create(&path).unwrap();
        export(&tool(EXPORTER), &film, &plan, &output, || false, |_| {})
    };
    let saved = save();
    let written = self::contents(&tool(PROBE), &path, || false);
    let is_picture = |stream: &leview_core::export_plan::Stream| stream.kind == StreamKind::Video;
    if written.is_ok_and(|written| written.streams.iter().any(is_picture)) {
        assert_ne!(streams_of(&path, "0:v"), picture);
    }
    let bytes = fs::read(&path).unwrap();
    fs::remove_file(&other).unwrap();
    assert_eq!(ask(), (contents, key));
    assert_eq!(save().is_ok(), saved.is_ok());
    assert_eq!(fs::read(&path).unwrap(), bytes);
}

/// FR-29/AC-4.
#[test]
fn it_says_how_much_is_done_and_stops_when_it_is_told() {
    let film = sample("counter-1080p60.mp4");
    let folder = Folder::new();
    let mut edit = VideoEdit::new(30_000);
    edit.set_start(1_000);
    edit.cut = Cut::Exact;
    let (_, plan) = plan(&film, &edit);
    let output = File::create(folder.path("out.mp4")).unwrap();
    let percent = AtomicU32::new(0);
    let result = export(
        &tool(EXPORTER),
        &film,
        &plan,
        &output,
        || percent.load(Ordering::Relaxed) >= 5,
        |now| {
            let before = percent.swap(now.into(), Ordering::Relaxed);
            assert!(before <= now.into() && now < 100);
        },
    );
    assert_eq!(result, Ok(false));
    assert!(percent.into_inner() < 90, "it did not wait until the end");
    // Nobody has the file open any more.
    drop(output);
    fs::remove_file(folder.path("out.mp4")).unwrap();
}

#[test]
fn what_it_writes_is_progress_or_an_error() {
    let is_error = |line| matches!(read(line), Some(Said::Error(_)));
    assert!(matches!(
        read("out_time_us=2500000\r\n"),
        Some(Said::At(2_500_000))
    ));
    assert!(matches!(read("progress=end"), Some(Said::End)));
    for line in [
        "out_time_us=N/A",
        "progress=continue",
        "stream_0_0_q=-1.0",
        "speed= 2x",
        "",
    ] {
        assert!(read(line).is_none(), "{line}");
    }
    assert!(is_error("[mp4 @ 000001] Non-monotonic DTS; a=b"));
    assert!(is_error("Conversion failed!"));
}

#[test]
fn a_cover_and_the_place_of_a_phone_stay_in_an_mp4() {
    let folder = Folder::new();
    let film = folder.path("phone.mp4");
    let card = target().join("fixtures/image/sample.png");
    let date = "creation_time=2026-11-04T18:42:00Z";
    run(&[
        "-i",
        text(&sample("keyframes-10s.mp4")),
        "-i",
        text(&card),
        "-map",
        "0",
        "-map",
        "1",
        "-c",
        "copy",
        "-c:v:1",
        "mjpeg",
        "-pix_fmt:v:1",
        "yuvj420p",
        "-disposition:v:1",
        "attached_pic",
        "-metadata",
        date,
        "-metadata",
        "location=-41.1335-071.3103/",
        text(&film),
    ]);
    for way in [Cut::Quick, Cut::Exact] {
        let (path, plan) = save(&folder, &film, &cut(way, [12_340, 25_000]));
        assert_eq!(plan.replacement, Ok(()), "{:?}", plan.notices);
        let said = said(&path);
        let covers = said["streams"].as_array().unwrap().iter();
        let covers = covers.filter(|stream| stream["disposition"]["attached_pic"] == 1);
        assert_eq!(covers.count(), 1);
        assert_eq!(
            said["format"]["tags"]["creation_time"],
            "2026-11-04T18:42:00.000000Z"
        );
        assert_eq!(said["format"]["tags"]["location"], "-41.1335-071.3103/");
        let numbers = numbers(&path);
        assert_eq!(numbers[0], if way == Cut::Quick { 250 } else { 309 });
    }
    // Those that only phones write.
    let phone = folder.path("phone.mov");
    run(&[
        "-i",
        text(&sample("keyframes-10s.mp4")),
        "-c",
        "copy",
        "-movflags",
        "use_metadata_tags",
        "-metadata",
        date,
        "-metadata",
        "com.apple.quicktime.make=Apple",
        text(&phone),
    ]);
    let (path, _) = save(&folder, &phone, &cut(Cut::Quick, [12_340, 25_000]));
    let tags = said(&path)["format"]["tags"].clone();
    assert_eq!(tags["com.apple.quicktime.make"], "Apple");
    let date = tags["creation_time"].as_str().unwrap();
    assert!(date.starts_with("2026-11-04T18:42:00"), "{date}");
    let facts = crate::probe(&tool(PROBE), &path, || false).unwrap();
    assert!(facts.recording.date.is_some());
    assert_eq!(facts.container, Some(FormatId::Mov));
}
