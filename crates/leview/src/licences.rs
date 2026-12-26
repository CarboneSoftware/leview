//! What others made and Leview includes. `cargo xtask licences` writes the list.

use std::sync::OnceLock;

use leview_core::trace;
use serde::Deserialize;

#[derive(Default, Deserialize)]
pub struct Licences {
    pub components: Vec<Component>,
    texts: Vec<String>,
}

#[derive(Deserialize)]
pub struct Component {
    pub name: String,
    pub version: String,
    /// The short name of its licence.
    pub licence: String,
    /// Where it comes from.
    source: Option<String>,
    texts: Vec<usize>,
}

impl Licences {
    /// The whole list. The first time takes some milliseconds.
    pub fn all() -> &'static Self {
        static ALL: OnceLock<Licences> = OnceLock::new();
        ALL.get_or_init(|| {
            serde_json::from_str(include_str!("../assets/licences.json"))
                .inspect_err(|error| trace::failure("licences_failed", error))
                .unwrap_or_default()
        })
    }

    /// Where a component comes from and its licences, in paragraphs.
    pub fn paragraphs(&self, component: &Component) -> Vec<String> {
        let texts = component
            .texts
            .iter()
            .filter_map(|text| self.texts.get(*text))
            .flat_map(|text| text.split("\n\n"))
            .map(|paragraph| paragraph.trim_matches('\n'))
            .filter(|paragraph| !paragraph.trim().is_empty());
        let source = component.source.as_deref();
        source.into_iter().chain(texts).map(str::to_owned).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn everything_in_leview_has_its_licence() {
        let all = Licences::all();
        for name in ["libmpv", "FFmpeg", "gpui", "gpui_renderer_d3d11", "serde"] {
            let component = all.components.iter().find(|one| one.name == name);
            assert!(component.is_some(), "{name} is not in the list");
        }
        assert!(
            all.components
                .iter()
                .all(|one| !one.name.starts_with("leview"))
        );
        for component in &all.components {
            let length: usize = all.paragraphs(component).iter().map(String::len).sum();
            assert!(length > 300, "{} has no text", component.name);
        }
    }
}
