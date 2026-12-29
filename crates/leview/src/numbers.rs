//! How the numbers of the interface are written, as the user has told Windows.

use std::time::SystemTime;

use gpui::{App, AppContext, Global};
use leview_win::locale::Regional;

/// Nothing until Windows says it, which it may take from the disk.
#[derive(Default)]
pub struct Numbers(Option<Regional>);

impl Global for Numbers {}

impl Numbers {
    /// Asks Windows. What is on screen is written again when it answers.
    pub fn start(cx: &mut App) {
        let regional = cx.background_spawn(async { Regional::of_user() });
        cx.spawn(async move |cx| {
            let regional = regional.await;
            cx.update(|cx| {
                cx.set_global(Self(Some(regional)));
                cx.refresh_windows();
            });
        })
        .detach();
    }

    #[cfg(test)]
    pub fn named(name: &str) -> Self {
        Self(Some(Regional::named(name)))
    }
}

/// `1.5`, with those decimals at most and without zeros at the end.
pub fn decimal(number: f64, decimals: usize, cx: &App) -> String {
    match &cx.global::<Numbers>().0 {
        Some(regional) => regional.decimal(number, decimals),
        None => {
            let text = format!("{number:.decimals$}");
            match text.split_once('.') {
                Some(_) => text.trim_end_matches('0').trim_end_matches('.').to_owned(),
                None => text,
            }
        }
    }
}

/// The day of a time, as Windows writes it. Nothing until Windows says how.
pub fn day(time: SystemTime, cx: &App) -> Option<String> {
    cx.global::<Numbers>().0.as_ref()?.day(time)
}

/// What goes between the units and the decimals.
pub fn mark(cx: &App) -> String {
    let regional = &cx.global::<Numbers>().0;
    regional
        .as_ref()
        .map_or_else(|| ".".to_owned(), |regional| regional.mark().to_owned())
}
