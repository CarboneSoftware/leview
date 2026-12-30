//! The videos of the tests, made with FFmpeg: every container and codec that Leview promises, and those
//! with something to look at. All show the same card, whose corners have their own colours, and sound.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, ensure};
use windows::Media::MediaProperties::{MediaEncodingProfile, VideoEncodingQuality};
use windows::Media::Transcoding::MediaTranscoder;
use windows::Storage::StorageFile;
use windows::core::HSTRING;

use crate::fetch_native;

const SIZE: [u32; 2] = [640, 360];
/// The long one has hours in its times.
const LONG_SECONDS: u32 = 3900;
/// The one with the time written on it, and the seconds between two of its key pictures.
const FILM_SECONDS: u32 = 5400;
const FILM_KEYS: u32 = 5;
/// The font of what is written on a picture, as FFmpeg takes it.
pub const FONT: &str = r"'C\:/Windows/Fonts/arialbd.ttf'";
/// Of the one with which `bench video` measures.
const SMOOTH_SECONDS: u32 = 62;
pub const SMOOTH_FRAMES: u32 = SMOOTH_SECONDS * 60;

/// Name, and how FFmpeg writes it. The names say what they have.
const VIDEOS: [(&str, &str); 29] = [
    ("h264-aac.mp4", "-c:v libx264 -c:a aac"),
    ("hevc-eac3.mp4", "-c:v libx265 -tag:v hvc1 -c:a eac3"),
    ("mpeg4-mp3.mp4", "-c:v mpeg4 -q:v 3 -c:a libmp3lame"),
    ("h264-alac.m4v", "-c:v libx264 -c:a alac"),
    ("h264-pcm.mov", "-c:v libx264 -c:a pcm_s16le"),
    (
        "prores-pcm.mov",
        "-c:v prores_ks -pix_fmt yuv422p10le -c:a pcm_s24le",
    ),
    (
        "mjpeg-pcm.mov",
        "-c:v mjpeg -q:v 3 -pix_fmt yuvj420p -c:a pcm_s16le",
    ),
    ("h264-flac.mkv", "-c:v libx264 -c:a flac"),
    ("h264-dts.mkv", "-c:v libx264 -c:a dca -strict experimental"),
    (
        "hevc10-opus.mkv",
        "-c:v libx265 -pix_fmt yuv420p10le -c:a libopus",
    ),
    (
        "av1-aac.mp4",
        "-c:v libaom-av1 -cpu-used 8 -b:v 1M -c:a aac",
    ),
    (
        "av1-opus.webm",
        "-c:v libaom-av1 -cpu-used 8 -b:v 1M -c:a libopus",
    ),
    (
        "vp8-vorbis.webm",
        "-c:v libvpx -b:v 1M -deadline realtime -c:a libvorbis",
    ),
    (
        "vp9-opus.webm",
        "-c:v libvpx-vp9 -b:v 1M -deadline realtime -c:a libopus",
    ),
    (
        "divx-mp3.avi",
        "-c:v mpeg4 -tag:v DX50 -q:v 3 -c:a libmp3lame",
    ),
    ("xvid-ac3.avi", "-c:v libxvid -q:v 3 -c:a ac3"),
    ("wmv1-wma.wmv", "-c:v wmv1 -q:v 3 -c:a wmav1"),
    ("wmv2-wma.wmv", "-c:v wmv2 -q:v 3 -c:a wmav2"),
    ("flv1-mp3.flv", "-c:v flv -q:v 3 -c:a libmp3lame -ar 44100"),
    ("h264-aac.flv", "-c:v libx264 -c:a aac"),
    ("mpeg1-mp2.mpg", "-c:v mpeg1video -q:v 3 -c:a mp2 -f mpeg"),
    ("mpeg2-ac3.mpeg", "-c:v mpeg2video -q:v 3 -c:a ac3 -f vob"),
    ("h264-aac.ts", "-c:v libx264 -g 25 -c:a aac"),
    (
        "h264-ac3.mts",
        "-c:v libx264 -c:a ac3 -f mpegts -mpegts_m2ts_mode 1",
    ),
    (
        "mpeg2-ac3.m2ts",
        "-c:v mpeg2video -q:v 3 -c:a ac3 -f mpegts -mpegts_m2ts_mode 1",
    ),
    (
        "h264-amr.3gp",
        "-c:v libx264 -c:a libopencore_amrnb -ar 8000 -ac 1",
    ),
    ("mpeg2-ac3.vob", "-c:v mpeg2video -q:v 3 -c:a ac3 -f vob"),
    // For a picture like the one before, Theora has an empty packet, which gives none. With few key pictures, a jump would
    // have none near the point.
    (
        "theora-vorbis.ogv",
        "-c:v libtheora -q:v 7 -g 5 -c:a libvorbis",
    ),
    // The same with few of them, one every 12: here most of the pictures between two are like the one before.
    (
        "few-pictures.ogv",
        "-c:v libtheora -q:v 7 -g 12 -c:a libvorbis",
    ),
];

/// Runs FFmpeg with arguments separated by spaces, and with files, whose names may have them.
pub fn ffmpeg(before: &str, from: &[&Path], args: &str, to: &Path) -> anyhow::Result<()> {
    let mut command = Command::new(fetch_native::ffmpeg());
    command.args(["-hide_banner", "-loglevel", "error", "-nostdin", "-y"]);
    command.args(before.split_whitespace());
    for path in from {
        command.arg("-i").arg(path);
    }
    let status = command
        .args(args.split_whitespace())
        .arg(to)
        .status()
        .context("ffmpeg could not start")?;
    ensure!(status.success(), "ffmpeg could not make {}", to.display());
    Ok(())
}

/// Makes the videos with the picture `card`.
pub fn make(folder: &Path, card: &Path) -> anyhow::Result<()> {
    fs::create_dir_all(folder)?;
    let [width, height] = SIZE;
    let master = folder.with_file_name("master.mkv");
    ffmpeg(
        "-loop 1 -framerate 25 -t 3",
        &[card],
        &format!(
            "-f lavfi -i sine=frequency=440:sample_rate=48000:duration=3 \
             -filter_complex [0:v]scale={width}:{height},\
             drawbox=x=mod(t*200\\,{width}):y=160:w=40:h=40:color=white:t=fill[v] \
             -map [v] -map 1:a -ac 2 -pix_fmt yuv420p -c:v ffv1 -c:a pcm_s16le"
        ),
        &master,
    )?;
    let from = [master.as_path()];
    for (name, args) in VIDEOS {
        ffmpeg("", &from, args, &folder.join(name))?;
    }

    // Bright and with more colours than a common screen has.
    for (name, curve) in [("hdr10.mp4", "smpte2084"), ("hlg.mp4", "arib-std-b67")] {
        let args = format!(
            "-vf setparams=colorspace=bt709:color_primaries=bt709:color_trc=bt709:range=tv,\
             zscale=m=gbr:t=linear,format=gbrpf32le,\
             zscale=p=2020:t={curve}:m=2020_ncl:r=tv:npl=203,format=yuv420p10le \
             -c:v libx265 -tag:v hvc1 -x265-params log-level=error -color_primaries bt2020 \
             -color_trc {curve} -colorspace bt2020nc -c:a aac"
        );
        ffmpeg("", &from, &args, &folder.join(name))?;
    }

    // It lies down in the file, which says that it must be turned.
    let lying = folder.with_file_name("lying.mp4");
    ffmpeg(
        "",
        &from,
        "-vf transpose=cclock -c:v libx264 -c:a aac",
        &lying,
    )?;
    ffmpeg(
        "-display_rotation -90",
        &[&lying],
        "-c copy",
        &folder.join("rotated.mp4"),
    )?;
    fs::remove_file(lying)?;

    ffmpeg(
        &format!("-loop 1 -framerate 1 -t {LONG_SECONDS}"),
        &[card],
        "-vf scale=320:200 -c:v libx264 -preset ultrafast -g 60 -pix_fmt yuv420p",
        &folder.join("long.mkv"),
    )?;
    with_its_time(folder)?;
    ffmpeg("", &from, "-an -c:v libx264", &folder.join("silent.mp4"))?;
    // The last subtitle is much later than the end of the picture and of the sound.
    let subtitles = folder.with_file_name("late.srt");
    fs::write(
        &subtitles,
        "1\n00:00:00,000 --> 00:00:01,000\nHello\n\n2\n00:00:09,000 --> 00:00:10,000\nBye\n",
    )?;
    ffmpeg(
        "",
        &[master.as_path(), &subtitles],
        "-c:v libx264 -g 25 -c:a aac -c:s srt",
        &folder.join("late-subtitles.mkv"),
    )?;
    fs::remove_file(subtitles)?;

    damaged(folder, &master)?;
    with_windows(&folder.join("h264-aac.mp4"), &folder.join("vc1-wma.wmv"))?;
    fs::remove_file(master)?;
    Ok(())
}

/// Two that say on their picture at which moment they are.
fn with_its_time(folder: &Path) -> anyhow::Result<()> {
    // A film of an hour and a half, small and with a picture per second. For the tests that read pixels, the first bar has
    // 3 pixels for each minute and the second one 5 for each second, and both have one more.
    let lines: String = (0..FILM_SECONDS / 10)
        .map(|line| {
            let clock = |second: u32| {
                let (hours, minutes) = (second / 3600, second / 60 % 60);
                format!("{hours:02}:{minutes:02}:{:02},000", second % 60)
            };
            let at = line * 10;
            let (from, to) = (clock(at), clock(at + 10));
            format!("{}\n{from} --> {to}\nSubtitle {}\n\n", line + 1, line + 1)
        })
        .collect();
    let subtitles = folder.with_file_name("film.srt");
    fs::write(&subtitles, lines)?;
    let source = format!("color=c=0x203040:size=320x180:rate=1:duration={FILM_SECONDS}");
    ffmpeg(
        "-f lavfi",
        &[Path::new(&source), &subtitles],
        &format!(
            r"-filter_complex color=white:320x12:1[a];color=yellow:320x12:1[b];[0:v][a]overlay=x=floor(t/60)*3-319:y=0:shortest=1[c];[c][b]overlay=x=mod(floor(t)\,60)*5-319:y=12:shortest=1[d];[d]drawtext=fontfile={FONT}:text='%{{pts\:hms}}':fontsize=44:fontcolor=white:x=(w-tw)/2:y=60[v] -map [v] -map 1:s -disposition:s:0 0 -metadata:s:s:0 language=eng -c:v libx264 -preset veryfast -g {FILM_KEYS} -pix_fmt yuv420p -c:s srt"
        ),
        &folder.join("long-90min.mkv"),
    )?;
    fs::remove_file(subtitles)?;

    ffmpeg(
        "-f lavfi",
        &[Path::new("testsrc2=size=1920x1080:rate=60:duration=30")],
        &format!(
            r"-f lavfi -i sine=frequency=440:sample_rate=48000:duration=30 -vf drawtext=fontfile={FONT}:text='%{{n}}':fontsize=200:fontcolor=white:box=1:boxcolor=black:x=(w-tw)/2:y=(h-th)/2 -c:v libx264 -preset veryfast -b:v 12M -pix_fmt yuv420p -c:a aac"
        ),
        &folder.join("counter-1080p60.mp4"),
    )
}

/// Those that are not what they seem.
fn damaged(folder: &Path, master: &Path) -> anyhow::Result<()> {
    let from = [master];
    let repeat = "-stream_loop 2";
    // Noise where there was a piece of the middle.
    let path = folder.join("damaged-middle.mpg");
    ffmpeg(
        repeat,
        &from,
        "-c:v mpeg2video -q:v 3 -c:a mp2 -f vob",
        &path,
    )?;
    let mut bytes = fs::read(&path)?;
    let (start, length) = (bytes.len() / 2, bytes.len() / 20);
    let mut random = 0x2545_F491_u32;
    for byte in &mut bytes[start..start + length] {
        random ^= random << 13;
        random ^= random >> 17;
        random ^= random << 5;
        *byte = random as u8;
    }
    fs::write(&path, bytes)?;

    // Its index is at the beginning, so it opens, but the second half is not there.
    let path = folder.join("truncated.mp4");
    ffmpeg(
        repeat,
        &from,
        "-c:v libx264 -c:a aac -movflags +faststart",
        &path,
    )?;
    let bytes = fs::read(&path)?;
    fs::write(&path, &bytes[..bytes.len() / 2])?;
    // These are read without an index, and what is left of them looks like a whole file.
    for (name, args) in [
        ("truncated.avi", "-c:v mpeg4 -q:v 3 -c:a libmp3lame"),
        ("truncated.wmv", "-c:v wmv2 -q:v 3 -c:a wmav2"),
    ] {
        let path = folder.join(name);
        ffmpeg(repeat, &from, args, &path)?;
        let bytes = fs::read(&path)?;
        fs::write(&path, &bytes[..bytes.len() / 2])?;
    }
    // Healthy, but the recording of a broadcast, which does not say its size nor its length.
    let mut bytes = fs::read(folder.join("wmv2-wma.wmv"))?;
    let at = 30;
    let name = [0xA1, 0xDC, 0xAB, 0x8C, 0x47, 0xA9, 0xCF, 0x11];
    ensure!(
        bytes[at..].starts_with(&name),
        "the WMV starts in another way"
    );
    bytes[at + 40..at + 48].fill(0);
    bytes[at + 64..at + 72].fill(0);
    bytes[at + 88] |= 1;
    fs::write(folder.join("no-length.wmv"), bytes)?;
    // The same with subtitles that could explain that it ends early.
    let bytes = fs::read(folder.join("late-subtitles.mkv"))?;
    fs::write(
        folder.join("truncated-subtitles.mkv"),
        &bytes[..bytes.len() / 2],
    )?;

    // A kind of sound that nobody knows.
    let mut bytes = fs::read(folder.join("divx-mp3.avi"))?;
    let formats: Vec<_> = bytes
        .windows(4)
        .enumerate()
        .filter_map(|(at, name)| (name == b"strf").then_some(at))
        .collect();
    let sound = *formats.get(1).context("the AVI has no sound")? + 8;
    bytes[sound..sound + 2].copy_from_slice(&0x7A7A_u16.to_le_bytes());
    fs::write(folder.join("unknown-sound.avi"), bytes)?;

    fs::write(folder.join("empty.mp4"), [])?;
    fs::write(
        folder.join("header-only.mp4"),
        b"\0\0\0\x20ftypisom\0\0\x02\0isomiso2avc1mp41",
    )?;
    Ok(())
}

/// FFmpeg does not write VC-1, but Windows does.
fn with_windows(from: &Path, to: &Path) -> anyhow::Result<()> {
    fs::write(to, [])?;
    let open = |path: &Path| -> anyhow::Result<StorageFile> {
        Ok(StorageFile::GetFileFromPathAsync(&HSTRING::from(path))?.join()?)
    };
    let profile = MediaEncodingProfile::CreateWmv(VideoEncodingQuality::Vga)?;
    let video = profile.Video()?;
    video.SetWidth(SIZE[0])?;
    video.SetHeight(SIZE[1])?;
    let ready = MediaTranscoder::new()?
        .PrepareFileTranscodeAsync(&open(from)?, &open(to)?, &profile)?
        .join()?;
    ensure!(ready.CanTranscode()?, "Windows cannot write VC-1 here");
    ready.TranscodeAsync()?.join()?;
    Ok(())
}

/// The video of `bench video`: 1080p at 60 frames per second. It is made the first time.
pub fn smooth(folder: &Path) -> anyhow::Result<PathBuf> {
    let path = folder.join("1080p60.mp4");
    if !path.exists() {
        println!("Making the video of the measurements…");
        fs::create_dir_all(folder)?;
        let part = folder.join("part.mp4");
        ffmpeg(
            "-f lavfi",
            &[Path::new(&format!(
                "testsrc2=size=1920x1080:rate=60:duration={SMOOTH_SECONDS}"
            ))],
            &format!(
                "-f lavfi -i sine=frequency=440:sample_rate=48000:duration={SMOOTH_SECONDS} \
                 -c:v libx264 -preset veryfast -b:v 12M -pix_fmt yuv420p -c:a aac"
            ),
            &part,
        )?;
        fs::rename(part, &path)?;
    }
    Ok(path)
}

/// The film of `bench preview`: two hours of 1080p. It is made the first time.
pub fn film(folder: &Path) -> anyhow::Result<PathBuf> {
    let path = folder.join("1080p-2h.mp4");
    if !path.exists() {
        println!("Making the film of the measurements…");
        fs::create_dir_all(folder)?;
        let (minute, part) = (folder.join("minute.mp4"), folder.join("part.mp4"));
        ffmpeg(
            "-f lavfi",
            &[Path::new("testsrc2=size=1920x1080:rate=24:duration=60")],
            "-f lavfi -i sine=frequency=440:sample_rate=48000:duration=60 \
             -c:v libx264 -preset veryfast -b:v 600k -maxrate 1200k -bufsize 2400k -pix_fmt yuv420p \
             -c:a aac -b:a 64k",
            &minute,
        )?;
        ffmpeg("-stream_loop 119", &[&minute], "-c copy", &part)?;
        fs::remove_file(minute)?;
        fs::rename(part, &path)?;
    }
    Ok(path)
}
