//! The texts of the interface, in Spanish and English.

use fluent_bundle::{FluentArgs, FluentBundle, FluentResource, FluentValue};
use gpui::{App, Global, SharedString};

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Language {
    English,
    Spanish,
}

impl Language {
    /// Spanish if Windows is in Spanish, otherwise English. `display_languages` are the names that
    /// Windows gives, preferred first.
    pub fn for_windows(display_languages: &[String]) -> Self {
        let preferred = display_languages
            .first()
            .map(String::as_str)
            .unwrap_or_default();
        let primary = preferred.split('-').next().unwrap_or_default();
        if primary.eq_ignore_ascii_case("es") {
            Self::Spanish
        } else {
            Self::English
        }
    }

    const fn code(self) -> &'static str {
        match self {
            Self::English => "en",
            Self::Spanish => "es",
        }
    }

    const fn source(self) -> &'static str {
        match self {
            Self::English => include_str!("../assets/i18n/en/leview.ftl"),
            Self::Spanish => include_str!("../assets/i18n/es/leview.ftl"),
        }
    }
}

/// The texts in the language in use.
pub struct Texts {
    language: Language,
    bundle: FluentBundle<FluentResource>,
}

impl Global for Texts {}

impl Texts {
    pub fn new(language: Language) -> Self {
        let mut bundle = FluentBundle::new(vec![language.code().parse().unwrap_or_default()]);
        // The invisible marks around a value are for mixing writing directions, which neither
        // language needs, and they would travel with a copied text.
        bundle.set_use_isolating(false);
        // The tests make sure that both files are valid.
        let resource = FluentResource::try_new(language.source().to_owned())
            .unwrap_or_else(|(valid_part, _)| valid_part);
        let _ = bundle.add_resource(resource);
        Self { language, bundle }
    }

    pub fn language(&self) -> Language {
        self.language
    }

    /// The text of `key`, where there is no program yet.
    pub fn text(&self, key: &str) -> SharedString {
        self.get(key, None)
    }

    /// The text of `key` with several values in it.
    pub fn text_with<'a>(
        &self,
        key: &str,
        values: impl IntoIterator<Item = (&'a str, impl Into<FluentValue<'a>>)>,
    ) -> SharedString {
        self.get(key, Some(&FluentArgs::from_iter(values)))
    }

    fn get(&self, key: &str, args: Option<&FluentArgs>) -> SharedString {
        let pattern = self
            .bundle
            .get_message(key)
            .and_then(|message| message.value());
        debug_assert!(pattern.is_some(), "there is no text for {key}");
        let Some(pattern) = pattern else {
            return key.to_owned().into();
        };
        let mut errors = Vec::new();
        let text = self
            .bundle
            .format_pattern(pattern, args, &mut errors)
            .into_owned();
        debug_assert!(errors.is_empty(), "{key}: {errors:?}");
        text.into()
    }
}

/// The text of `key`.
pub fn t(cx: &App, key: &str) -> SharedString {
    cx.global::<Texts>().text(key)
}

/// The text of `key` with one value in it.
pub fn t_with<'a>(
    cx: &App,
    key: &str,
    name: &'a str,
    value: impl Into<FluentValue<'a>>,
) -> SharedString {
    t_with_all(cx, key, [(name, value)])
}

/// The text of `key` with several values in it.
pub fn t_with_all<'a>(
    cx: &App,
    key: &str,
    values: impl IntoIterator<Item = (&'a str, impl Into<FluentValue<'a>>)>,
) -> SharedString {
    cx.global::<Texts>().text_with(key, values)
}

#[cfg(test)]
mod tests {
    use std::collections::{BTreeMap, BTreeSet};

    use super::*;

    fn language(names: &[&str]) -> Language {
        Language::for_windows(
            &names
                .iter()
                .map(|name| (*name).to_owned())
                .collect::<Vec<_>>(),
        )
    }

    #[test]
    fn windows_in_spanish_gives_spanish() {
        for name in ["es", "es-MX", "es-ES", "ES-ar"] {
            assert_eq!(language(&[name, "en-US"]), Language::Spanish, "{name}");
        }
    }

    #[test]
    fn windows_in_another_language_gives_english() {
        for name in ["en-US", "fr-FR", "ca-ES", "est-EE"] {
            assert_eq!(language(&[name, "es-ES"]), Language::English, "{name}");
        }
        assert_eq!(language(&[]), Language::English);
    }

    /// The variables that each text uses, by key. Keys start a line; their text goes on indented.
    fn variables(language: Language) -> BTreeMap<String, BTreeSet<String>> {
        let mut texts = BTreeMap::<String, BTreeSet<String>>::new();
        let mut current = String::new();
        for line in language.source().lines() {
            if line.starts_with(|first: char| first.is_ascii_alphabetic()) {
                current = line.split('=').next().unwrap().trim().to_owned();
                assert!(!texts.contains_key(&current), "{current} is repeated");
                texts.insert(current.clone(), BTreeSet::new());
            }
            for after in line.split('$').skip(1).filter(|_| !line.starts_with('#')) {
                let name = after
                    .chars()
                    .take_while(|c| c.is_ascii_alphanumeric() || matches!(c, '-' | '_'))
                    .collect();
                texts.get_mut(&current).unwrap().insert(name);
            }
        }
        texts
    }

    #[test]
    fn both_languages_have_the_same_keys_and_variables() {
        let english = variables(Language::English);
        assert!(!english.is_empty());
        assert_eq!(english, variables(Language::Spanish));
    }

    #[test]
    fn both_files_are_valid() {
        for language in [Language::English, Language::Spanish] {
            let resource = FluentResource::try_new(language.source().to_owned());
            assert!(
                resource.is_ok(),
                "{language:?}: {:?}",
                resource.err().map(|(_, e)| e)
            );
            let texts = Texts::new(language);
            for key in variables(language).into_keys() {
                assert!(texts.bundle.has_message(&key), "{language:?}: {key}");
            }
        }
    }

    #[test]
    fn the_number_of_files_agrees_with_its_noun() {
        let count = |language, count: usize| {
            let mut args = FluentArgs::new();
            args.set("count", count);
            Texts::new(language)
                .get("start-drop-count", Some(&args))
                .to_string()
        };
        assert_eq!(count(Language::English, 1), "1 file");
        assert_eq!(count(Language::English, 3), "3 files");
        assert_eq!(count(Language::Spanish, 1), "1 archivo");
        assert_eq!(count(Language::Spanish, 3), "3 archivos");
    }
}
