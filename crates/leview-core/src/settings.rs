//! What Leview remembers between one time and the next: `settings.json` (architecture, section 4).

use std::io::Write;
use std::path::Path;
use std::{fs, io};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

use crate::update::Version;

/// The name of the file in the data folder of Leview.
pub const FILE: &str = "settings.json";
/// More than any file of Leview, so that another thing with its name is not read whole.
const MAX_BYTES: u64 = 1 << 20;

/// What the second time of a player says.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum TimeDisplay {
    #[default]
    Remaining,
    Total,
}

impl TimeDisplay {
    pub fn other(self) -> Self {
        match self {
            Self::Remaining => Self::Total,
            Self::Total => Self::Remaining,
        }
    }
}

/// Which theme the windows have.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum ThemeChoice {
    Light,
    Dark,
    /// That of Windows.
    #[default]
    System,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum LanguageChoice {
    /// That of Windows.
    #[default]
    #[serde(rename = "system")]
    System,
    #[serde(rename = "es")]
    Spanish,
    #[serde(rename = "en")]
    English,
}

/// The accents that Leview offers, in their order.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Preset {
    #[default]
    Teal,
    Blue,
    Violet,
    Magenta,
    Red,
    Orange,
    Olive,
    Green,
    Graphite,
}

impl Preset {
    pub const ALL: [Self; 9] = [
        Self::Teal,
        Self::Blue,
        Self::Violet,
        Self::Magenta,
        Self::Red,
        Self::Orange,
        Self::Olive,
        Self::Green,
        Self::Graphite,
    ];
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum AccentChoice {
    Preset {
        name: Preset,
    },
    /// Any colour, as `0xRRGGBB`.
    Custom {
        #[serde(with = "hex")]
        hex: u32,
    },
    /// That of Windows.
    Windows,
}

impl Default for AccentChoice {
    fn default() -> Self {
        Self::Preset {
            name: Preset::default(),
        }
    }
}

/// Reads `#RRGGBB`, also without its `#`.
pub fn parse_hex(text: &str) -> Option<u32> {
    let digits = text.trim();
    let digits = digits.strip_prefix('#').unwrap_or(digits);
    let is_hex = digits.len() == 6 && digits.bytes().all(|digit| digit.is_ascii_hexdigit());
    is_hex
        .then(|| u32::from_str_radix(digits, 16).ok())
        .flatten()
}

pub fn to_hex(colour: u32) -> String {
    format!("#{colour:06X}")
}

mod hex {
    use serde::de::Error;
    use serde::{Deserialize, Deserializer, Serializer};

    pub fn serialize<S: Serializer>(colour: &u32, serializer: S) -> Result<S::Ok, S::Error> {
        serializer.serialize_str(&super::to_hex(*colour))
    }

    pub fn deserialize<'de, D: Deserializer<'de>>(deserializer: D) -> Result<u32, D::Error> {
        let text = String::deserialize(deserializer)?;
        super::parse_hex(&text).ok_or_else(|| D::Error::custom("not a colour"))
    }
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Settings {
    version: u32,
    pub theme: ThemeChoice,
    pub accent: AccentChoice,
    pub language: LanguageChoice,
    /// The last volume used, from 0 to 100. The next player starts with it.
    pub volume: u8,
    pub time_display: TimeDisplay,
    /// Whether Leview remembers where the user leaves the long videos.
    pub video_history: bool,
    /// Whether Leview asks once a day for a new version.
    pub update_check: bool,
    /// The last time that it asked, in milliseconds since 1970 in universal time.
    pub last_update_check: Option<u64>,
    /// The newest version, if it is not this one.
    pub available_update: Option<Version>,
    /// The version that the user does not want to be told about any more.
    pub dismissed_update: Option<Version>,
    /// Whether Leview has already offered to be the default application. It does it only once.
    pub default_app_offer_done: bool,
    /// Whether Leview starts with Windows and goes on without windows.
    pub background: bool,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            theme: ThemeChoice::default(),
            accent: AccentChoice::default(),
            language: LanguageChoice::default(),
            volume: 100,
            time_display: TimeDisplay::default(),
            video_history: true,
            update_check: true,
            last_update_check: None,
            available_update: None,
            dismissed_update: None,
            default_app_offer_done: false,
            background: true,
        }
    }
}

/// What there was in the file.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Read {
    pub settings: Settings,
    /// Nothing of the file could be understood, so it has to be replaced.
    pub is_damaged: bool,
}

impl Settings {
    /// Reads the file. What is missing or makes no sense in it takes its default value (FR-44).
    pub fn read(path: &Path) -> io::Result<Read> {
        let default = |is_damaged| Read {
            settings: Self::default(),
            is_damaged,
        };
        match fs::metadata(path) {
            Ok(file) if file.len() > MAX_BYTES => return Ok(default(true)),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(default(false)),
            Err(error) => return Err(error),
        }
        let settings = Self::parse(&fs::read(path)?);
        Ok(settings.map_or(default(true), |settings| Read {
            settings,
            is_damaged: false,
        }))
    }

    /// Nothing if it is not a list of fields.
    fn parse(text: &[u8]) -> Option<Self> {
        let fields: Map<String, Value> = serde_json::from_slice(text).ok()?;
        let default = Self::default();
        Some(Self {
            version: default.version,
            theme: field(&fields, "theme").unwrap_or(default.theme),
            accent: field(&fields, "accent").unwrap_or(default.accent),
            language: field(&fields, "language").unwrap_or(default.language),
            volume: field(&fields, "volume")
                .filter(|volume| *volume <= 100)
                .unwrap_or(default.volume),
            time_display: field(&fields, "time_display").unwrap_or(default.time_display),
            video_history: field(&fields, "video_history").unwrap_or(default.video_history),
            update_check: field(&fields, "update_check").unwrap_or(default.update_check),
            last_update_check: field(&fields, "last_update_check"),
            available_update: field(&fields, "available_update"),
            dismissed_update: field(&fields, "dismissed_update"),
            default_app_offer_done: field(&fields, "default_app_offer_done")
                .unwrap_or(default.default_app_offer_done),
            background: field(&fields, "background").unwrap_or(default.background),
        })
    }

    /// Makes the change that there is between two others, and leaves the rest as it is.
    pub fn follow(&mut self, before: &Self, after: &Self) {
        macro_rules! follow {
            ($($field:ident),*) => {
                $(if before.$field != after.$field {
                    self.$field = after.$field;
                })*
            };
        }
        follow!(
            theme,
            accent,
            language,
            volume,
            time_display,
            video_history,
            update_check,
            last_update_check,
            available_update,
            dismissed_update,
            default_app_offer_done,
            background
        );
    }

    /// Writes the file whole or not at all.
    pub fn write(&self, path: &Path) -> io::Result<()> {
        write_whole(path, self)
    }
}

/// Writes a file of Leview whole or not at all.
pub(crate) fn write_whole(path: &Path, content: &impl Serialize) -> io::Result<()> {
    if let Some(folder) = path.parent() {
        fs::create_dir_all(folder)?;
    }
    let new = path.with_added_extension("new");
    let mut file = fs::File::create(&new)?;
    file.write_all(&serde_json::to_vec_pretty(content)?)?;
    // Without this, a power cut could leave the new name with nothing in it.
    file.sync_all()?;
    drop(file);
    fs::rename(new, path)
}

pub(crate) fn field<T: DeserializeOwned>(fields: &Map<String, Value>, name: &str) -> Option<T> {
    serde_json::from_value(fields.get(name)?.clone()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_field_does_not_affect_the_others() {
        let settings = |text: &str| {
            let settings = Settings::parse(text.as_bytes()).unwrap();
            (settings.volume, settings.time_display)
        };
        let (remaining, total) = (TimeDisplay::Remaining, TimeDisplay::Total);
        assert_eq!(
            settings(r#"{"version":1,"volume":35,"time_display":"total","new":[1]}"#),
            (35, total)
        );
        let remembers = |text: &str| Settings::parse(text.as_bytes()).unwrap().video_history;
        assert!(remembers("{}") && remembers(r#"{"video_history":0}"#));
        assert!(!remembers(r#"{"video_history":false}"#));
        assert_eq!(
            settings(r#"{"volume":101,"time_display":"total"}"#),
            (100, total)
        );
        assert_eq!(
            settings(r#"{"volume":-1,"time_display":"both"}"#),
            (100, remaining)
        );
        assert_eq!(settings(r#"{"volume":0,"time_display":7}"#), (0, remaining));
        for broken in ["", "{\"volume\":3", "[]", "\0\0\0\0"] {
            assert_eq!(Settings::parse(broken.as_bytes()), None);
        }
    }

    #[test]
    fn the_appearance_is_written_as_the_architecture_says() {
        let settings = |text: &str| Settings::parse(text.as_bytes()).unwrap();
        let custom = AccentChoice::Custom { hex: 0xC13E95 };
        let read = settings(
            r##"{"theme":"dark","accent":{"kind":"custom","hex":"#c13e95"},"language":"es"}"##,
        );
        assert_eq!(read.theme, ThemeChoice::Dark);
        assert_eq!(read.accent, custom);
        assert_eq!(read.language, LanguageChoice::Spanish);
        for (accent, text) in [
            (custom, r##"{"kind":"custom","hex":"#C13E95"}"##),
            (AccentChoice::Windows, r#"{"kind":"windows"}"#),
            (
                AccentChoice::default(),
                r#"{"kind":"preset","name":"teal"}"#,
            ),
        ] {
            assert_eq!(serde_json::to_string(&accent).unwrap(), text);
        }
        for bad in [
            r##"{"kind":"custom","hex":"#12"}"##,
            r##"{"kind":"custom","hex":"+12345"}"##,
            r#"{"kind":"custom"}"#,
            r#"{"kind":"preset","name":"pink"}"#,
            r#""teal""#,
        ] {
            let read = settings(&format!(r#"{{"accent":{bad},"theme":"light"}}"#));
            assert_eq!(read.accent, AccentChoice::default(), "{bad}");
            assert_eq!(read.theme, ThemeChoice::Light);
        }
        let first = settings("{}");
        assert_eq!(first, Settings::default());
        assert_eq!(first.theme, ThemeChoice::System);
        assert_eq!(first.language, LanguageChoice::System);
    }

    #[test]
    fn the_updates_are_written_as_the_architecture_says() {
        let default = Settings::default();
        assert!(default.update_check);
        let settings = Settings {
            update_check: false,
            last_update_check: Some(1_798_000_000_000),
            available_update: Version::parse("1.1.0"),
            dismissed_update: Version::parse("1.0.9"),
            ..default
        };
        let text = serde_json::to_string(&settings).unwrap();
        for part in [
            r#""update_check":false"#,
            r#""last_update_check":1798000000000"#,
            r#""available_update":"1.1.0""#,
            r#""dismissed_update":"1.0.9""#,
        ] {
            assert!(text.contains(part), "{part}");
        }
        assert_eq!(Settings::parse(text.as_bytes()), Some(settings));
        let wrong = r#"{"last_update_check":-1,"available_update":"new","dismissed_update":7}"#;
        assert_eq!(Settings::parse(wrong.as_bytes()), Some(default));
    }

    /// It is on from the installation, and off only for who has said so.
    #[test]
    fn the_background_is_on_until_the_user_turns_it_off() {
        let background = |text: &str| Settings::parse(text.as_bytes()).unwrap().background;
        assert!(Settings::default().background);
        for text in ["{}", r#"{"background":1}"#, r#"{"background":"true"}"#] {
            assert!(background(text), "{text}");
        }
        let off = Settings {
            background: false,
            ..Settings::default()
        };
        assert!(!background(&serde_json::to_string(&off).unwrap()));
        let mut other = Settings {
            volume: 5,
            ..Settings::default()
        };
        other.follow(&Settings::default(), &off);
        assert_eq!((other.volume, other.background), (5, false));
    }

    #[test]
    fn only_a_whole_colour_code_is_a_colour() {
        assert_eq!(parse_hex("#017F89"), Some(0x017F89));
        assert_eq!(parse_hex(" ffffff "), Some(0xFFFFFF));
        for bad in ["", "#", "#fff", "#12345G", "#1234567", "+12345", "#ñññ"] {
            assert_eq!(parse_hex(bad), None, "{bad}");
        }
    }

    #[test]
    fn they_are_the_same_when_they_are_read_again() {
        let folder = std::env::temp_dir().join(format!("leview-settings-{}", std::process::id()));
        let path = folder.join("Leview").join(FILE);
        let read = |path| Settings::read(path).unwrap();
        assert_eq!(read(&path).settings, Settings::default());
        assert!(!read(&path).is_damaged, "there is none");
        for volume in [40, 0] {
            let settings = Settings {
                volume,
                time_display: TimeDisplay::Total,
                default_app_offer_done: true,
                ..Settings::default()
            };
            settings.write(&path).unwrap();
            let read = read(&path);
            assert_eq!((read.settings, read.is_damaged), (settings, false));
        }
        fs::write(&path, "not JSON").unwrap();
        assert!(read(&path).is_damaged);
        assert_eq!(read(&path).settings, Settings::default());
        let files = fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(files, 1, "nothing else is left behind");
        fs::remove_dir_all(folder).unwrap();
    }
}
