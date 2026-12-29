//! The section of the settings about new versions. Design: `settings-checking`, `settings-update-available`,
//! `settings-check-failed` and `settings-history-and-check-off`.

use std::time::{Duration, UNIX_EPOCH};

use gpui::prelude::FluentBuilder;
use gpui::{
    App, Div, InteractiveElement, ParentElement, Rgba, Role, SharedString,
    StatefulInteractiveElement, Styled, div, px,
};

use crate::i18n::{t, t_with};
use crate::numbers;
use crate::preferences::Preferences;
use crate::ui::button::{Button, ButtonKind};
use crate::ui::icon::{Icon, icon};
use crate::ui::switch::Switch;
use crate::ui::tokens::{StyledText, Theme, space};
use crate::update::{self, Checked, Stage, Updates};

const STATUS_ICON: f32 = 18.0;

pub fn section(cx: &App) -> Div {
    let label = t(cx, "update-daily");
    let is_on = Preferences::of(cx).update_check;
    let daily = Switch::new("update-daily", label.clone(), is_on, |on, _, cx| {
        Preferences::change(cx, |settings| settings.update_check = on);
        update::check_if_due(cx);
        // Without it, the windows say nothing of the new version either.
        cx.refresh_windows();
    });
    let stage = Updates::stage(cx);
    let is_free = stage == Stage::Idle;
    let is_available = Updates::available(cx).is_some() && !matches!(stage, Stage::Checking { .. });
    let button = if is_available {
        Button::new("update-now", t(cx, "update-accept"))
            .icon(Icon::Update)
            .kind(ButtonKind::Primary)
            // It shows again what has to be answered.
            .disabled(!is_free && !matches!(stage, Stage::Asking(_)))
            .on_click(|_, window, cx| update::accept(window.window_handle(), cx))
    } else {
        Button::new("update-check", t(cx, "update-check"))
            .disabled(!is_free)
            .on_click(|_, _, cx| update::check(true, cx))
    };
    div()
        .flex()
        .flex_col()
        .gap(px(space::S12))
        .child(
            div()
                .flex()
                .items_start()
                .justify_between()
                .gap(px(space::S16))
                .child(div().min_w_0().child(label))
                .child(daily),
        )
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S12))
                .child(button)
                .children(status(stage, is_on, cx)),
        )
}

/// What is known of the new versions now.
fn status(stage: Stage, is_on: bool, cx: &App) -> Option<impl gpui::IntoElement + use<>> {
    let colours = Theme::of(cx).colours;
    let plain = |text: SharedString| Some((text, None, colours.text_2));
    let failed = |text: SharedString| Some((text, Some(Icon::Warning), colours.warning));
    let said = match stage {
        Stage::Checking { .. } => plain(t(cx, "update-checking")),
        Stage::Downloading(version, _) => {
            plain(t_with(cx, "update-downloading", "version", version.short()))
        }
        _ => match (Updates::trouble(cx), Updates::checked(cx)) {
            (Some(trouble), _) => failed(t(cx, trouble.text())),
            (None, Some(Checked::Failed)) => failed(t(cx, "update-check-failed")),
            (None, checked) => {
                if let Some(version) = Updates::available(cx) {
                    let text = t_with(cx, "update-available", "version", version.short());
                    Some((text, None, colours.text))
                } else if checked.is_some() {
                    Some((t(cx, "update-none"), Some(Icon::Check), colours.success))
                } else if !is_on {
                    plain(t(cx, "update-off"))
                } else {
                    last_check(cx).and_then(plain)
                }
            }
        },
    };
    let (text, image, tone): (SharedString, Option<Icon>, Rgba) = said?;
    // A screen reader does not read each step.
    let percent = match stage {
        Stage::Downloading(_, percent) => Some(format!("{percent}%")),
        _ => None,
    };
    let is_failure = image == Some(Icon::Warning);
    let role = if is_failure {
        Role::Alert
    } else {
        Role::Status
    };
    Some(
        div()
            .id("update-status")
            .debug_selector(|| "update-status".to_owned())
            .role(role)
            .accessibility_id("update-status")
            .aria_label(text.clone())
            .flex()
            .items_center()
            .gap(px(space::S4))
            .min_w_0()
            // The colour is for the icon, if there is one.
            .when(image.is_none(), |status| status.text_color(tone))
            .children(image.map(|image| icon(image, STATUS_ICON, tone)))
            .child(div().min_w_0().child(text))
            .children(percent.map(|percent| div().flex_none().tabular().child(percent))),
    )
}

fn last_check(cx: &App) -> Option<SharedString> {
    // The settings may say any number, and not all of them are a time.
    let day = |ms: u64| numbers::day(UNIX_EPOCH.checked_add(Duration::from_millis(ms))?, cx);
    // A time that Windows cannot write is not one that Leview wrote.
    let last = Updates::last_check(cx).and_then(day)?;
    Some(if day(Updates::now(cx)).as_ref() == Some(&last) {
        t(cx, "update-last-today")
    } else {
        t_with(cx, "update-last", "date", last)
    })
}
