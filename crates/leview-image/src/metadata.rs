//! What an image says about itself besides its pixels: how it was taken, where, and all the rest.
//!
//! It reads only the parts of the file that have it, whatever the size of the file. Everything has a limit, because
//! a file can say that it has as much as it wants, and what cannot be read is as if it were not there.

pub mod attached;
mod containers;
mod density;
pub mod entries;
mod exif;
mod iptc;
pub mod saved;
mod xmp;

use std::fs::File;
use std::io::Seek;

use leview_core::Error;
use leview_core::facts::{Group, PhotoFacts, VALUES};

use self::exif::Tags;

/// Bytes of a block, such as the EXIF of a photo.
const BLOCK_BYTES: u64 = 1 << 20;
/// Bytes of all the texts of the format itself, with their names. It is more than what fits in an answer.
const TEXTS_BYTES: usize = 1 << 20;

/// What the containers have, still to be read.
#[derive(Default)]
pub struct Found {
    /// A block of EXIF, which is a TIFF without a picture.
    exif: Option<Vec<u8>>,
    pub xmp: Option<Vec<u8>>,
    pub iptc: Option<Vec<u8>>,
    /// The texts of the format itself, with their names.
    pub texts: Vec<(String, String)>,
    /// The bytes of all of them.
    texts_bytes: usize,
    /// It has more, which is too long.
    pub is_partial: bool,
}

impl Found {
    /// Keeps a text, if there is room for it.
    fn add_text(&mut self, name: String, text: String) {
        let bytes = self.texts_bytes + name.len() + text.len();
        if self.texts.len() < VALUES && bytes <= TEXTS_BYTES {
            self.texts_bytes = bytes;
            self.texts.push((name, text));
        } else {
            self.is_partial = true;
        }
    }
}

/// Reads the metadata of an image. A file without any is an empty answer.
pub fn read(mut file: File) -> Result<PhotoFacts, Error> {
    // The UI process has read the beginning, and both share the place where they are in the file.
    file.rewind()?;
    let (found, entries) = containers::read(&mut file)?;
    let tags = entries.map(Tags::from);
    let (mut fields, mut all) = tags.map(exif::sorted_out).unwrap_or_default();
    if let Some(packet) = &found.xmp {
        let place = xmp::list(packet, &mut all);
        fields.location = fields.location.or(place);
    }
    if let Some(records) = &found.iptc {
        iptc::list(records, &mut all);
    }
    for (name, text) in &found.texts {
        all.add(Group::File, name, text);
    }
    Ok(PhotoFacts {
        fields,
        all: all.sorted(),
    })
}

/// `WhiteBalance` as people write it, `White balance`. What is all in capitals stays as it is.
fn in_words(name: &str) -> String {
    let letters: Vec<char> = name.chars().collect();
    let mut words: Vec<String> = Vec::new();
    for (at, letter) in letters.iter().enumerate() {
        let before = at.checked_sub(1).map(|at| letters[at]);
        let after = letters.get(at + 1);
        let starts = before.is_none_or(|before| {
            let is_word = before.is_lowercase() && !letter.is_lowercase();
            let ends_capitals = before.is_uppercase()
                && letter.is_uppercase()
                && after.is_some_and(|after| after.is_lowercase());
            is_word || ends_capitals
        });
        if starts {
            words.push(String::new());
        }
        words.extend(words.is_empty().then(String::new));
        if let Some(word) = words.last_mut() {
            word.push(*letter);
        }
    }
    let written: Vec<String> = words
        .iter()
        .map(|word| {
            let is_capitals = word.chars().count() > 1 && !word.chars().any(char::is_lowercase);
            if is_capitals {
                word.clone()
            } else {
                word.to_lowercase()
            }
        })
        .collect();
    written.join(" ")
}

/// The same, as the beginning of a text.
fn as_title(name: &str) -> String {
    let words = in_words(name);
    let mut letters = words.chars();
    letters.next().map_or_else(String::new, |first| {
        first.to_uppercase().chain(letters).collect()
    })
}

/// What a file has, for the tests of others.
#[cfg(test)]
pub fn found(bytes: &[u8]) -> (Found, Option<entries::Entries>) {
    containers::read(&mut std::io::Cursor::new(bytes)).unwrap()
}

#[cfg(test)]
mod tests;
