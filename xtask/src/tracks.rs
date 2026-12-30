//! The videos with several sounds and subtitles, and the files of subtitles that go with one.

use std::fs;
use std::path::Path;

use crate::teletext;
use crate::videos::ffmpeg;

const SECONDS: u32 = 20;

/// Every second it says which one it is and how many have passed.
fn srt(name: &str) -> String {
    (0..SECONDS)
        .map(|at| {
            let [from, to] = [at, at + 1].map(|second| format!("00:00:{second:02},000"));
            format!("{}\n{from} --> {to}\n{name} {at}\n\n", at + 1)
        })
        .collect()
}

fn vtt(name: &str) -> String {
    let lines = (0..SECONDS).map(|at| {
        let [from, to] = [at, at + 1].map(|second| format!("00:{second:02}.000"));
        format!("{from} --> {to}\n{name} {at}\n\n")
    });
    format!("WEBVTT\n\n{}", lines.collect::<String>())
}

/// `version` is `v4.00+`, or `v4.00` for the older SSA.
fn ass(name: &str, version: &str) -> String {
    let lines = (0..SECONDS).map(|at| {
        let [from, to] = [at, at + 1].map(|second| format!("0:00:{second:02}.00"));
        format!("Dialogue: {from},{to},{name} {at}\n")
    });
    format!(
        "[Script Info]\nScriptType: {version}\n\n[Events]\nFormat: Start, End, Text\n{}",
        lines.collect::<String>()
    )
}

/// Makes them with the picture `card`.
pub fn make(folder: &Path, card: &Path) -> anyhow::Result<()> {
    fs::create_dir_all(folder)?;
    let film = folder.join("film.mp4");
    let picture = format!("-loop 1 -framerate 25 -t {SECONDS}");
    ffmpeg(
        &picture,
        &[card],
        "-vf scale=640:360 -c:v libx264 -preset veryfast -g 25 -pix_fmt yuv420p",
        &film,
    )?;
    // Those that are beside it, with its name.
    fs::write(folder.join("film.srt"), srt("Beside"))?;
    fs::write(folder.join("film.es.ass"), ass("Al lado", "v4.00+"))?;
    fs::write(folder.join("film.vtt"), vtt("Web"))?;
    // Those that are only read if somebody asks for them.
    fs::write(folder.join("loose.srt"), srt("Loose SRT"))?;
    fs::write(folder.join("loose.ass"), ass("Loose ASS", "v4.00+"))?;
    fs::write(folder.join("loose.ssa"), ass("Loose SSA", "v4.00"))?;
    fs::write(folder.join("loose.vtt"), vtt("Loose VTT"))?;

    let inside = folder.join("inside");
    fs::create_dir_all(&inside)?;
    let parts = [
        inside.join("1.srt"),
        inside.join("2.ass"),
        inside.join("3.srt"),
    ];
    fs::write(&parts[0], srt("English"))?;
    fs::write(&parts[1], ass("Español", "v4.00+"))?;
    fs::write(&parts[2], srt("Notes"))?;
    let sound = |tone: u32| format!("sine=frequency={tone}:sample_rate=48000:duration={SECONDS}");
    ffmpeg(
        "",
        &[&film, &parts[0], &parts[1], &parts[2]],
        &format!(
            "-f lavfi -i {} -f lavfi -i {} -map 0:v -map 4:a -map 5:a -map 1:s -map 2:s -map 3:s \
             -c:v copy -c:a aac -ac:a:0 6 -ac:a:1 2 -c:s copy \
             -metadata:s:a:0 language=eng -metadata:s:a:1 language=spa \
             -metadata:s:s:0 language=eng -metadata:s:s:1 language=spa \
             -metadata:s:s:2 language=eng -metadata:s:s:2 title=Notes \
             -disposition:s:0 0 -disposition:s:1 0 -disposition:s:2 0",
            sound(440),
            sound(880)
        ),
        &folder.join("two-audio.mkv"),
    )?;
    fs::remove_dir_all(inside)?;
    teletext::make(folder, &film)
}
