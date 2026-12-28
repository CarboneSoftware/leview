use std::path::Path;
use std::thread;
use std::time::Duration;

use leview_core::Error;
use leview_core::facts::{Details, Group, Location, Recording, SongTags};
use leview_media::PROBE;
use leview_win::sandbox::{Sandbox, Trial};
use serde_json::{Map, Value};

use super::*;
use crate::i18n::Language;
use crate::info::source::{Disk, basics, media};
use crate::workers::{ImageWorker, Pending};

fn american() -> Regional {
    Regional::named("en-US")
}

fn known(regional: Regional) -> Known {
    let disk = Disk {
        size: 5_000_000,
        created: None,
        modified: None,
    };
    Known {
        basics: Some(Basics {
            regional,
            disk: Some(disk),
        }),
        ..Known::default()
    }
}

fn subject(name: &str, kind: Kind) -> Subject {
    Subject {
        path: Path::new(r"D:\My  Photos").join(name),
        kind,
    }
}

fn picture() -> ImageInfo {
    ImageInfo {
        format: FormatId::Tiff,
        width: 4032,
        height: 3024,
        bit_depth: 8,
        pixel_bits: 24,
        has_alpha: false,
        pages: 3,
        animated: false,
        unseen: Vec::new(),
        attached: Vec::new(),
        density: None,
        rendered: [1, 1],
    }
}

/// What each row says, in order. The details have the name of the group that they are in.
fn said(rows: &[Row]) -> Vec<(String, String)> {
    let mut group = String::new();
    let mut said = Vec::new();
    for row in rows {
        match &row.item {
            Item::Heading { text, .. } => group = format!("{text}/"),
            Item::Detail { name, value } => {
                said.push((format!("{group}{name}"), value.to_string()));
            }
            Item::Map(place) => said.push(("map".to_owned(), place.map())),
            Item::All => said.push(("all".to_owned(), String::new())),
            Item::Rule => {}
        }
    }
    said
}

fn wait<T>(mut pending: Pending<T>) -> Result<T, Error> {
    for _ in 0..6_000 {
        if let Some(answer) = pending.try_recv().unwrap() {
            return answer;
        }
        thread::sleep(Duration::from_millis(10));
    }
    panic!("there is no answer in a minute");
}

/// The value with that name in the group, as the panel shows it.
fn find<'a>(rows: &'a [Row], group: Option<&str>, name: &str) -> Option<&'a str> {
    let mut is_group = group.is_none();
    for row in rows {
        match &row.item {
            Item::Heading { text, .. } => is_group = group.is_none_or(|group| *group == **text),
            Item::Detail { name: of, value } if is_group && of == name => return Some(value),
            _ => {}
        }
    }
    None
}

fn compare(file: &str, rows: &[Row], group: Option<&str>, expected: &Map<String, Value>) {
    for (name, value) in expected {
        let shown = find(rows, group, name);
        match value {
            Value::Object(inside) if name == "All metadata" => compare(file, rows, None, inside),
            Value::Object(inside) => compare(file, rows, Some(name), inside),
            Value::Null => assert_eq!(shown, None, "{file}: {name}"),
            Value::String(text) if text.ends_with('Z') => {
                // It is shown in the time of this computer.
                let moment = leview_core::facts::Moment::read(text).unwrap();
                assert_eq!(shown, american().recorded(moment).as_deref(), "{file}");
            }
            value => assert_eq!(shown, value.as_str(), "{file}: {name}"),
        }
    }
}

/// With the real worker and the real FFprobe. Needs the files of `cargo xtask fixtures`.
#[test]
fn every_sample_says_what_was_written_in_it() {
    let target = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target");
    let folder = target.join("fixtures/info");
    let expected = std::fs::read_to_string(folder.join("expected.json"))
        .expect("run `cargo xtask fixtures` first");
    let expected: Map<String, Value> = serde_json::from_str(&expected).unwrap();
    let programs = target.join("debug");
    let program = programs.join("leview.exe");
    assert!(program.exists(), "build the program first");
    let trial = Trial::of(&program).unwrap();
    let worker = ImageWorker::start(trial.program().to_owned(), Sandbox::new(false));
    let texts = Texts::new(Language::English);

    for (name, expected) in &expected {
        let path = folder.join(name);
        let mut known = Known {
            basics: Some(Basics {
                regional: american(),
                ..basics(&path)
            }),
            ..Known::default()
        };
        assert!(known.basics.as_ref().unwrap().disk.is_some(), "{name}");
        let kind = match leview_core::formats::family_of_name(&path) {
            Some(leview_core::formats::Family::Image) => {
                known.photo = Some(wait(worker.metadata(path.clone())).unwrap());
                Kind::Image(wait(worker.open(path.clone(), [100, 100])).unwrap().info)
            }
            family => {
                known.media = Some(media(&programs.join(PROBE), &path, || false).unwrap());
                if family == Some(leview_core::formats::Family::Video) {
                    Kind::Video
                } else {
                    Kind::Song
                }
            }
        };
        let rows = rows(&Subject { path, kind }, &known, true, &texts);
        compare(name, &rows, None, expected.as_object().unwrap());
        assert_eq!(find(&rows, None, "Name"), Some(name.as_str()));
        for always in ["Folder", "Size on disk", "Created", "Modified"] {
            assert!(find(&rows, None, always).is_some(), "{name}: {always}");
        }
        let has_map = rows.iter().any(|row| matches!(row.item, Item::Map(_)));
        let has_place = name.starts_with("phone") || name == "photo.jpg";
        assert_eq!(has_map, has_place, "{name}");
        for row in &rows {
            if let Item::Detail { name, value } = &row.item {
                assert!(!value.contains(['\n', '\u{202E}']), "{name}: {value}");
            }
        }
    }
}

#[test]
fn only_the_name_is_known_at_first() {
    let texts = Texts::new(Language::English);
    let of = subject("map.tif", Kind::Image(picture()));
    let rows = rows(&of, &Known::default(), false, &texts);
    assert_eq!(
        said(&rows),
        [
            ("Name".to_owned(), "map.tif".to_owned()),
            // As it is on the disk, also with two spaces.
            ("Folder".to_owned(), r"D:\My  Photos".to_owned()),
        ]
    );
}

#[test]
fn an_image_in_spanish_is_written_as_the_user_does() {
    let texts = Texts::new(Language::Spanish);
    let mut photo = PhotoFacts::default();
    photo.fields.capture.aperture = Some(5.6);
    photo.fields.location = Location::new(-40.6512, -71.4087);
    photo.all.add(Group::Exif, "Artist", "Ana");
    let known = Known {
        photo: Some(photo),
        ..known(Regional::named("es-AR"))
    };
    let of = subject("map.tif", Kind::Image(picture()));
    let shown = rows(&of, &known, false, &texts);
    let shown: Vec<_> = said(&shown).split_off(2);
    let expected = [
        ("Tamaño en disco", "4,8 MB"),
        ("Dimensiones", "4.032 × 3.024 px"),
        ("Páginas", "3 (se muestra la primera)"),
        ("Formato", "TIFF"),
        ("Prof. de color", "24 bits"),
        ("Foto/Apertura", "f/5,6"),
        ("Foto/Coordenadas", "-40,6512; -71,4087"),
        (
            "map",
            "https://www.openstreetmap.org/?mlat=-40.651200&mlon=-71.408700\
             #map=16/-40.651200/-71.408700",
        ),
        ("all", ""),
    ];
    assert_eq!(
        shown,
        expected.map(|(name, value)| (name.to_owned(), value.to_owned()))
    );
}

#[test]
fn a_photo_that_says_nothing_has_no_groups() {
    let texts = Texts::new(Language::English);
    let known = Known {
        photo: Some(PhotoFacts::default()),
        ..known(american())
    };
    let info = ImageInfo {
        pages: 1,
        pixel_bits: 1,
        ..picture()
    };
    let shown = rows(&subject("a.tif", Kind::Image(info)), &known, true, &texts);
    assert!(
        shown
            .iter()
            .all(|row| matches!(row.item, Item::Detail { .. }))
    );
    assert_eq!(find(&shown, None, "Pages"), None);
    assert_eq!(find(&shown, None, "Colour depth"), Some("1 bit"));
}

#[test]
fn the_rest_of_the_tags_are_seen_only_if_they_are_asked_for() {
    let texts = Texts::new(Language::English);
    let mut tags = Details::default();
    tags.add(Group::File, "Composer", "Ana");
    tags.add(Group::File, "Lyrics", "One\nTwo");
    let facts = MediaFacts {
        song: SongTags {
            title: Some("Marea baja".to_owned()),
            ..SongTags::default()
        },
        tags,
        ..MediaFacts::default()
    };
    let known = Known {
        media: Some(Media {
            facts,
            languages: Languages::new(),
        }),
        ..known(american())
    };
    let of = subject("a.flac", Kind::Song);
    let closed = rows(&of, &known, false, &texts);
    assert_eq!(find(&closed, Some("Song"), "Title"), Some("Marea baja"));
    assert_eq!(closed.last().unwrap().item, Item::All);
    let open = rows(&of, &known, true, &texts);
    assert_eq!(open.len(), closed.len() + 2);
    assert_eq!(find(&open, None, "Lyrics"), Some("One Two"));
    // The rows that both have are the same, so nothing moves.
    assert_eq!(open[..closed.len()], closed);
}

#[test]
fn a_video_says_its_tracks_and_where_it_was_recorded() {
    let texts = Texts::new(Language::Spanish);
    let audio = |channels, language: Option<&str>| AudioFacts {
        channels: Some(channels),
        language: language.map(str::to_owned),
        ..AudioFacts::default()
    };
    let facts = MediaFacts {
        audio: vec![
            audio(Channels::Stereo, Some("eng")),
            audio(Channels::Count(3), None),
        ],
        recording: Recording {
            location: Location::new(1.0, 2.0),
            ..Recording::default()
        },
        ..MediaFacts::default()
    };
    let names = ["English", "Inglés"].map(|name| Some(name.to_owned()));
    let known = Known {
        media: Some(Media {
            facts,
            languages: [("eng".to_owned(), names)].into(),
        }),
        ..known(american())
    };
    let shown = rows(&subject("a.mp4", Kind::Video), &known, true, &texts);
    assert_eq!(
        find(&shown, Some("Grabación"), "Ubicación"),
        Some("1.0000, 2.0000")
    );
    assert_eq!(find(&shown, Some("1 · Inglés"), "Canales"), Some("Estéreo"));
    assert_eq!(
        find(&shown, Some("2 · Sin idioma"), "Canales"),
        Some("3 canales")
    );
    assert!(!shown.iter().any(|row| row.item == Item::All));
    // Each row has a name of its own, by which it is known.
    let mut ids: Vec<_> = shown.iter().map(|row| &row.id).collect();
    ids.sort();
    ids.dedup();
    assert_eq!(ids.len(), shown.len());
}
