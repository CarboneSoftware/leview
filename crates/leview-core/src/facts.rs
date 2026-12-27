//! What the information panel says of a file (architecture, section 5.5). What is missing is not there, and is never
//! an empty text.
//!
//! The texts come from the files of the user, so each one is cleaned and all of them have a limit.

use serde::{Deserialize, Serialize};

use crate::formats::FormatId;
use crate::text::cleaned_to;

/// Letters of a value that are kept.
pub const VALUE_LETTERS: usize = 4096;
/// Letters of the name of a value.
pub const NAME_LETTERS: usize = 200;
/// Values of a file that are kept.
pub const VALUES: usize = 2000;
/// What all of them can take in a message, which has to fit in `MESSAGE_BYTES` with the rest of it.
const VALUES_BYTES: usize = 900 << 10;
/// What a value takes in a message besides its texts.
const VALUE_BYTES: usize = 48;

/// A value of a file as it can be shown: in one line, without letters that move the others, and not endless.
pub fn value(text: &str) -> Option<String> {
    cleaned_to(text, VALUE_LETTERS)
}

/// A day and an hour that exist.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(try_from = "[u16; 6]", into = "[u16; 6]")]
pub struct DateTime {
    year: u16,
    month: u16,
    day: u16,
    hour: u16,
    minute: u16,
    second: u16,
}

impl DateTime {
    /// From the year to the second.
    pub fn new(parts: [u16; 6]) -> Option<Self> {
        let [year, month, day, hour, minute, second] = parts;
        let is_leap = year % 4 == 0 && (year % 100 != 0 || year % 400 == 0);
        let days = match month {
            2 if is_leap => 29,
            2 => 28,
            4 | 6 | 9 | 11 => 30,
            _ => 31,
        };
        // Windows counts from 1601. A minute can have a second more, which Windows does not know.
        let exists = (1601..=9999).contains(&year)
            && (1..=12).contains(&month)
            && (1..=days).contains(&day)
            && hour < 24
            && minute < 60
            && second <= 60;
        exists.then_some(Self {
            year,
            month,
            day,
            hour,
            minute,
            second: second.min(59),
        })
    }

    pub fn parts(self) -> [u16; 6] {
        let Self {
            year,
            month,
            day,
            hour,
            minute,
            second,
        } = self;
        [year, month, day, hour, minute, second]
    }

    /// Reads the beginning of `2026:07:12 09:41:00` or `2026-07-12T09:41:00`. The second can be missing.
    pub fn read(text: &str) -> Option<Self> {
        Self::split(text).map(|(at, _)| at)
    }

    /// Also what comes after it.
    fn split(text: &str) -> Option<(Self, &str)> {
        let text = text.trim_start();
        let number = |at: std::ops::Range<usize>| {
            let digits = text.get(at)?;
            let is_number = digits.bytes().all(|digit| digit.is_ascii_digit());
            is_number.then(|| digits.parse::<u16>().ok()).flatten()
        };
        let is_one_of = |at: usize, marks: &[u8]| {
            text.as_bytes()
                .get(at)
                .is_some_and(|mark| marks.contains(mark))
        };
        let is_date = is_one_of(4, b":-") && is_one_of(7, b":-") && is_one_of(10, b" T");
        if !is_date || !is_one_of(13, b":") {
            return None;
        }
        let (second, end) = if is_one_of(16, b":") {
            (number(17..19)?, 19)
        } else {
            (0, 16)
        };
        let at = Self::new([
            number(0..4)?,
            number(5..7)?,
            number(8..10)?,
            number(11..13)?,
            number(14..16)?,
            second,
        ])?;
        Some((at, text.get(end..)?))
    }
}

impl TryFrom<[u16; 6]> for DateTime {
    type Error = &'static str;

    fn try_from(parts: [u16; 6]) -> Result<Self, Self::Error> {
        Self::new(parts).ok_or("there is no such moment")
    }
}

impl From<DateTime> for [u16; 6] {
    fn from(at: DateTime) -> Self {
        at.parts()
    }
}

/// When a video was recorded.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Moment {
    /// By the clock of the place where it was.
    There(DateTime),
    /// By universal time.
    Universal(DateTime),
}

impl Moment {
    /// Reads a moment of ISO 8601. One without a zone is of the place.
    pub fn read(text: &str) -> Option<Self> {
        // Those with which a file starts to count, when nobody has written another one.
        const NOBODY: [[u16; 6]; 2] = [[1904, 1, 1, 0, 0, 0], [1970, 1, 1, 0, 0, 0]];
        let (at, rest) = DateTime::split(text)?;
        if NOBODY.contains(&at.parts()) {
            return None;
        }
        Some(if rest.trim_end().ends_with(['Z', 'z']) {
            Self::Universal(at)
        } else {
            Self::There(at)
        })
    }
}

/// A place on Earth.
#[derive(Clone, Copy, Debug, PartialEq, Serialize, Deserialize)]
#[serde(try_from = "[f64; 2]", into = "[f64; 2]")]
pub struct Location {
    latitude: f64,
    longitude: f64,
}

impl Location {
    /// In degrees, to the north and to the east. Nothing if there is no such place.
    pub fn new(latitude: f64, longitude: f64) -> Option<Self> {
        let exists = (-90.0..=90.0).contains(&latitude) && (-180.0..=180.0).contains(&longitude);
        exists.then_some(Self {
            latitude,
            longitude,
        })
    }

    /// Reads a place of ISO 6709, such as `-40.6512-071.4087+782/`.
    pub fn read(text: &str) -> Option<Self> {
        const SIGNS: [char; 2] = ['+', '-'];
        let text = text.trim();
        if !text.starts_with(SIGNS) {
            return None;
        }
        let second = text.get(1..)?.find(SIGNS)? + 1;
        let (latitude, rest) = text.split_at_checked(second)?;
        let end = rest
            .get(1..)?
            .find(|letter: char| !letter.is_ascii_digit() && letter != '.')
            .map_or(rest.len(), |end| end + 1);
        Self::new(degrees(latitude, 2)?, degrees(rest.get(..end)?, 3)?)
    }

    pub fn latitude(self) -> f64 {
        self.latitude
    }

    pub fn longitude(self) -> f64 {
        self.longitude
    }

    /// The page of a map that shows it. Nothing of the file is in it but the two numbers.
    pub fn map(self) -> String {
        let Self {
            latitude,
            longitude,
        } = self;
        format!(
            "https://www.openstreetmap.org/?mlat={latitude:.6}&mlon={longitude:.6}\
             #map=16/{latitude:.6}/{longitude:.6}"
        )
    }
}

impl TryFrom<[f64; 2]> for Location {
    type Error = &'static str;

    fn try_from([latitude, longitude]: [f64; 2]) -> Result<Self, Self::Error> {
        Self::new(latitude, longitude).ok_or("there is no such place")
    }
}

impl From<Location> for [f64; 2] {
    fn from(place: Location) -> Self {
        [place.latitude, place.longitude]
    }
}

/// Degrees with their sign. After their `digits` can come two for the minutes and two for the seconds.
fn degrees(text: &str, digits: usize) -> Option<f64> {
    let (sign, number) = text.split_at_checked(1)?;
    let whole = number.split('.').next()?.len();
    let is_number = whole > 0
        && number
            .bytes()
            .all(|letter| letter.is_ascii_digit() || letter == b'.');
    if !is_number {
        return None;
    }
    let part = |at: std::ops::Range<usize>| number.get(at)?.parse::<f64>().ok();
    let end = number.len();
    let value = if whole == digits + 4 {
        part(0..digits)? + part(digits..digits + 2)? / 60.0 + part(digits + 2..end)? / 3600.0
    } else if whole == digits + 2 {
        part(0..digits)? + part(digits..end)? / 60.0
    } else {
        part(0..end)?
    };
    Some(if sign == "-" { -value } else { value })
}

/// The name of a camera or a telephone. Many models start with the name of who makes them.
pub fn device(make: Option<String>, model: Option<String>) -> Option<String> {
    let (make, model) = match (make, model) {
        (Some(make), Some(model)) => (make, model),
        (make, model) => return make.or(model),
    };
    let first = |text: &str| text.split_whitespace().next().map(str::to_lowercase);
    Some(if first(&make) == first(&model) {
        model
    } else {
        format!("{make} {model}")
    })
}

/// How a photo was taken.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct Capture {
    /// By the clock of the camera.
    pub taken: Option<DateTime>,
    pub camera: Option<String>,
    pub lens: Option<String>,
    /// The f-number.
    pub aperture: Option<f64>,
    /// In seconds.
    pub exposure: Option<f64>,
    pub iso: Option<u32>,
    /// In millimetres.
    pub focal_length: Option<f64>,
}

/// Who gives a meaning to the name of a value.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Group {
    Exif,
    Xmp,
    Iptc,
    /// The format of the file, or the tags of a song.
    File,
}

/// Something else that a file says, with the name that it has there.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Detail {
    pub group: Group,
    pub name: String,
    pub value: String,
}

/// All that a file says and has no place of its own. It never has more than what a message can take.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(from = "Vec<Detail>", into = "Vec<Detail>")]
pub struct Details {
    list: Vec<Detail>,
    bytes: usize,
}

impl Details {
    /// Adds a value, if it says something and there is room. It says whether there may be room for more.
    pub fn add(&mut self, group: Group, name: &str, text: &str) -> bool {
        if self.list.len() >= VALUES || self.bytes >= VALUES_BYTES {
            return false;
        }
        let (Some(name), Some(value)) = (cleaned_to(name, NAME_LETTERS), value(text)) else {
            return true;
        };
        // Those two take twice as much in a message.
        let length = |text: &str| text.len() + text.matches(['"', '\\']).count();
        let bytes = self.bytes + length(&name) + length(&value) + VALUE_BYTES;
        if bytes <= VALUES_BYTES {
            self.bytes = bytes;
            self.list.push(Detail { group, name, value });
        }
        true
    }

    /// In the order of their names.
    pub fn sorted(mut self) -> Self {
        self.list
            .sort_by_cached_key(|detail| (detail.name.to_lowercase(), detail.value.clone()));
        self
    }

    pub fn list(&self) -> &[Detail] {
        &self.list
    }
}

/// A worker is not trusted: what it says is cleaned again.
impl From<Vec<Detail>> for Details {
    fn from(list: Vec<Detail>) -> Self {
        let mut details = Self::default();
        for Detail { group, name, value } in list {
            if !details.add(group, &name, &value) {
                break;
            }
        }
        details
    }
}

impl From<Details> for Vec<Detail> {
    fn from(details: Details) -> Self {
        details.list
    }
}

/// What the metadata of a photo has a place for in the panel.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PhotoFields {
    pub capture: Capture,
    pub location: Option<Location>,
}

/// What the metadata of a photo says.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
pub struct PhotoFacts {
    pub fields: PhotoFields,
    pub all: Details,
}

impl PhotoFacts {
    /// The same without what makes no sense, for those that come from another process.
    pub fn checked(mut self) -> Self {
        let Capture {
            camera,
            lens,
            aperture,
            exposure,
            iso,
            focal_length,
            ..
        } = &mut self.fields.capture;
        for text in [camera, lens] {
            *text = text.take().and_then(|text| value(&text));
        }
        for number in [aperture, exposure, focal_length] {
            *number = number.filter(|number| number.is_finite() && *number > 0.0);
        }
        *iso = iso.filter(|iso| *iso > 0);
        self
    }
}

/// The picture of a video.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct VideoFacts {
    pub codec: Option<String>,
    /// Upright.
    pub size: Option<[u32; 2]>,
    pub fps: Option<f64>,
}

/// A track with sound.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct AudioFacts {
    pub codec: Option<String>,
    pub channels: Option<Channels>,
    /// In hertz.
    pub sample_rate: Option<u32>,
    /// Its code, such as `eng`.
    pub language: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum Channels {
    Mono,
    Stereo,
    /// With a usual name, such as `5.1`.
    Named(String),
    Count(u32),
}

/// A track with subtitles.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SubtitleFacts {
    pub format: Option<String>,
    pub language: Option<String>,
}

/// How a video was recorded.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct Recording {
    pub date: Option<Moment>,
    pub device: Option<String>,
    pub location: Option<Location>,
}

/// The tags of a song that have a place in the panel.
#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct SongTags {
    pub title: Option<String>,
    pub artist: Option<String>,
    pub album: Option<String>,
    pub album_artist: Option<String>,
    pub track: Option<String>,
    pub year: Option<String>,
    pub genre: Option<String>,
}

/// What a video or a song says.
#[derive(Clone, Debug, Default, PartialEq)]
pub struct MediaFacts {
    pub container: Option<FormatId>,
    pub duration_ms: Option<u64>,
    /// Of the whole file, in bits per second.
    pub bit_rate: Option<u64>,
    /// Of its first track with sound.
    pub sound_bit_rate: Option<u64>,
    pub video: Option<VideoFacts>,
    pub audio: Vec<AudioFacts>,
    pub subtitles: Vec<SubtitleFacts>,
    pub recording: Recording,
    pub song: SongTags,
    /// The rest of its tags.
    pub tags: Details,
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ipc::{Outcome, Reply, write_message};

    #[test]
    fn only_moments_that_exist_are_read() {
        let read = |text| DateTime::read(text).map(DateTime::parts);
        let morning = Some([2026, 7, 12, 9, 41, 5]);
        assert_eq!(read("2026:07:12 09:41:05"), morning);
        assert_eq!(read("2026-07-12T09:41:05.250-03:00"), morning);
        assert_eq!(read("2026-07-12T09:41"), Some([2026, 7, 12, 9, 41, 0]));
        assert!(read("2024:02:29 00:00:00").is_some());
        for text in [
            "",
            "0000:00:00 00:00:00",
            "    :  :     :  :  ",
            "2026:02:29 00:00:00",
            "2026:13:01 00:00:00",
            "2026:07:12 24:00:00",
            "2026:07:12",
            "+026:07:12 09:41:05",
            "ñ026:07:12 09:41:05",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
        assert!(serde_json::from_str::<DateTime>("[2026,2,30,0,0,0]").is_err());
    }

    #[test]
    fn a_moment_knows_whose_clock_it_is() {
        let at = DateTime::new([2026, 11, 4, 18, 42, 0]).unwrap();
        assert_eq!(
            Moment::read("2026-11-04T18:42:00.000000Z"),
            Some(Moment::Universal(at))
        );
        assert_eq!(
            Moment::read("2026-11-04T18:42:00-0300"),
            Some(Moment::There(at))
        );
        assert_eq!(Moment::read("1904-01-01T00:00:00.000000Z"), None);
        assert_eq!(Moment::read("1970-01-01T00:00:00Z"), None);
    }

    #[test]
    fn places_are_read_in_their_three_ways() {
        let read = |text| Location::read(text).map(<[f64; 2]>::from);
        assert_eq!(read("-41.1335-071.3103/"), Some([-41.1335, -71.3103]));
        assert_eq!(read("+40.5000+009.2500+782.000/"), Some([40.5, 9.25]));
        assert_eq!(read("+4030+00915/"), Some([40.5, 9.25]));
        assert_eq!(read("+403000-0091500.0CRSWGS_84/"), Some([40.5, -9.25]));
        for text in [
            "",
            "+",
            "+40.5",
            "40.5+9.2",
            "+200.0+009.0/",
            "+40.0+181.0/",
            "+4a-9",
            "+-",
            "+40.5+",
            "+4.0.1-9",
        ] {
            assert_eq!(read(text), None, "{text}");
        }
    }

    #[test]
    fn an_impossible_place_has_no_map() {
        for [latitude, longitude] in [
            [200.0, 0.0],
            [-90.1, 0.0],
            [0.0, 180.5],
            [f64::NAN, 0.0],
            [0.0, f64::INFINITY],
        ] {
            assert_eq!(Location::new(latitude, longitude), None);
        }
        assert!(serde_json::from_str::<Location>("[200.0,0.0]").is_err());
        assert_eq!(
            Location::new(-40.6512, -71.4087).unwrap().map(),
            "https://www.openstreetmap.org/?mlat=-40.651200&mlon=-71.408700\
             #map=16/-40.651200/-71.408700"
        );
    }

    #[test]
    fn a_device_does_not_say_its_maker_twice() {
        let name = |make: &str, model: &str| {
            let some = |text: &str| (!text.is_empty()).then(|| text.to_owned());
            device(some(make), some(model))
        };
        assert_eq!(name("Canon", "Canon R5").as_deref(), Some("Canon R5"));
        assert_eq!(
            name("Apple", "iPhone 17").as_deref(),
            Some("Apple iPhone 17")
        );
        assert_eq!(
            name("NIKON CORPORATION", "NIKON Z 6").as_deref(),
            Some("NIKON Z 6")
        );
        assert_eq!(name("Apple", "").as_deref(), Some("Apple"));
        assert_eq!(name("", ""), None);
    }

    #[test]
    fn a_value_is_in_one_line_and_not_endless() {
        assert_eq!(value("a\r\nb\u{202E}c\u{2067}\0").as_deref(), Some("a bc"));
        let long = value(&"ñ".repeat(10_000)).unwrap();
        assert_eq!(long.chars().count(), VALUE_LETTERS);
    }

    #[test]
    fn the_values_of_a_file_always_fit_in_a_message() {
        let mut few = Details::default();
        assert!(few.add(Group::Exif, "Empty", " \n"));
        assert!(few.add(Group::Exif, "\0", "nameless"));
        assert!(few.list().is_empty());

        // The ones that take the most: two bytes for each letter, or four.
        for letter in ["\"", "\\", "𝄞", "a"] {
            let mut details = Details::default();
            let text = letter.repeat(10_000);
            while details.add(Group::Xmp, &text, &text) {
                if details.list().len() + 1 < VALUES && details.bytes + 20_000 > VALUES_BYTES {
                    break;
                }
            }
            let facts = PhotoFacts {
                all: details,
                ..PhotoFacts::default()
            };
            let reply = Reply {
                id: u64::MAX,
                outcome: Outcome::Ok(facts),
            };
            write_message(&mut Vec::new(), &reply).unwrap();
        }
        let mut many = Details::default();
        while many.add(Group::File, "a", "b") {}
        assert_eq!(many.list().len(), VALUES);
    }

    #[test]
    fn what_another_process_says_is_cleaned_again() {
        let text = format!(
            r#"{{"fields":{{"capture":{{"taken":null,"camera":"a\nb","lens":" ","aperture":-1,
            "exposure":0,"iso":0,"focal_length":35.0}},"location":null}},
            "all":[{{"group":"exif","name":"x\u202e","value":"{}"}}]}}"#,
            "y".repeat(5_000)
        );
        let facts: PhotoFacts = serde_json::from_str(&text).unwrap();
        let facts = facts.checked();
        assert_eq!(
            facts.fields.capture,
            Capture {
                camera: Some("a b".to_owned()),
                focal_length: Some(35.0),
                ..Capture::default()
            }
        );
        let [detail] = facts.all.list() else {
            panic!("there is one");
        };
        assert_eq!(detail.name, "x");
        assert_eq!(detail.value.len(), VALUE_LETTERS);
    }

    #[test]
    fn values_are_in_the_order_of_their_names() {
        let mut details = Details::default();
        for name in ["software", "Artist", "Flash"] {
            details.add(Group::Exif, name, "1");
        }
        let sorted = details.sorted();
        let names: Vec<_> = sorted.list().iter().map(|detail| &detail.name).collect();
        assert_eq!(names, ["Artist", "Flash", "software"]);
    }
}
