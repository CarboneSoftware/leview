//! The lines of the panel: which details are there, in which order and how they are written (FR-10, FR-28, FR-36).

use std::path::PathBuf;

use gpui::SharedString;
use leview_core::facts::{AudioFacts, Channels, Location, MediaFacts, PhotoFacts};
use leview_core::formats::{FormatId, FormatInfo};
use leview_core::ipc::ImageInfo;
use leview_core::text::steady;
use leview_media::tag_name;
use leview_win::locale::Regional;

use super::source::{self, Basics, Languages, Media};
use crate::i18n::Texts;
use crate::player::time;
use crate::ui::tokens::space;

/// The identifiers of what can be pressed.
pub const MAP: &str = "info-map";
pub const ALL: &str = "info-all";

/// The file that the panel is about.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Subject {
    pub path: PathBuf,
    pub kind: Kind,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Kind {
    /// It is not known yet, or it cannot be opened.
    Unknown,
    Image(ImageInfo),
    Video,
    Song,
}

/// What has been read of it so far.
#[derive(Clone, Debug, Default)]
pub struct Known {
    pub basics: Option<Basics>,
    pub photo: Option<PhotoFacts>,
    pub media: Option<Media>,
}

/// A line, and the space over it.
#[derive(Clone, Debug, PartialEq)]
pub struct Row {
    /// The same one for the same detail of every file.
    pub id: SharedString,
    pub above: f32,
    pub item: Item,
}

#[derive(Clone, Debug, PartialEq)]
pub enum Item {
    /// The line between two groups.
    Rule,
    Heading {
        text: SharedString,
        level: usize,
    },
    Detail {
        name: SharedString,
        value: SharedString,
    },
    /// The command that shows the place of the detail before it.
    Map(Location),
    /// It opens and closes the rest of the details.
    All,
}

/// `is_all_open` if the user wants to see also those that have no place of their own.
pub fn rows(subject: &Subject, known: &Known, is_all_open: bool, texts: &Texts) -> Vec<Row> {
    let mut list = List {
        texts,
        rows: Vec::new(),
        above: 0.0,
    };
    let path = &subject.path;
    let name = path.file_name().unwrap_or(path.as_os_str());
    list.detail("info-name", Some(steady(&name.to_string_lossy())));
    let folder = path
        .parent()
        .map(|folder| steady(&folder.to_string_lossy()));
    list.detail("info-folder", folder);
    // Without it nothing else can be written.
    let Some(Basics { regional, disk }) = &known.basics else {
        return list.rows;
    };
    let size = disk.as_ref().map(|disk| regional.size(disk.size));
    list.detail("info-size", size);
    let media = known.media.as_ref();
    let facts = media.map(|media| &media.facts);
    match (&subject.kind, facts) {
        (Kind::Image(info), _) => list.image(info, regional),
        (Kind::Video, Some(facts)) => list.video(facts, regional),
        (Kind::Song, Some(facts)) => list.sound(facts, regional),
        _ => {}
    }
    if let Some(disk) = disk {
        let time = |time: Option<_>| time.and_then(|time| regional.file_time(time));
        list.detail("info-created", time(disk.created));
        list.detail("info-modified", time(disk.modified));
    }
    match (&subject.kind, &known.photo, media) {
        (Kind::Image(_), Some(photo), _) => {
            list.capture(photo, regional);
            list.all(&photo.all, is_all_open);
        }
        (Kind::Video, _, Some(media)) => {
            list.recording(&media.facts, regional);
            list.tracks(media, regional);
        }
        (Kind::Song, _, Some(media)) => {
            list.song(&media.facts);
            list.all(&media.facts.tags, is_all_open);
        }
        _ => {}
    }
    list.rows
}

struct List<'a> {
    texts: &'a Texts,
    rows: Vec<Row>,
    /// The space over the next row.
    above: f32,
}

impl List<'_> {
    fn push(&mut self, id: impl Into<SharedString>, item: Item, below: f32) {
        self.rows.push(Row {
            id: id.into(),
            above: std::mem::replace(&mut self.above, below),
            item,
        });
    }

    fn named(&mut self, id: impl Into<SharedString>, name: SharedString, value: Option<String>) {
        if let Some(value) = value.filter(|value| !value.is_empty()) {
            let value = value.into();
            self.push(id, Item::Detail { name, value }, space::S8);
        }
    }

    /// A detail with a name of ours, whose key is also its identifier. A missing one leaves no trace.
    fn detail(&mut self, key: &'static str, value: Option<String>) {
        self.named(key, self.texts.text(key), value);
    }

    /// A line between this group and the one before it.
    fn rule(&mut self, group: &'static str) {
        self.above = space::S16;
        self.push(format!("{group}-rule"), Item::Rule, space::S16);
    }

    fn group(&mut self, key: &'static str) {
        self.rule(key);
        let text = self.texts.text(key);
        self.push(key, Item::Heading { text, level: 3 }, space::S8);
    }

    /// Several details in a group, which is not there if they are all missing.
    fn grouped(&mut self, key: &'static str, details: Vec<(&'static str, Option<String>)>) {
        if details.iter().any(|(_, value)| value.is_some()) {
            self.group(key);
            for (key, value) in details {
                self.detail(key, value);
            }
        }
    }

    /// The command to see the place of the detail that has just been added.
    fn map(&mut self, place: Option<Location>) {
        if let Some(place) = place {
            self.above = space::S4;
            self.push(MAP, Item::Map(place), space::S8);
        }
    }

    fn all(&mut self, details: &leview_core::facts::Details, is_open: bool) {
        let details = details.list();
        if details.is_empty() {
            return;
        }
        self.rule(ALL);
        self.push(ALL, Item::All, space::S8);
        if is_open {
            for (place, detail) in details.iter().enumerate() {
                let id = format!("{ALL}-{}", place + 1);
                self.named(id, detail.name.clone().into(), Some(detail.value.clone()));
            }
        }
    }

    fn pixels(&self, [width, height]: [u32; 2], regional: &Regional) -> String {
        let [width, height] = [width, height].map(|side| regional.whole(side.into()));
        self.texts
            .text_with("info-pixels", [("width", width), ("height", height)])
            .to_string()
    }

    fn count(&self, key: &str, count: u32) -> String {
        self.texts.text_with(key, [("count", count)]).to_string()
    }

    fn image(&mut self, info: &ImageInfo, regional: &Regional) {
        let size = self.pixels([info.width, info.height], regional);
        self.detail("info-dimensions", Some(size));
        let pages = (info.pages > 1).then(|| self.count("info-pages-count", info.pages));
        self.detail("info-pages", pages);
        self.detail("info-format", Some(name_of(info.format)));
        let bits = self.count("info-bits", info.pixel_bits.into());
        self.detail("info-colour-depth", Some(bits));
    }

    fn capture(&mut self, photo: &PhotoFacts, regional: &Regional) {
        let (capture, place) = (&photo.fields.capture, photo.fields.location);
        let details = vec![
            (
                "info-taken",
                capture.taken.and_then(|at| regional.date_time(at)),
            ),
            ("info-camera", capture.camera.clone()),
            ("info-lens", capture.lens.clone()),
            (
                "info-aperture",
                capture.aperture.map(|number| regional.aperture(number)),
            ),
            (
                "info-exposure",
                capture.exposure.map(|seconds| regional.exposure(seconds)),
            ),
            ("info-iso", capture.iso.map(|iso| iso.to_string())),
            (
                "info-focal-length",
                capture
                    .focal_length
                    .map(|length| regional.focal_length(length)),
            ),
            (
                "info-coordinates",
                place.map(|place| regional.coordinates(place)),
            ),
        ];
        self.grouped("info-photo", details);
        self.map(place);
    }

    fn duration(&mut self, facts: &MediaFacts) {
        let duration = facts.duration_ms.map(|ms| {
            let total = time::total(ms);
            time::clock(total, total)
        });
        self.detail("info-duration", duration);
    }

    fn video(&mut self, facts: &MediaFacts, regional: &Regional) {
        self.duration(facts);
        self.detail("info-container", facts.container.map(name_of));
        if let Some(video) = &facts.video {
            let size = video.size.map(|size| self.pixels(size, regional));
            self.detail("info-resolution", size);
            let rate = video.fps.map(|fps| {
                let count = regional.decimal(fps, 3);
                let text = self.texts.text_with("info-frames", [("count", count)]);
                text.to_string()
            });
            self.detail("info-frame-rate", rate);
            self.detail("info-video-codec", video.codec.clone());
        }
        let rate = facts.bit_rate.map(|rate| regional.bit_rate(rate));
        self.detail("info-total-bit-rate", rate);
    }

    fn recording(&mut self, facts: &MediaFacts, regional: &Regional) {
        let recording = &facts.recording;
        let place = recording.location;
        let details = vec![
            (
                "info-recording-date",
                recording.date.and_then(|date| regional.recorded(date)),
            ),
            ("info-device", recording.device.clone()),
            (
                "info-location",
                place.map(|place| regional.coordinates(place)),
            ),
        ];
        self.grouped("info-recording", details);
        self.map(place);
    }

    /// The place of a track among those of its kind, and its language.
    fn track(&self, place: usize, code: Option<&String>, languages: &Languages) -> SharedString {
        let name = source::language_of(code, languages, self.texts).cloned();
        let name = name.unwrap_or_else(|| self.texts.text("info-no-language").to_string());
        let number = (place + 1).to_string();
        self.texts
            .text_with("info-track-name", [("number", number), ("language", name)])
    }

    fn tracks(&mut self, media: &Media, regional: &Regional) {
        let Media { facts, languages } = media;
        if !facts.audio.is_empty() {
            self.group("info-audio");
        }
        for (place, track) in facts.audio.iter().enumerate() {
            let id = format!("info-audio-{}", place + 1);
            let text = self.track(place, track.language.as_ref(), languages);
            self.push(id.clone(), Item::Heading { text, level: 4 }, space::S4);
            for (key, value) in self.sound_of(track, regional) {
                let name = self.texts.text(key);
                self.named(format!("{id}-{}", &key["info-".len()..]), name, value);
            }
            self.above = space::S8;
        }
        if !facts.subtitles.is_empty() {
            self.group("info-subtitles");
        }
        for (place, track) in facts.subtitles.iter().enumerate() {
            let name = self.track(place, track.language.as_ref(), languages);
            let id = format!("info-subtitles-{}", place + 1);
            // The track is there even if nobody knows its format.
            let format = track.format.clone().unwrap_or_else(|| "—".to_owned());
            self.named(id, name, Some(format));
        }
    }

    fn sound_of(
        &self,
        track: &AudioFacts,
        regional: &Regional,
    ) -> [(&'static str, Option<String>); 3] {
        let channels = track.channels.as_ref().map(|channels| match channels {
            Channels::Mono => self.texts.text("info-mono").to_string(),
            Channels::Stereo => self.texts.text("info-stereo").to_string(),
            Channels::Named(name) => name.clone(),
            Channels::Count(count) => self.count("info-channel-count", *count),
        });
        let rate = track.sample_rate.map(|rate| regional.sample_rate(rate));
        [
            ("info-codec", track.codec.clone()),
            ("info-channels", channels),
            ("info-sample-rate", rate),
        ]
    }

    fn sound(&mut self, facts: &MediaFacts, regional: &Regional) {
        self.duration(facts);
        self.detail("info-format", facts.container.map(name_of));
        let track = facts.audio.first().cloned().unwrap_or_default();
        let [codec, channels, sample_rate] = self.sound_of(&track, regional);
        let bit_rate = facts.sound_bit_rate.map(|rate| regional.bit_rate(rate));
        for (key, value) in [codec, ("info-bit-rate", bit_rate), sample_rate, channels] {
            self.detail(key, value);
        }
    }

    fn song(&mut self, facts: &MediaFacts) {
        let song = &facts.song;
        let details = [
            (TITLE, &song.title),
            (ARTIST, &song.artist),
            (ALBUM, &song.album),
            (ALBUM_ARTIST, &song.album_artist),
            (TRACK, &song.track),
            (YEAR, &song.year),
            (GENRE, &song.genre),
        ];
        let details = details.map(|(key, value)| (key, value.clone()));
        self.grouped("info-song", details.into());
    }
}

const TITLE: &str = "info-song-title";
const ARTIST: &str = "info-artist";
const ALBUM: &str = "info-album";
const ALBUM_ARTIST: &str = "info-album-artist";
const TRACK: &str = "info-track";
const YEAR: &str = "info-year";
const GENRE: &str = "info-genre";

/// How a tag of a song is called here, by the name that it has in the file. The rest have no other name.
pub fn name_of_tag(tag: &str, texts: &Texts) -> String {
    let key = match tag.to_lowercase().as_str() {
        "title" => TITLE,
        "artist" => ARTIST,
        "album" => ALBUM,
        "album_artist" | "albumartist" => ALBUM_ARTIST,
        "track" => TRACK,
        "date" | "year" | "tyer" => YEAR,
        "genre" => GENRE,
        _ => return tag_name(tag),
    };
    texts.text(key).to_string()
}

fn name_of(format: FormatId) -> String {
    let name = FormatInfo::of(format).name;
    if format == FormatId::Mkv {
        format!("Matroska ({name})")
    } else {
        name.to_owned()
    }
}

#[cfg(test)]
mod tests;
