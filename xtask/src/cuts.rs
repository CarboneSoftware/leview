//! The videos that the tests cut, turn and leave without sound. Each picture says its number, also in a way that a test can
//! read, so it is known which ones are in what was saved.

use std::fs;
use std::path::Path;
use std::process::Command;

use anyhow::ensure;

use crate::fetch_native;
use crate::videos::{FONT, ffmpeg};

const RATE: u32 = 25;
const SECONDS: u32 = 60;
/// Between two key pictures.
const KEYS: u32 = 10;
/// The number goes in white squares at the top, from the smallest bit, each one of this side.
const BITS: u32 = 11;
const SIDE: u32 = 24;

/// Makes them. `card` is a picture for a cover.
pub fn make(folder: &Path, card: &Path) -> anyhow::Result<()> {
    let bits: Vec<_> = (0..BITS)
        .map(|bit| {
            format!(
                r"drawbox=x={}:y=0:w={SIDE}:h={SIDE}:color=white:t=fill:enable=mod(floor(n/{})\,2)",
                bit * SIDE,
                1 << bit
            )
        })
        .collect();
    let numbered = format!(
        r"drawtext=fontfile={FONT}:text='%{{n}}':fontsize=72:fontcolor=white:x=(w-tw)/2:y=(h-th)/2,{}",
        bits.join(",")
    );
    let source =
        |seconds: u32| format!("color=c=0x203040:size=320x180:rate={RATE}:duration={seconds}");
    let sound = |tone: u32, seconds: u32| {
        format!("-f lavfi -i sine=frequency={tone}:sample_rate=48000:duration={seconds}")
    };
    let keys = |seconds: u32| {
        let every = seconds * RATE;
        format!("-g {every} -keyint_min {every} -sc_threshold 0 -preset veryfast")
    };
    let picture = format!("-c:v libx264 {} -pix_fmt yuv420p", keys(KEYS));

    let film = folder.join("keyframes-10s.mp4");
    ffmpeg(
        "-f lavfi",
        &[Path::new(&source(SECONDS))],
        &format!(
            "{} -vf {numbered} {picture} -c:a aac -ac 2",
            sound(440, SECONDS)
        ),
        &film,
    )?;
    // The same tracks in what Leview reads and does not write.
    ffmpeg("", &[&film], "-c copy", &folder.join("keyframes-10s.flv"))?;

    // Two sounds, subtitles and chapters that an MKV keeps, and a cover that it cannot.
    let inside = folder.join("inside");
    fs::create_dir_all(&inside)?;
    let [subtitles, chapters] = ["1.srt", "chapters.txt"].map(|name| inside.join(name));
    fs::write(
        &subtitles,
        "1\n00:00:12,000 --> 00:00:14,000\nTwelve\n\n2\n00:00:20,000 --> 00:00:24,000\nTwenty\n",
    )?;
    fs::write(
        &chapters,
        ";FFMETADATA1\n[CHAPTER]\nTIMEBASE=1/1\nSTART=0\nEND=30\ntitle=One\n\
         [CHAPTER]\nTIMEBASE=1/1\nSTART=30\nEND=60\ntitle=Two\n",
    )?;
    let [cover, whole] = ["cover.jpg", "whole.mkv"].map(|name| inside.join(name));
    ffmpeg("", &[card], "-vf scale=320:-2 -pix_fmt yuvj420p", &cover)?;
    ffmpeg(
        "",
        &[&film, &subtitles, &chapters],
        &format!(
            "{} -map 0:v -map 0:a -map 3:a -map 1:s -map 1:s -map_metadata 2 -map_chapters 2 -c copy -c:a:1 ac3 \
             -metadata:s:a:0 language=eng -metadata:s:a:1 language=spa -metadata:s:a:1 title=Comentarios \
             -metadata:s:s:0 language=eng -metadata:s:s:1 language=eng -metadata:s:s:1 title=Forced \
             -disposition:s:0 0 -disposition:s:1 forced",
            sound(880, SECONDS)
        ),
        &whole,
    )?;
    let status = Command::new(fetch_native::ffmpeg())
        .args(["-loglevel", "error", "-nostdin", "-y", "-i"])
        .arg(&whole)
        .arg("-attach")
        .arg(&cover)
        .args([
            "-metadata:s:t",
            "mimetype=image/jpeg",
            "-map",
            "0",
            "-c",
            "copy",
        ])
        .arg(folder.join("several-tracks.mkv"))
        .status()?;
    ensure!(status.success(), "ffmpeg could not attach a cover");
    fs::remove_dir_all(inside)?;

    // More colours than a common screen has.
    ffmpeg(
        "-f lavfi",
        &[Path::new(&source(12))],
        &format!(
            "{} -vf {numbered},format=yuv420p10le,setparams=color_primaries=bt2020:color_trc=smpte2084:colorspace=bt2020nc -c:v libx265 {} -x265-params log-level=error \
             -tag:v hvc1 -c:a aac",
            sound(440, 12),
            keys(4)
        ),
        &folder.join("keyframes-10bit.mp4"),
    )?;
    // Pictures that last from one to three times as long as others.
    ffmpeg(
        "-f lavfi",
        &[Path::new(&source(20))],
        &format!(
            r"{} -vf {numbered},select=lt(mod(n\,100)\,50)+not(mod(n\,3)) -fps_mode vfr {picture} -c:a aac",
            sound(440, 20)
        ),
        &folder.join("variable-rate.mp4"),
    )
}
