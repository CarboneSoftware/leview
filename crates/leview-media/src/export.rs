//! Has `ffmpeg` write what a plan says (architecture, section 5.7). It gets a list of arguments, never a line for a shell, and
//! the file where it writes already open: it does not learn its name, and nothing is left of it if either of them ends.

use std::fs::File;
use std::io::{self, BufRead, BufReader, PipeReader, Read};
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError, Sender};
use std::thread;
use std::time::Duration;

use leview_core::export_plan::{Cover, ExportPlan};
use leview_core::limits::{COVER_BYTES, FFMPEG_BYTES};
use leview_core::{Error, ErrorKind};
use leview_win::process::{Worker, output_of};

use crate::probe::{input, only_files};

/// The program, beside that of Leview.
pub const EXPORTER: &str = "ffmpeg.exe";

/// How often it is looked at whether somebody still waits.
const STEP: Duration = Duration::from_millis(50);
/// How long it may take to end once it has said everything.
const ENDING: Duration = Duration::from_secs(30);
/// What is read of a line, and what is kept of the errors.
const LINE_BYTES: u64 = 4096;
const ERROR_BYTES: usize = 2048;
/// What it says when it cannot go on reading, although it ends as if nothing had happened.
const CANNOT_READ: &str = "Error during demuxing";
/// What can be missing at the end of the picture when there are errors: the last pictures of a file do not always say how
/// long they are.
const MISSING_US: u64 = 1_000_000;

/// How long it may take to give the cover of a song.
const COVER_TIME: Duration = Duration::from_secs(30);

/// What it says while it works.
enum Said {
    /// How much is written, in millionths of a second.
    At(u64),
    /// It has written everything.
    End,
    Error(String),
}

/// Writes in `output` what `plan` says of a file. It says whether it is written: not if `is_cancelled` said so. When it
/// returns, the program has ended.
pub fn export(
    program: &Path,
    file: &Path,
    plan: &ExportPlan,
    output: &File,
    is_cancelled: impl Fn() -> bool,
    tell: impl Fn(u8),
) -> Result<bool, Error> {
    let input = input(file)?;
    // It would only say that it could not, and not why.
    File::open(file)?;
    let tags = match &plan.cover {
        Some(cover) => match cover_of(program, &input, cover, &is_cancelled) {
            Err(_) if is_cancelled() => return Ok(false),
            bytes => tags_of(cover, &bytes?),
        },
        None => Vec::new(),
    };
    let mut arguments: Vec<String> = [
        "-nostdin",
        "-hide_banner",
        "-v",
        "error",
        "-nostats",
        "-stats_period",
        "0.2",
        // Its output is the file.
        "-progress",
        "pipe:2",
    ]
    .map(str::to_owned)
    .into();
    arguments.extend(plan.arguments(&only_files(), &input));
    // Its standard output, in which it can also go back.
    arguments.push("fd:".to_owned());
    let arguments: Vec<_> = arguments.iter().map(String::as_str).collect();
    let (tool, errors) = Worker::writer(program, &arguments, tags, output, FFMPEG_BYTES)?;
    let (sender, said) = mpsc::channel();
    // It ends when the program does.
    thread::Builder::new()
        .name("export".to_owned())
        .spawn(move || listen(errors, &sender))?;

    let mut written = 0;
    let mut has_ended = false;
    let mut complaint = String::new();
    let mut cannot_read = false;
    loop {
        if is_cancelled() {
            tool.end();
            return Ok(false);
        }
        match said.recv_timeout(STEP) {
            Ok(Said::At(us)) => {
                written = written.max(us);
                let part = written as f64 / plan.length_us.max(1) as f64;
                // What is left is to put it on the disk.
                tell((part * 100.0).min(99.0) as u8);
            }
            Ok(Said::End) => has_ended = true,
            Ok(Said::Error(line)) => {
                cannot_read |= line.contains(CANNOT_READ);
                if complaint.len() < ERROR_BYTES {
                    complaint.push_str(&line);
                    complaint.push('\n');
                }
            }
            Err(RecvTimeoutError::Timeout) => {}
            Err(RecvTimeoutError::Disconnected) => break,
        }
    }
    let code = tool.ending(ENDING)?;
    if code != 0 || !has_ended {
        return Err(Error::new(
            reason(code),
            format!("ffmpeg ended with {}: {complaint}", code as i32),
        ));
    }
    // One of a healthy file has no errors, however long its tracks are.
    let is_short = !complaint.is_empty() && written + MISSING_US < plan.picture_us;
    if cannot_read || is_short {
        // It has saved what there is, and the user would lose the rest without knowing it.
        let detail = format!("{written} of {} us: {complaint}", plan.picture_us);
        return Err(Error::new(ErrorKind::Damaged, detail));
    }
    Ok(true)
}

/// The bytes of a cover, as they are in the file. Nobody looks at what they say.
fn cover_of(
    program: &Path,
    input: &str,
    cover: &Cover,
    is_cancelled: impl Fn() -> bool,
) -> Result<Vec<u8>, Error> {
    let files = only_files();
    let track = format!("0:{}", cover.index);
    let mut arguments = vec!["-nostdin", "-hide_banner", "-v", "error"];
    arguments.extend(files.iter().map(String::as_str));
    arguments.extend(["-i", input, "-map", &track, "-c", "copy", "-frames:v", "1"]);
    arguments.extend(["-f", "image2pipe", "pipe:1"]);
    let limit = COVER_BYTES as usize;
    let bytes = output_of(
        program,
        &arguments,
        FFMPEG_BYTES,
        limit,
        COVER_TIME,
        is_cancelled,
    )?;
    if bytes.is_empty() {
        return Err(Error::new(ErrorKind::Damaged, "its cover cannot be read"));
    }
    Ok(bytes)
}

/// The tag that has a cover in an Ogg, in the text format of FFmpeg: a block of picture of a FLAC, in base 64.
fn tags_of(cover: &Cover, bytes: &[u8]) -> Vec<u8> {
    let mut block = Vec::with_capacity(bytes.len() + 512);
    let number = |block: &mut Vec<u8>, number: usize| {
        let number = u32::try_from(number).unwrap_or(u32::MAX);
        block.extend(number.to_be_bytes());
    };
    number(&mut block, cover.of as usize);
    for text in [cover.mime, &cover.description] {
        number(&mut block, text.len());
        block.extend(text.as_bytes());
    }
    // The bits of each pixel and the colours of its palette are not known, which is a 0.
    for side in cover.size {
        number(&mut block, side as usize);
    }
    number(&mut block, 0);
    number(&mut block, 0);
    number(&mut block, bytes.len());
    block.extend(bytes);
    let mut tags = b";FFMETADATA1\nMETADATA_BLOCK_PICTURE=".to_vec();
    base64(&block, &mut tags);
    tags.push(b'\n');
    tags
}

/// Its signs of equal have a bar before them, because in that text they are the end of a name.
fn base64(bytes: &[u8], text: &mut Vec<u8>) {
    const LETTERS: &[u8; 64] = b"ABCDEFGHIJKLMNOPQRSTUVWXYZabcdefghijklmnopqrstuvwxyz0123456789+/";
    text.reserve(bytes.len().div_ceil(3) * 4 + 4);
    for three in bytes.chunks(3) {
        let at = |place: usize| u32::from(three.get(place).copied().unwrap_or_default());
        let all = at(0) << 16 | at(1) << 8 | at(2);
        for place in 0..4 {
            if place <= three.len() {
                text.push(LETTERS[(all >> (18 - 6 * place) & 63) as usize]);
            } else {
                text.extend(b"\\=");
            }
        }
    }
}

/// Why it has ended, with the numbers of the C runtime, which it says below zero.
fn reason(code: u32) -> ErrorKind {
    /// What FFmpeg says of a file that makes no sense: `INDA`.
    const INVALID_DATA: i32 = -i32::from_le_bytes(*b"INDA");
    match code as i32 {
        -2 => ErrorKind::NotFound,
        -13 => ErrorKind::NoPermission,
        -28 => ErrorKind::DiskFull,
        INVALID_DATA => ErrorKind::Damaged,
        _ => ErrorKind::Internal,
    }
}

fn listen(errors: PipeReader, tell: &Sender<Said>) {
    let mut lines = BufReader::new(errors);
    loop {
        let mut line = Vec::new();
        match line_of(&mut lines, &mut line) {
            Ok(true) => {}
            Ok(false) | Err(_) => return,
        }
        if let Some(said) = read(&String::from_utf8_lossy(&line))
            && tell.send(said).is_err()
        {
            return;
        }
    }
}

/// Reads a line, or a piece of one that is too long.
fn line_of(lines: &mut BufReader<PipeReader>, line: &mut Vec<u8>) -> io::Result<bool> {
    Ok(lines.take(LINE_BYTES).read_until(b'\n', line)? > 0)
}

/// Its progress is a list of `name=value`, and the rest are errors.
fn read(line: &str) -> Option<Said> {
    let line = line.trim();
    let is_name = |name: &str| {
        let is_letter =
            |byte: u8| byte.is_ascii_lowercase() || byte.is_ascii_digit() || byte == b'_';
        !name.is_empty() && name.bytes().all(is_letter)
    };
    match line.split_once('=') {
        Some(("out_time_us", us)) => us.trim().parse().ok().map(Said::At),
        Some(("progress", state)) => (state == "end").then_some(Said::End),
        // `stream_0_0_q` is one of them.
        Some((name, _)) if is_name(name) => None,
        _ if line.is_empty() => None,
        _ => Some(Said::Error(line.to_owned())),
    }
}

#[cfg(test)]
mod tests;
