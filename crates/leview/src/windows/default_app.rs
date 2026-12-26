//! What is said about the default application: the section of the settings, and the offer of the first start
//! screen. Design: `settings-*` and `default-application-suggestion-*`.

use gpui::prelude::FluentBuilder;
use gpui::{
    App, Div, InteractiveElement, IntoElement, ParentElement, Role, SharedString,
    StatefulInteractiveElement, Styled, Window, div, px, text,
};
use leview_core::formats::Family;
use leview_win::default_app::{Defaults, Page};

use crate::default_app::{DefaultApp, Share, formats, is_everything, share};
use crate::i18n::{t, t_with_all};
use crate::ui::button::Button;
use crate::ui::icon::{Icon, icon};
use crate::ui::tokens::{CAPTION, STRONG, StyledText, Theme, radius, size, space};

const FAMILIES: [(Family, Icon, &str); 3] = [
    (Family::Image, Icon::Image, "family-images"),
    (Family::Video, Icon::Video, "family-videos"),
    (Family::Audio, Icon::Music, "family-music"),
];
const FAMILY_ICON: f32 = 18.0;
const CHIP: f32 = 24.0;
const CHIP_ICON: f32 = 14.0;
const ROW: f32 = 32.0;
/// What stands for a button and an icon of Windows in the drawing of the offer.
const DRAWN: f32 = 28.0;
/// In a lower window, the drawing gives its place to the steps.
const LOW: f32 = 600.0;

fn count(share: Share, cx: &App) -> SharedString {
    let values = [("ours", share.ours), ("all", share.all)];
    t_with_all(cx, "default-count", values)
}

/// The section of the settings.
pub fn section(cx: &App) -> Div {
    let colours = Theme::of(cx).colours;
    let known = DefaultApp::known(cx);
    let section =
        div()
            .flex()
            .flex_col()
            .gap(px(space::S12))
            .when_some(known, |section, defaults| {
                let families = FAMILIES
                    .into_iter()
                    .map(|(family, icon, name)| family_formats(defaults, family, icon, name, cx));
                section.children(families)
            });
    if known.is_some_and(is_everything) {
        return section.child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S4))
                .child(icon(Icon::Check, FAMILY_ICON, colours.success))
                .child(div().min_w_0().child(text!(t(cx, "default-everything")))),
        );
    }
    let explanation = match DefaultApp::page(cx) {
        Page::Own => "default-how",
        Page::General => "default-how-general",
    };
    section.child(
        div()
            .flex()
            .flex_col()
            .items_start()
            .gap(px(space::S8))
            .child(
                Button::new("default-open", t(cx, "default-open"))
                    .icon(Icon::External)
                    .on_click(|_, _, cx| DefaultApp::open_settings(cx)),
            )
            .child(
                div()
                    .text(CAPTION)
                    .text_color(colours.text_2)
                    .child(text!(t(cx, explanation))),
            ),
    )
}

fn family_formats(
    defaults: &Defaults,
    family: Family,
    image: Icon,
    name: &'static str,
    cx: &App,
) -> impl IntoElement {
    let colours = Theme::of(cx).colours;
    let count = count(share(defaults, family), cx);
    let chips = formats(defaults, family)
        .into_iter()
        .map(|(format, is_ours)| {
            let state = if is_ours {
                "default-format-ours"
            } else {
                "default-format-other"
            };
            let chip = div()
                .id(format)
                .role(Role::ListItem)
                .aria_label(t_with_all(cx, state, [("format", format)]))
                .flex()
                .flex_none()
                .items_center()
                .gap(px(space::S4))
                .min_h(px(CHIP))
                .pr(px(space::S8))
                .border_1()
                .border_color(colours.line_strong)
                .rounded(px(radius::CONTROL))
                .text(CAPTION);
            if is_ours {
                chip.pl(px(space::S4))
                    .child(icon(Icon::Check, CHIP_ICON, colours.text))
                    .child(format)
            } else {
                chip.pl(px(space::S8))
                    .border_dashed()
                    .text_color(colours.text_2)
                    .child(format)
            }
        });
    div()
        .flex()
        .flex_col()
        .gap(px(space::S8))
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S8))
                .child(icon(image, FAMILY_ICON, colours.text))
                .child(
                    div()
                        .text(STRONG)
                        .child(text!(id = ("family", family as usize), t(cx, name))),
                )
                .child(
                    div()
                        .tabular()
                        .text_color(colours.text_2)
                        .child(text!(id = ("family-count", family as usize), count)),
                ),
        )
        .child(
            div()
                .id(name)
                .role(Role::List)
                .aria_label(t(cx, name))
                .flex()
                .flex_wrap()
                .gap(px(space::S4))
                .children(chips),
        )
}

/// What the offer says below its question: what to do in Windows Settings.
pub fn steps(window: &Window, cx: &App) -> impl IntoElement {
    let colours = Theme::of(cx).colours;
    let page = DefaultApp::page(cx);
    let steps: &[&str] = match page {
        Page::Own => &["offer-step-own", "offer-step-type", "offer-step-back"],
        Page::General => &[
            "offer-step-general",
            "offer-step-search",
            "offer-step-type",
            "offer-step-back",
        ],
    };
    let list = steps.iter().enumerate().map(|(place, step)| {
        let (number, step) = (format!("{}.", place + 1), t(cx, step));
        div()
            .id(("offer-step", place))
            .role(Role::ListItem)
            .aria_label(format!("{number} {step}"))
            .flex()
            .gap(px(space::S4))
            .child(div().flex_none().w(px(space::S16)).child(number))
            .child(div().flex_1().min_w_0().child(step))
    });
    let is_low = window.viewport_size().height < px(LOW);
    div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(space::S16))
        .child(
            div()
                .id("offer-steps")
                .role(Role::List)
                .flex()
                .flex_col()
                .gap(px(space::S4))
                .children(list),
        )
        .when(!is_low, |steps| steps.child(drawing(page, cx)))
        .child(
            div()
                .text(CAPTION)
                .text_color(colours.text_2)
                .child(text!(t(cx, "offer-once"))),
        )
}

/// What to look for in Windows Settings. It is not a copy of it.
fn drawing(page: Page, cx: &App) -> impl IntoElement {
    let colours = Theme::of(cx).colours;
    let (name, has_search) = match page {
        Page::Own => ("offer-drawing", false),
        Page::General => ("offer-drawing-general", true),
    };
    let outline = |element: Div| {
        element
            .border_1()
            .border_color(colours.line_strong)
            .rounded(px(radius::CONTROL))
    };
    let button = outline(div())
        .px(px(space::S12))
        .py(px(space::S4))
        .bg(colours.raised)
        .text(CAPTION)
        .whitespace_nowrap()
        .child(t(cx, "offer-set-default"));
    div()
        .id("offer-drawing")
        .role(Role::Image)
        .aria_label(t(cx, name))
        .flex()
        .flex_col()
        .gap(px(space::S8))
        .p(px(space::S12))
        .border_1()
        .border_color(colours.line)
        .rounded(px(radius::CONTROL))
        .bg(colours.surface)
        .when(has_search, |drawing| {
            drawing.child(
                outline(div())
                    .flex()
                    .items_center()
                    .h(px(DRAWN))
                    .px(px(space::S8))
                    .text(CAPTION)
                    .child("Leview"),
            )
        })
        .child(
            div()
                .flex()
                .items_center()
                .gap(px(space::S12))
                .child(
                    div()
                        .flex_none()
                        .size(px(DRAWN))
                        .rounded(px(radius::CONTROL))
                        .bg(colours.pressed),
                )
                .child(div().flex_1().text(STRONG).child("Leview"))
                .child(
                    // The mark of what has to be pressed.
                    div()
                        .flex_none()
                        .p(px(space::S2))
                        .border(px(space::S2))
                        .border_color(colours.text)
                        .rounded(px(radius::PANEL))
                        .child(button),
                ),
        )
}

/// How it was left, when the user comes back.
pub fn outcome(defaults: &Defaults, cx: &App) -> impl IntoElement {
    let colours = Theme::of(cx).colours;
    let rows = FAMILIES.into_iter().map(|(family, image, name)| {
        let share = share(defaults, family);
        let state = match share.ours {
            0 => t(cx, "offer-other"),
            _ if share.is_everything() => t(cx, "offer-ours"),
            _ => count(share, cx),
        };
        let name = t(cx, name);
        let (mark, mark_colour, colour) = if share.is_everything() {
            (Icon::Check, colours.success, colours.text)
        } else {
            (Icon::Minus, colours.text_2, colours.text_2)
        };
        div()
            .id(("offer-family", family as usize))
            .role(Role::ListItem)
            .aria_label(format!("{name}: {state}"))
            .flex()
            .items_center()
            .gap(px(space::S12))
            .min_h(px(ROW))
            .child(icon(image, size::ICON, colours.text))
            .child(div().flex_1().child(name))
            .child(
                div()
                    .flex()
                    .items_center()
                    .gap(px(space::S8))
                    .text_color(colour)
                    .child(icon(mark, FAMILY_ICON, mark_colour))
                    .child(state),
            )
    });
    div()
        .flex()
        .flex_none()
        .flex_col()
        .gap(px(space::S16))
        .child(
            div()
                .id("offer-outcome")
                .role(Role::List)
                .flex()
                .flex_col()
                .children(rows),
        )
        .when(!is_everything(defaults), |outcome| {
            outcome.child(
                div()
                    .text_color(colours.text_2)
                    .child(text!(t(cx, "offer-later"))),
            )
        })
}
