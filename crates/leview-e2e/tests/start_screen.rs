//! What a person does with the start screen: choose a file, drop one, or walk it with the keyboard.

mod common;

use std::thread::sleep;
use std::time::Duration;

use common::expected;
use leview_e2e::Leview;
use uiautomation::types::ControlType;

const NO_ARGS: [&str; 0] = [];

/// The colour of the focus ring, which is that of the text, in light and in dark.
const RING: [u32; 2] = [0x1A1A1A, 0xF3F3F3];

fn assert_shows_the_error_of(leview: &Leview, file: &str) -> anyhow::Result<()> {
    let title = format!("{file} - Leview");
    leview.wait_for("the name of the file in the title", || {
        let name = leview.window().ok()?.get_name().ok()?;
        (name == title).then_some(())
    })?;
    assert_eq!(
        leview.find("file-error")?.get_name()?,
        expected(
            "Leview no puede abrir este formato",
            "Leview can’t open this format"
        )
    );
    // Still one window: the start screen became the view of the file.
    assert_eq!(leview.window_count()?, 1);
    Ok(())
}

fn ring_pixels(leview: &Leview, id: &str) -> anyhow::Result<usize> {
    RING.iter()
        .map(|colour| leview.count_around(id, *colour))
        .sum()
}

#[test]
fn a_file_chosen_with_ctrl_o_is_shown_in_the_same_window() {
    let leview = Leview::start(&NO_ARGS).unwrap();
    leview.find("open").unwrap();
    let file = leview.new_file("Año nuevo.prproj").unwrap();
    leview.press("{Ctrl}o").unwrap();
    leview.choose(&file).unwrap();
    assert_shows_the_error_of(&leview, "Año nuevo.prproj").unwrap();
}

#[test]
fn a_file_chosen_with_the_open_button_is_shown_in_the_same_window() {
    let leview = Leview::start(&NO_ARGS).unwrap();
    let file = leview.new_file("Studio session.prproj").unwrap();
    leview.click("open").unwrap();
    leview.choose(&file).unwrap();
    assert_shows_the_error_of(&leview, "Studio session.prproj").unwrap();
}

#[test]
fn a_dropped_file_is_shown_in_the_same_window() {
    let leview = Leview::start(&NO_ARGS).unwrap();
    let file = leview.new_file("Studio session.prproj").unwrap();
    leview
        .drop_files(&[&file], "open", || {
            leview.find_named(expected("Suelta para abrir", "Drop to open"))?;
            Ok(())
        })
        .unwrap();
    assert_shows_the_error_of(&leview, "Studio session.prproj").unwrap();
}

#[test]
fn tab_gives_each_control_the_ring_and_its_role_and_name_are_known() {
    let leview = Leview::start(&NO_ARGS).unwrap();
    // The ring is only for the keyboard, and Windows repeats the moves of a pointer that rests on a window
    // button. Leave it on a control where it does not, and let that move pass before the first key.
    leview.hover("open").unwrap();
    sleep(Duration::from_millis(500));
    let controls = [
        ("settings", expected("Configuración", "Settings")),
        ("open", expected("Abrir…", "Open…")),
        ("window-minimise", expected("Minimizar", "Minimize")),
        ("window-maximise", expected("Maximizar", "Maximize")),
        ("window-close", expected("Cerrar", "Close")),
        ("settings", expected("Configuración", "Settings")),
    ];
    for (id, name) in controls {
        let before = ring_pixels(&leview, id).unwrap();
        leview.press("{Tab}").unwrap();
        leview
            .wait_for(id, || {
                let focused = leview.focused().ok()?;
                (focused.get_automation_id().ok()? == id).then_some(())
            })
            .unwrap();
        let control = leview.focused().unwrap();
        assert_eq!(control.get_control_type().unwrap(), ControlType::Button);
        assert_eq!(control.get_name().unwrap(), name);
        leview
            .wait_for(&format!("the focus ring of {id}"), || {
                let now = ring_pixels(&leview, id).ok()?;
                (now > before + 100).then_some(())
            })
            .unwrap();
    }
}

#[test]
fn a_long_name_fits_in_the_smallest_window() {
    let name =
        "Una_grabacion_de_la_sesion_de_estudio_del_ano_pasado_version_final_definitiva_2.prproj";
    let leview = Leview::start(&[format!(r"C:\Leview tests\{name}")]).unwrap();
    leview.find("file-error").unwrap();
    leview.resize(100.0, 100.0).unwrap();
    sleep(Duration::from_millis(500));
    // Windows counts an invisible border as part of the window. The close button touches the visible edge.
    let window = leview.window().unwrap().get_bounding_rectangle().unwrap();
    let close = leview.find("window-close").unwrap();
    let right = close.get_bounding_rectangle().unwrap().get_right();
    let left = window.get_left() + (window.get_right() - right);
    for part in leview.parts_of("file-error").unwrap() {
        let bounds = part.get_bounding_rectangle().unwrap();
        assert!(
            bounds.get_left() >= left && bounds.get_right() <= right,
            "{:?} {bounds:?} is outside {left}..{right}",
            part.get_name()
        );
    }
}
