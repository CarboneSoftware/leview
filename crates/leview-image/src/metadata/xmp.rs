//! Reads XMP: the metadata as XML.

use leview_core::facts::{Details, Group, Location, VALUE_LETTERS};
use roxmltree::{Document, Node, ParsingOptions};

use super::in_words;

pub const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const XML: &str = "http://www.w3.org/XML/1998/namespace";
pub const NODES: u32 = 50_000;
/// Values inside of others.
const DEPTH: usize = 8;

/// Adds its values, and says where the photo was taken if it knows it. A packet with an error says nothing.
pub fn list(packet: &[u8], all: &mut Details) -> Option<Location> {
    let text = String::from_utf8_lossy(packet);
    let text = text.trim_matches(['\0', '\u{FEFF}', ' ', '\r', '\n', '\t']);
    let options = ParsingOptions {
        nodes_limit: NODES,
        ..ParsingOptions::default()
    };
    let document = Document::parse_with_options(text, options).ok()?;
    let descriptions = document
        .descendants()
        .find(|node| node.has_tag_name((RDF, "RDF")))?
        .children()
        .filter(|node| node.has_tag_name((RDF, "Description")));

    let mut place = [None, None];
    let mut add = |name: &str, value: &str| {
        // The position goes to its own place, or it is not a position. The small copies of the picture are not text.
        match name {
            "GPSLatitude" => place[0] = degrees(value, ["N", "S"]),
            "GPSLongitude" => place[1] = degrees(value, ["E", "W"]),
            "Thumbnails" => {}
            _ => {
                all.add(Group::Xmp, &format!("XMP {}", in_words(name)), value);
            }
        }
    };
    for description in descriptions {
        for attribute in description.attributes() {
            if !is_of_xml(attribute.namespace()) {
                add(attribute.name(), attribute.value());
            }
        }
        for property in description.children().filter(Node::is_element) {
            add(property.tag_name().name(), &value(property, DEPTH));
        }
    }
    let [latitude, longitude] = place;
    Location::new(latitude?, longitude?)
}

fn is_of_xml(namespace: Option<&str>) -> bool {
    matches!(namespace, None | Some(RDF | XML))
}

/// The value of a property. The parts of one that has several are separated by commas.
fn value(property: Node, depth: usize) -> String {
    let mut parts = Vec::new();
    let mut length = 0;
    let mut add = |part: String| {
        length += part.len();
        if !part.trim().is_empty() {
            parts.push(part);
        }
        length < VALUE_LETTERS * 4
    };
    for attribute in property.attributes() {
        if attribute.namespace() == Some(RDF) && attribute.name() == "resource" {
            add(attribute.value().to_owned());
        } else if !is_of_xml(attribute.namespace()) {
            add(format!(
                "{}: {}",
                in_words(attribute.name()),
                attribute.value()
            ));
        }
    }
    let mut children = property.children().filter(Node::is_element).peekable();
    if children.peek().is_none() {
        add(property.text().unwrap_or_default().to_owned());
    } else if depth > 0 {
        for child in children {
            let inside = value(child, depth - 1);
            let goes_on = if child.tag_name().namespace() == Some(RDF) || inside.is_empty() {
                add(inside)
            } else {
                add(format!("{}: {inside}", in_words(child.tag_name().name())))
            };
            // The same text in other languages: the first one is the one for everybody.
            if !goes_on || property.has_tag_name((RDF, "Alt")) {
                break;
            }
        }
    }
    parts.join(", ")
}

/// Reads `40,39.072S`, which are degrees and minutes, or `40,39,4S` with seconds.
fn degrees(text: &str, [positive, negative]: [&str; 2]) -> Option<f64> {
    let (numbers, sign) = if let Some(numbers) = text.strip_suffix(positive) {
        (numbers, 1.0)
    } else {
        (text.strip_suffix(negative)?, -1.0)
    };
    let mut value = 0.0;
    for (at, number) in numbers.split(',').enumerate() {
        let number: f64 = number.trim().parse().ok()?;
        value += number / [1.0, 60.0, 3600.0].get(at)?;
    }
    Some(sign * value)
}
