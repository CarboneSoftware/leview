//! The window of the third-party licences (FR-46), which has hundreds of components and texts of thousands of lines: it opens
//! at once, and the keyboard goes through it without waiting.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

mod common;

use std::fs;
use std::num::NonZeroIsize;
use std::path::{Path, PathBuf};
use std::thread::sleep;
use std::time::{Duration, Instant};

use common::expected;
use leview_e2e::{Leview, Picture};
use leview_win::window::answer_time;
use serde_json::Value;
use uiautomation::UIElement;
use uiautomation::patterns::UIInvokePattern;

/// The longest that a key may take to be answered (NFR-03 asks for 100 ms), with the time that asking takes.
const SOON: Duration = Duration::from_millis(100);
const LIMIT: Duration = Duration::from_secs(10);

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// The name and version of each component, and how long its texts are.
fn components() -> Vec<(String, usize)> {
    let list = fs::read_to_string(root().join("crates/leview/assets/licences.json")).unwrap();
    let list: Value = serde_json::from_str(&list).unwrap();
    let texts = list["texts"].as_array().unwrap();
    let length = |place: &Value| {
        let place = usize::try_from(place.as_u64().unwrap()).unwrap();
        texts[place].as_str().unwrap().len()
    };
    let components = list["components"].as_array().unwrap().iter();
    components
        .map(|it| {
            let text = |key: &str| it[key].as_str().unwrap();
            let long = it["texts"].as_array().unwrap().iter().map(length).sum();
            (format!("{} {}", text("name"), text("version")), long)
        })
        .collect()
}

/// Presses keys and says the longest that the window has been without answering since then. A message that asks for nothing
/// goes before the keys, so it is asked many times.
fn press(leview: &Leview, window: &UIElement, keys: &str) -> Duration {
    const WATCHED: Duration = Duration::from_millis(400);
    let handle: isize = window.get_native_window_handle().unwrap().into();
    let handle = NonZeroIsize::new(handle).unwrap();
    leview.press(keys).unwrap();
    let start = Instant::now();
    let mut longest = Duration::ZERO;
    while start.elapsed() < WATCHED {
        longest = longest.max(answer_time(handle, LIMIT).unwrap());
        sleep(Duration::from_millis(1));
    }
    longest
}

#[track_caller]
fn is_soon(times: &[Duration], what: &str) {
    let longest = times.iter().max().unwrap();
    println!("{what}: {longest:?} at most");
    assert!(*longest < SOON, "{what}: {times:?}");
}

#[test]
fn the_licences_open_and_scroll_without_waiting() {
    let components = components();
    assert!(components.len() > 300, "{}", components.len());
    let nothing: [&str; 0] = [];
    let leview = Leview::start_optimised(&nothing).unwrap();
    leview.invoke("settings").unwrap();
    let title = expected("Configuración - Leview", "Settings - Leview");
    let window = leview.titled(title).unwrap();
    let button = leview.find_in(&window, "about-licences").unwrap();
    let button = button.get_pattern::<UIInvokePattern>().unwrap();
    let start = Instant::now();
    button.invoke().unwrap();
    let handle: isize = window.get_native_window_handle().unwrap().into();
    answer_time(NonZeroIsize::new(handle).unwrap(), LIMIT).unwrap();
    println!("the window answers {:?} after the press", start.elapsed());
    leview.find_in(&window, "licences-back").unwrap();
    println!("a screen reader finds it at {:?}", start.elapsed());
    assert!(start.elapsed() < Duration::from_secs(1));

    let pictures = root().join("target/licences");
    fs::create_dir_all(&pictures).unwrap();
    let save = |name: &str| {
        sleep(Duration::from_millis(300));
        let picture = Picture::of(&window).unwrap();
        picture.save(&pictures.join(format!("{name}.png"))).unwrap();
    };
    let is_at = |place: usize| {
        let name = &components[place].0;
        let arrived = leview.wait_for(name, || {
            let part = leview.focused().ok()?;
            let bounds = part.get_bounding_rectangle().ok()?;
            let whole = window.get_bounding_rectangle().ok()?;
            let is_seen =
                bounds.get_top() >= whole.get_top() && bounds.get_bottom() <= whole.get_bottom();
            (part.get_name().ok()? == *name && is_seen).then_some(())
        });
        let now = leview.focused().unwrap().get_name().unwrap();
        assert!(arrived.is_ok(), "at {now} and not at {name}");
    };
    let last = components.len() - 1;
    save("start");
    for _ in 0..10 {
        let part = leview.focused().unwrap();
        if part.get_automation_id().unwrap().starts_with("licence-") {
            break;
        }
        leview.press("{tab}").unwrap();
    }
    is_at(0);
    let times: Vec<_> = (0..5)
        .flat_map(|_| {
            let end = press(&leview, &window, "{end}");
            is_at(last);
            let home = press(&leview, &window, "{home}");
            is_at(0);
            [end, home]
        })
        .collect();
    is_soon(&times, "End and Home");
    press(&leview, &window, "{end}");
    save("end");
    press(&leview, &window, "{home}");
    let times: Vec<_> = (0..40)
        .map(|_| press(&leview, &window, "{pagedown}"))
        .collect();
    is_soon(&times, "Page Down");

    // The longest texts, each one open together with those before it.
    let mut longest: Vec<_> = (0..components.len()).collect();
    longest.sort_by_key(|place| std::cmp::Reverse(components[*place].1));
    for place in &longest[..4] {
        let (name, long) = &components[*place];
        press(&leview, &window, "{home}");
        for _ in 0..place / 20 {
            leview.press(&"{down}".repeat(20)).unwrap();
        }
        leview.press(&"{down}".repeat(place % 20)).unwrap();
        is_at(*place);
        let open = press(&leview, &window, "{enter}");
        println!("{name}, {long} letters: open in {open:?}");
        // It is read once and measured whole.
        assert!(open < Duration::from_millis(500), "{open:?}");
        save(&format!("text-{place}"));
        let times: Vec<_> = (0..20)
            .map(|_| press(&leview, &window, "{pagedown}"))
            .collect();
        is_soon(&times, "Page Down in it");
        let times = [
            press(&leview, &window, "{end}"),
            press(&leview, &window, "{home}"),
        ];
        is_soon(&times, "End and Home with it");
    }
    press(&leview, &window, "{end}");
    is_at(last);
}
