//! What Leview remembers between one time and the next: `settings.json` (architecture, section 4).

use std::io::Write;
use std::path::Path;
use std::{fs, io};

use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use serde_json::{Map, Value};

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

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize)]
pub struct Settings {
    version: u32,
    /// The last volume used, from 0 to 100. The next player starts with it.
    pub volume: u8,
    pub time_display: TimeDisplay,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            version: 1,
            volume: 100,
            time_display: TimeDisplay::default(),
        }
    }
}

impl Settings {
    /// Reads the file. What is missing or makes no sense in it takes its default value (FR-44).
    pub fn read(path: &Path) -> io::Result<Self> {
        match fs::metadata(path) {
            Ok(file) if file.len() > MAX_BYTES => return Ok(Self::default()),
            Ok(_) => {}
            Err(error) if error.kind() == io::ErrorKind::NotFound => return Ok(Self::default()),
            Err(error) => return Err(error),
        }
        Ok(Self::parse(&fs::read(path)?))
    }

    fn parse(text: &[u8]) -> Self {
        let fields: Map<String, Value> = serde_json::from_slice(text).unwrap_or_default();
        let default = Self::default();
        Self {
            version: default.version,
            volume: field(&fields, "volume")
                .filter(|volume| *volume <= 100)
                .unwrap_or(default.volume),
            time_display: field(&fields, "time_display").unwrap_or(default.time_display),
        }
    }

    /// Makes the change that there is between two others, and leaves the rest as it is.
    pub fn follow(&mut self, before: &Self, after: &Self) {
        if before.volume != after.volume {
            self.volume = after.volume;
        }
        if before.time_display != after.time_display {
            self.time_display = after.time_display;
        }
    }

    /// Writes the file whole or not at all.
    pub fn write(&self, path: &Path) -> io::Result<()> {
        if let Some(folder) = path.parent() {
            fs::create_dir_all(folder)?;
        }
        let new = path.with_added_extension("new");
        let mut file = fs::File::create(&new)?;
        file.write_all(&serde_json::to_vec_pretty(self)?)?;
        // Without this, a power cut could leave the new name with nothing in it.
        file.sync_all()?;
        drop(file);
        fs::rename(new, path)
    }
}

fn field<T: DeserializeOwned>(fields: &Map<String, Value>, name: &str) -> Option<T> {
    serde_json::from_value(fields.get(name)?.clone()).ok()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bad_field_does_not_affect_the_others() {
        let settings = |text: &str| {
            let settings = Settings::parse(text.as_bytes());
            (settings.volume, settings.time_display)
        };
        let (remaining, total) = (TimeDisplay::Remaining, TimeDisplay::Total);
        assert_eq!(
            settings(r#"{"version":1,"volume":35,"time_display":"total","new":[1]}"#),
            (35, total)
        );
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
            assert_eq!(settings(broken), (100, remaining));
        }
    }

    #[test]
    fn they_are_the_same_when_they_are_read_again() {
        let folder = std::env::temp_dir().join(format!("leview-settings-{}", std::process::id()));
        let path = folder.join("Leview").join(FILE);
        assert_eq!(Settings::read(&path).unwrap(), Settings::default());
        for volume in [40, 0] {
            let settings = Settings {
                volume,
                time_display: TimeDisplay::Total,
                ..Settings::default()
            };
            settings.write(&path).unwrap();
            assert_eq!(Settings::read(&path).unwrap(), settings);
        }
        let files = fs::read_dir(path.parent().unwrap()).unwrap().count();
        assert_eq!(files, 1, "nothing else is left behind");
        fs::remove_dir_all(folder).unwrap();
    }
}
