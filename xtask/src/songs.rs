//! The songs of the tests: every format that Leview plays, with and without tags, and the folders of the queue.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};

use anyhow::{Context, ensure};
use image::imageops::{FilterType, resize};

use crate::fetch_native;
use crate::fixtures::{card, jpeg, photo};
use crate::videos::ffmpeg;

/// Of the songs of the folder that plays in order. Longer than the first moments, in which Previous goes back.
const SONG_SECONDS: u32 = 5;
/// Of the one with which `bench audio` measures.
const MEASURED_SECONDS: u32 = 150;
const MANY: u32 = 5_000;
const ARTIST: &str = "Los Faroles";
const ALBUM: &str = "Costa sur";

/// How a file takes its cover.
#[derive(Clone, Copy, PartialEq, Eq)]
enum Cover {
    /// As a second stream, which FFmpeg writes as a picture of the tags.
    Stream,
    /// As one more text of the tags.
    Text,
    None,
}

/// Name, how FFmpeg writes it, and its cover. The names say what they have.
const SONGS: [(&str, &str, Cover); 17] = [
    (
        "mp3.mp3",
        "-c:a libmp3lame -id3v2_version 3 -write_id3v1 1",
        Cover::Stream,
    ),
    ("aac.m4a", "-c:a aac -f ipod", Cover::Stream),
    ("alac.m4a", "-c:a alac -f ipod", Cover::Stream),
    ("adts.aac", "-c:a aac -write_id3v2 1", Cover::None),
    ("flac.flac", "-c:a flac", Cover::Stream),
    (
        "deep.flac",
        "-c:a flac -sample_fmt s32 -ar 96000",
        Cover::Stream,
    ),
    ("pcm.wav", "-c:a pcm_s16le", Cover::None),
    ("vorbis.ogg", "-c:a libvorbis", Cover::Text),
    ("opus.opus", "-c:a libopus", Cover::Text),
    ("wma.wma", "-c:a wmav2", Cover::None),
    ("pcm.aiff", "-c:a pcm_s16be -write_id3v2 1", Cover::Stream),
    ("little.aifc", "-c:a pcm_s16le -f aiff", Cover::None),
    ("ac3.ac3", "-c:a ac3", Cover::None),
    ("dts.dts", "-c:a dca -strict experimental", Cover::None),
    (
        "narrow.amr",
        "-c:a libopencore_amrnb -ar 8000 -ac 1",
        Cover::None,
    ),
    (
        "wide.amr",
        "-c:a libvo_amrwbenc -ar 16000 -ac 1",
        Cover::None,
    ),
    ("flac.mka", "-c:a flac", Cover::None),
];

/// The folder in which the queue is tested, in its order.
const ALBUM_SONGS: [(&str, &str); 12] = [
    ("Costa sur", "mp3.mp3"),
    ("Sal en las ventanas", "flac.flac"),
    ("Bruma", "vorbis.ogg"),
    ("Marea baja", "flac.flac"),
    ("Boya", "aac.m4a"),
    ("Muelle 9", "mp3.mp3"),
    ("Faro sin guardia", "opus.opus"),
    ("Resaca", "wma.wma"),
    ("Viento del este", "pcm.wav"),
    ("Sexta ola", "pcm.aiff"),
    ("Arena", "alac.m4a"),
    ("Norte", "mp3.mp3"),
];

/// Makes all of them in `folder`.
pub fn make(folder: &Path) -> anyhow::Result<()> {
    let audio = folder.join("audio");
    fs::create_dir_all(audio.join("plain"))?;
    let maker = Maker::new(folder.join("songs-part"))?;
    for (name, args, cover) in SONGS {
        maker.song("Marea baja", 3, args, cover, &audio.join(name))?;
        maker.plain(3, args, &audio.join("plain").join(name))?;
    }
    fs::write(audio.join("ape.ape"), silent_ape(3, Some("Marea baja")))?;
    fs::write(audio.join("plain/ape.ape"), silent_ape(3, None))?;
    maker.unusual(&audio)?;

    let music = folder.join("music");
    fs::create_dir_all(&music)?;
    for (number, (title, like)) in ALBUM_SONGS.into_iter().enumerate() {
        let (_, args, cover) = SONGS[SONGS
            .iter()
            .position(|(name, ..)| *name == like)
            .unwrap_or_default()];
        let extension = like.rsplit('.').next().unwrap_or_default();
        let path = music.join(format!("{:02} {title}.{extension}", number + 1));
        maker.song(title, SONG_SECONDS, args, cover, &path)?;
    }
    maker.plain(
        SONG_SECONDS,
        "-c:a aac -f ipod",
        &music.join("voice memo 1.m4a"),
    )?;
    maker.plain(
        SONG_SECONDS,
        "-c:a libmp3lame",
        &music.join("voice memo 2.mp3"),
    )?;

    broken(folder)?;
    many(folder)?;
    fs::remove_dir_all(&maker.folder)?;
    Ok(())
}

struct Maker {
    folder: PathBuf,
    /// The cover as Vorbis comments have it.
    cover_text: String,
}

impl Maker {
    /// `folder` is for what the songs are made of.
    fn new(folder: PathBuf) -> anyhow::Result<Self> {
        fs::create_dir_all(&folder)?;
        let cover = resize(&card(640, 640), 500, 500, FilterType::Triangle);
        let cover = jpeg(&cover, None, None)?;
        fs::write(folder.join("cover.jpg"), &cover)?;
        // A picture of FLAC: of the front, with its kind, without description, size, depth or colours.
        let mut block = 3_u32.to_be_bytes().to_vec();
        for text in ["image/jpeg", ""] {
            block.extend((text.len() as u32).to_be_bytes());
            block.extend(text.as_bytes());
        }
        block.extend([0; 16]);
        block.extend((cover.len() as u32).to_be_bytes());
        block.extend(cover);
        Ok(Self {
            folder,
            cover_text: base64(&block),
        })
    }

    fn song(
        &self,
        title: &str,
        seconds: u32,
        args: &str,
        cover: Cover,
        to: &Path,
    ) -> anyhow::Result<()> {
        let mut tags = format!(";FFMETADATA1\ntitle={title}\nartist={ARTIST}\nalbum={ALBUM}\n");
        if cover == Cover::Text {
            let text = self.cover_text.replace('=', "\\=");
            tags.push_str(&format!("METADATA_BLOCK_PICTURE={text}\n"));
        }
        let texts = self.folder.join("tags.txt");
        fs::write(&texts, tags)?;
        let tone = tone(seconds);
        let picture = self.folder.join("cover.jpg");
        let mut from = vec![tone.as_path(), &texts];
        let mut all = "-map 0:a -map_metadata 1".to_owned();
        if cover == Cover::Stream {
            from.push(&picture);
            all.push_str(" -map 2:v -c:v copy -disposition:v attached_pic");
        }
        ffmpeg(TONE, &from, &format!("{all} -ac 2 {args}"), to)
    }

    /// Without any tag.
    fn plain(&self, seconds: u32, args: &str, to: &Path) -> anyhow::Result<()> {
        // Without this, FFmpeg writes its own name.
        let args = format!("-map_metadata -1 -fflags +bitexact -flags:a +bitexact -ac 2 {args}");
        ffmpeg(TONE, &[&tone(seconds)], &args, to)
    }

    /// Those that are healthy and do not say how long they are, or look like something else.
    fn unusual(&self, audio: &Path) -> anyhow::Result<()> {
        // It starts with little data for each second and goes on with much more, and says neither.
        ffmpeg(
            TONE,
            &[Path::new(
                "aevalsrc=if(lt(t\\,6)\\,0.02*sin(2764*t)\\,0.8*random(0)-0.4):duration=12:sample_rate=44100",
            )],
            "-c:a libmp3lame -q:a 0 -write_xing 0 -id3v2_version 0",
            &audio.join("no-length.mp3"),
        )?;
        for (name, args) in [
            ("no-length.flac", "-c:a flac -f flac"),
            ("no-length.wav", "-c:a pcm_s16le -f wav"),
        ] {
            ffmpeg_to_pipe(&tone(3), args, &audio.join(name))?;
        }
        // A large tag before the sound.
        let picture = self.folder.join("large.jpg");
        fs::write(&picture, jpeg(&photo(2400, 2400), None, None)?)?;
        ffmpeg(
            TONE,
            &[&tone(3), &picture],
            "-map 0:a -map 1:v -c:v copy -disposition:v attached_pic -c:a libmp3lame",
            &audio.join("large-cover.mp3"),
        )?;
        // One whose sides are not the same.
        let picture = self.folder.join("wide.jpg");
        fs::write(&picture, jpeg(&card(600, 300), None, None)?)?;
        ffmpeg(
            TONE,
            &[&tone(3), &picture],
            "-map 0:a -map 1:v -c:v copy -disposition:v attached_pic -c:a flac",
            &audio.join("wide-cover.flac"),
        )?;
        for (name, args) in [
            ("sound-only.mp4", "-c:a aac"),
            ("sound-only.mkv", "-c:a flac"),
            ("sound-only.webm", "-c:a libopus"),
        ] {
            ffmpeg(TONE, &[&tone(3)], args, &audio.join(name))?;
        }
        Ok(())
    }
}

/// What makes the sound is not a file.
const TONE: &str = "-f lavfi";

fn tone(seconds: u32) -> PathBuf {
    format!("sine=frequency=440:sample_rate=48000:duration={seconds}").into()
}

/// A program that writes to another one cannot go back to say how much it has written.
fn ffmpeg_to_pipe(from: &Path, args: &str, to: &Path) -> anyhow::Result<()> {
    let output = Command::new(fetch_native::ffmpeg())
        .args(["-hide_banner", "-loglevel", "error", "-nostdin"])
        .args(TONE.split_whitespace())
        .arg("-i")
        .arg(from)
        .args(args.split_whitespace())
        .arg("pipe:1")
        .stderr(Stdio::inherit())
        .output()
        .context("ffmpeg could not start")?;
    ensure!(
        output.status.success(),
        "ffmpeg could not make {}",
        to.display()
    );
    Ok(fs::write(to, output.stdout)?)
}

/// A queue with songs that cannot be played, and another one where there are no others.
fn broken(folder: &Path) -> anyhow::Result<()> {
    let text = "This is a text with the name of a song.\r\n".repeat(200);
    let good = fs::read(folder.join("music/01 Costa sur.mp3"))?;
    let cut = fs::read(folder.join("music/05 Boya.m4a"))?;
    let some = folder.join("music-broken");
    fs::create_dir_all(&some)?;
    fs::write(some.join("1 Bruma.mp3"), &good)?;
    fs::write(some.join("2 Boya.mp3"), &text)?;
    fs::write(some.join("3 Muelle 9.m4a"), &cut[..300])?;
    fs::write(some.join("4 Faro.mp3"), &good)?;
    let none = folder.join("music-hopeless");
    fs::create_dir_all(&none)?;
    fs::write(none.join("1 Bruma.mp3"), &text)?;
    fs::write(none.join("2 Boya.m4a"), &cut[..300])?;
    fs::write(none.join("3 Muelle 9.flac"), [])?;
    Ok(())
}

fn many(folder: &Path) -> anyhow::Result<()> {
    let songs = folder.join("music-5000");
    fs::create_dir_all(&songs)?;
    let song = fs::read(folder.join("audio/mp3.mp3"))?;
    for number in 1..=MANY {
        fs::write(songs.join(format!("Song {number}.mp3")), &song)?;
    }
    Ok(())
}

/// The song of `bench audio` and of the tests that need a long one, alone in its folder. It is made the first time.
pub fn measured(folder: &Path) -> anyhow::Result<PathBuf> {
    let folder = folder.join("song");
    let path = folder.join("Marea baja.mp3");
    if !path.exists() {
        println!("Making the song of the measurements…");
        fs::create_dir_all(&folder)?;
        let maker = Maker::new(folder.join("part"))?;
        let part = folder.join("part/song.mp3");
        let (_, args, cover) = SONGS[0];
        maker.song("Marea baja", MEASURED_SECONDS, args, cover, &part)?;
        fs::rename(part, &path)?;
        fs::remove_dir_all(&maker.folder)?;
    }
    Ok(path)
}

/// A song of Monkey's Audio, which FFmpeg cannot write: one frame for each second, and all of them say that they are
/// silence, which needs no more data.
fn silent_ape(seconds: u32, title: Option<&str>) -> Vec<u8> {
    const RATE: u32 = 44_100;
    const HEADERS: u32 = 52 + 24;
    // What would be the check of the samples, the mark that there are flags, and the flags of silence on both sides.
    let frame = [0x8000_0000_u32, 3, 0, 0].map(u32::to_le_bytes).concat();
    let sound = frame.repeat(seconds as usize);
    let mut file = b"MAC ".to_vec();
    for short in [3990_u16, 0] {
        file.extend(short.to_le_bytes());
    }
    for int in [52, 24, 4 * seconds, 0, sound.len() as u32, 0, 0] {
        file.extend(int.to_le_bytes());
    }
    file.extend([0; 16]);
    // Compressed fast, and without the header of the WAV that it was.
    for short in [1000_u16, 1 << 5] {
        file.extend(short.to_le_bytes());
    }
    for int in [RATE, RATE, seconds] {
        file.extend(int.to_le_bytes());
    }
    for short in [16_u16, 2] {
        file.extend(short.to_le_bytes());
    }
    file.extend(RATE.to_le_bytes());
    let start = HEADERS + 4 * seconds;
    for number in 0..seconds {
        file.extend((start + number * frame.len() as u32).to_le_bytes());
    }
    file.extend(sound);
    if let Some(title) = title {
        file.extend(ape_tag(&[
            ("Title", title),
            ("Artist", ARTIST),
            ("Album", ALBUM),
        ]));
    }
    file
}

fn ape_tag(texts: &[(&str, &str)]) -> Vec<u8> {
    let mut items = Vec::new();
    for (name, text) in texts {
        items.extend((text.len() as u32).to_le_bytes());
        items.extend([0; 4]);
        items.extend(name.as_bytes());
        items.push(0);
        items.extend(text.as_bytes());
    }
    let edge = |flags: u32| {
        let mut edge = b"APETAGEX".to_vec();
        let size = items.len() as u32 + 32;
        for int in [2000, size, texts.len() as u32, flags, 0, 0] {
            edge.extend(int.to_le_bytes());
        }
        edge
    };
    // It has a header, and this one is it. The other one ends the tag.
    [edge(0xA000_0000), items.clone(), edge(0x8000_0000)].concat()
}

fn base64(bytes: &[u8]) -> String {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    let mut text = String::new();
    for three in bytes.chunks(3) {
        let byte = |at: usize| u32::from(three.get(at).copied().unwrap_or_default());
        let bits = byte(0) << 16 | byte(1) << 8 | byte(2);
        for place in 0..4 {
            if place <= three.len() {
                let letter = bits >> (18 - 6 * place) & 63;
                text.push(char::from(LETTERS[letter as usize]));
            } else {
                text.push('=');
            }
        }
    }
    text
}
