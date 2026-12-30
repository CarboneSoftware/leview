//! The videos of television with teletext. FFmpeg copies a teletext track but cannot make one, so its packets are written
//! here and put into a file of FFmpeg.

use std::fs;
use std::path::Path;

use anyhow::ensure;

use crate::videos::ffmpeg;

const PACKET: usize = 188;
/// The one that FFmpeg gives to the table of the tracks, and the one of the teletext, which nobody else uses.
const TABLE_PID: u16 = 0x1000;
const TELETEXT_PID: u16 = 0x1F0;
/// Of a second, in the times of the file.
const CLOCK: u64 = 90_000;
/// The time that FFmpeg gives to the first picture, and how long before its time a page goes. FFmpeg corrects those that go
/// much earlier.
const START: u64 = 133_200;
const AHEAD: u64 = 3_600;
/// What marks a track of pictures as subtitles.
const PICTURES: u8 = 0x59;

/// Makes them with a film without sound, which has to last 20 seconds or more.
pub fn make(folder: &Path, film: &Path) -> anyhow::Result<()> {
    let (pictures, plain) = (folder.join("pictures.sup"), folder.join("plain.ts"));
    let sound = "-f lavfi -i sine=frequency=440:sample_rate=48000";
    // Its subtitles that are pictures go after the teletext, which so has the first number.
    fs::write(&pictures, picture_subtitles(20))?;
    let args = format!(
        "{sound} -map 1:v -map 2:a -map 0:s -t 20 -c:v copy -c:a aac -c:s dvbsub \
         -metadata:s:a:0 language=eng -metadata:s:s:0 language=spa"
    );
    // Without this, FFmpeg does not know until when each one is there.
    ffmpeg("-fix_sub_duration", &[&pictures, film], &args, &plain)?;
    let made = with_teletext(&fs::read(&plain)?, 20)?;
    fs::write(folder.join("teletext.ts"), made)?;

    // With no other subtitles.
    let args = format!("{sound} -map 0:v -map 1:a -t 4 -c:v copy -c:a aac");
    ffmpeg("", &[film], &args, &plain)?;
    let made = with_teletext(&fs::read(&plain)?, 4)?;
    fs::write(folder.join("only-teletext.ts"), made)?;
    fs::remove_file(pictures)?;
    fs::remove_file(plain)?;
    Ok(())
}

/// The file with one more track, of teletext in English, that says each second which one it is.
fn with_teletext(file: &[u8], seconds: u64) -> anyhow::Result<Vec<u8>> {
    let (packets, rest) = file.as_chunks::<PACKET>();
    ensure!(rest.is_empty(), "it is not a transport stream");
    let mut made = Vec::with_capacity(file.len() + PACKET * seconds as usize);
    let mut next = 0;
    for packet in packets {
        let pid = u16::from_be_bytes([packet[1], packet[2]]) & 0x1FFF;
        if pid == TABLE_PID {
            made.extend(with_track(packet)?);
        } else {
            made.extend(packet);
        }
        while next < seconds && clock(packet).is_some_and(|now| now + AHEAD >= time(next)) {
            made.extend(teletext(next));
            next += 1;
        }
    }
    ensure!(next == seconds, "it is too short or has no clock");
    Ok(made)
}

fn time(second: u64) -> u64 {
    START + second * CLOCK
}

/// The time that a packet says that it is, if it does.
fn clock(packet: &[u8; PACKET]) -> Option<u64> {
    let has_clock = packet[3] & 0x20 != 0 && packet[4] >= 7 && packet[5] & 0x10 != 0;
    let high = packet[6..10]
        .iter()
        .fold(0, |all, byte| all << 8 | u64::from(*byte));
    has_clock.then(|| high << 1 | u64::from(packet[10] >> 7))
}

/// The table of the tracks with that of teletext, before the subtitles that are pictures or at the end.
fn with_track(packet: &[u8; PACKET]) -> anyhow::Result<Vec<u8>> {
    let length = |at: usize| usize::from(u16::from_be_bytes([packet[at], packet[at + 1]]) & 0xFFF);
    // It is whole in one packet, after 4 bytes of the packet and one that says where it begins.
    ensure!(
        packet[3] & 0x20 == 0 && packet[4..6] == [0, 2],
        "another table"
    );
    let end = 8 + length(6) - 4;
    let mut at = 17 + length(15);
    while at < end && packet[at + 5] != PICTURES {
        at += 5 + length(at + 3);
    }
    let [high, low] = TELETEXT_PID.to_be_bytes();
    // Subtitles in English on page 888.
    let track = [
        &[6, 0xE0 | high, low, 0xF0, 7, 0x56, 5],
        &b"eng"[..],
        &[0x10, 0x88],
    ]
    .concat();
    let mut table = [&packet[5..at], &track, &packet[at..end]].concat();
    let size = u16::try_from(table.len() + 4 - 3)?;
    table[1..3].copy_from_slice(&(0xB000 | size).to_be_bytes());
    let check = checksum(&table);
    let mut made = [&packet[..5], &table, &check.to_be_bytes()].concat();
    ensure!(made.len() <= PACKET, "the table does not fit");
    made.resize(PACKET, 0xFF);
    Ok(made)
}

/// The CRC of the tables, which is not the one of the ZIP files.
fn checksum(table: &[u8]) -> u32 {
    table.iter().fold(u32::MAX, |sum, byte| {
        (0..8).fold(sum ^ u32::from(*byte) << 24, |sum, _| {
            sum << 1 ^ if sum >> 31 == 1 { 0x04C1_1DB7 } else { 0 }
        })
    })
}

/// A packet with page 888 of that second (EN 300 472 and EN 300 706). Another page ends it, so that it is seen at once.
fn teletext(second: u64) -> Vec<u8> {
    let [high, low] = TELETEXT_PID.to_be_bytes();
    let mut made = vec![0x47, 0x40 | high, low, 0x10 | (second % 16) as u8];
    made.extend([0, 0, 1, 0xBD, 0, 178, 0x84, 0x80, 36]);
    let time = time(second);
    made.extend([
        0x21 | (time >> 29) as u8 & 0x0E,
        (time >> 22) as u8,
        (time >> 14) as u8 | 1,
        (time >> 7) as u8,
        (time << 1) as u8 | 1,
    ]);
    made.extend([0xFF; 31]);
    made.push(0x10);
    // It erases what there was, and is a subtitle without a header.
    let page = |number: u8| [number, number, 0, 8, 0, 8, 1, 1].map(protected).to_vec();
    let text = format!("\u{b}\u{b}Teletext {second}\u{a}\u{a}");
    for (row, line, content) in [
        (0, 7, page(8)),
        (20, 8, text.into_bytes()),
        (0, 9, page(15)),
    ] {
        made.extend([3, 44, 0xE0 | line, 0xE4]);
        let start = if row == 0 { 8 } else { 0 };
        let mut letters = content.clone();
        letters.resize(40, b' ');
        for letter in &mut letters[start..] {
            // The number of ones is odd.
            *letter |= u8::from(letter.count_ones() % 2 == 0) << 7;
        }
        let address = [(row & 1) << 3, row >> 1].map(protected);
        made.extend(
            address
                .iter()
                .chain(&letters)
                .map(|byte| byte.reverse_bits()),
        );
    }
    made
}

/// Four bits as teletext sends them when a mistake would matter.
fn protected(bits: u8) -> u8 {
    [
        0x15, 0x02, 0x49, 0x5E, 0x64, 0x73, 0x38, 0x2F, 0xD0, 0xC7, 0x8C, 0x9B, 0xA1, 0xB6, 0xFD,
        0xEA,
    ][usize::from(bits)]
}

/// The subtitles of a Blu-ray, which FFmpeg turns into those of television: a white box, there every other second.
fn picture_subtitles(seconds: u32) -> Vec<u8> {
    const SIZE: [u16; 2] = [640, 360];
    const BOX: [u16; 2] = [60, 40];
    const PLACE: [u16; 2] = [290, 280];
    let pair = |[one, other]: [u16; 2]| [one.to_be_bytes(), other.to_be_bytes()].concat();
    let mut all = Vec::new();
    for second in 0..seconds {
        let is_there = second % 2 == 0;
        let mut composition = pair(SIZE);
        composition.extend([0x10, 0, second as u8, 0x80, 0, 0, u8::from(is_there)]);
        if is_there {
            composition.extend([0, 0, 0, 0]);
            composition.extend(pair(PLACE));
        }
        let window = [vec![1, 0], pair(PLACE), pair(BOX)].concat();
        let palette = vec![0, 0, 1, 235, 128, 128, 255];
        let line = [0, 0x80 | BOX[0] as u8, 1, 0, 0];
        let lines = line.repeat(BOX[1].into());
        let length = (lines.len() as u32 + 4).to_be_bytes();
        let object = [&[0, 0, 0, 0xC0], &length[1..], &pair(BOX), &lines].concat();
        let mut parts = vec![(0x16, composition), (0x17, window)];
        if is_there {
            parts.extend([(0x14, palette), (0x15, object)]);
        }
        parts.push((0x80, Vec::new()));
        for (kind, content) in parts {
            all.extend(b"PG");
            all.extend((second * CLOCK as u32).to_be_bytes());
            all.extend([0, 0, 0, 0, kind]);
            all.extend((content.len() as u16).to_be_bytes());
            all.extend(content);
        }
    }
    all
}
