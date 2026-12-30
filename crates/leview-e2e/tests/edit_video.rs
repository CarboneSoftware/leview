//! The editor of a video (FR-29, FR-30), with the real player and the real FFmpeg, from copies of the samples. Each picture
//! of the film of a minute has its number in white squares, from the smallest bit, so it is known which one is on screen
//! and which ones are in what was saved.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

mod common;
#[path = "common/trim.rs"]
mod trim;

use std::ffi::c_void;
use std::fs;
use std::path::Path;
use std::process::Command;
use std::thread::sleep;
use std::time::{Duration, Instant};

use common::expected;
use leview_e2e::{Leview, Picture};
use trim::{
    Media, choose_part, end_ffmpeg, ffmpeg_of, has, name, probe, said_in_dialog, seconds_at, set,
    tool, tracks, trimmed, wait_for_name, wait_for_title, wait_until_enabled, wait_until_gone,
};
use uiautomation::patterns::UIRangeValuePattern;
use windows::Win32::Foundation::{HWND, LPARAM, WPARAM};
use windows::Win32::UI::WindowsAndMessaging::{SMTO_NORMAL, SendMessageTimeoutW, WM_NULL};

const FILM: &str = "video/keyframes-10s.mp4";
/// Long enough to do something while it is saved with an exact cut.
const HEAVY: &str = "video/counter-1080p60.mp4";
/// The numbered samples: their size, their pictures in a second, and the bits of the number with the side of each square.
const SIZE: [usize; 2] = [320, 180];
const RATE: f64 = 25.0;
const BITS: usize = 11;
const SIDE: usize = 24;

/// The number of the picture that is on screen, turned so many quarters clockwise.
fn shown(leview: &Leview, quarters: usize) -> Option<usize> {
    let picture = Picture::of(&leview.find("video").ok()?).ok()?;
    let area = picture.size().map(f64::from);
    let own = SIZE.map(|side| side as f64);
    let turned = if quarters.is_multiple_of(2) {
        own
    } else {
        [own[1], own[0]]
    };
    let scale = (area[0] / turned[0]).min(area[1] / turned[1]);
    let corner = [0, 1].map(|axis| (area[axis] - turned[axis] * scale) / 2.0);
    let at = |x: f64, y: f64| {
        let [x, y] = match quarters % 4 {
            0 => [x, y],
            1 => [own[1] - y, x],
            2 => [own[0] - x, own[1] - y],
            _ => [y, own[0] - x],
        };
        let point = [corner[0] + x * scale, corner[1] + y * scale].map(|side| side as u32);
        picture.at(point[0], point[1])
    };
    // Between the squares and the number there is only the background, which is not black: without it, it is not the film.
    let [r, g, b] = at(300.0, 60.0)?;
    if r.abs_diff(0x20) > 12 || g.abs_diff(0x30) > 12 || b.abs_diff(0x40) > 12 {
        return None;
    }
    (0..BITS).try_fold(0, |number, bit| {
        let [r, ..] = at((bit * SIDE + SIDE / 2) as f64, SIDE as f64 / 2.0)?;
        Some(number | usize::from(r > 128) << bit)
    })
}

#[track_caller]
fn wait_for_picture(leview: &Leview, quarters: usize, wanted: usize) {
    let mut last = None;
    let there = leview.wait_for(&format!("the picture {wanted}"), || {
        last = shown(leview, quarters);
        last?.abs_diff(wanted).le(&1).then_some(())
    });
    if let Err(error) = there {
        panic!("it is {last:?}\n{error}");
    }
}

/// How the picture of a file is turned, in degrees clockwise.
fn turned(path: &Path) -> i64 {
    let told = probe(path);
    let sides = told["streams"][0]["side_data_list"].as_array().cloned();
    let turn = sides
        .unwrap_or_default()
        .iter()
        .find_map(|side| side["rotation"].as_i64());
    (-turn.unwrap_or(0)).rem_euclid(360)
}

/// The numbers of all the pictures that a player would show of a numbered file.
fn numbers(path: &Path) -> Vec<usize> {
    let output = Command::new(tool("ffmpeg.exe"))
        .args(["-v", "error", "-nostdin", "-noautorotate", "-i"])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-fps_mode",
            "passthrough",
            "-f",
            "rawvideo",
        ])
        .args(["-pix_fmt", "gray", "-"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let [width, height] = SIZE;
    let number = |picture: &[u8]| {
        (0..BITS)
            .filter(|bit| picture[SIDE / 2 * width + bit * SIDE + SIDE / 2] > 128)
            .map(|bit| 1 << bit)
            .sum()
    };
    let pictures = output.stdout.chunks_exact(width * height);
    pictures.map(number).collect()
}

/// Drags a handle of the timeline to a second with the pointer. The first one ends where the part begins, and the last one
/// begins where it ends.
fn drag(leview: &Leview, id: &str, seconds: f64) {
    let bounds = |id: &str| leview.find(id).unwrap().get_bounding_rectangle().unwrap();
    let (first, last) = (bounds("trim-start"), bounds("trim-end"));
    let at = |id: &str| seconds_at(leview, id).unwrap();
    let long = f64::from(last.get_left() - first.get_right());
    let second = long / (at("trim-end") - at("trim-start"));
    let handle = bounds(id);
    let width = f64::from(handle.get_right() - handle.get_left());
    let part = 0.5 + (seconds - at(id)) * second / width;
    leview.drag_in(id, [0.5, 0.5], [part, 0.5]).unwrap();
}

/// FR-29/AC-1, with the pointer.
#[test]
fn a_part_is_chosen_with_the_pointer_and_played_before_saving() {
    let film = Media::of(FILM, "Bay.mp4");
    let leview = film.edit();
    drag(&leview, "trim-start", 12.0);
    drag(&leview, "trim-end", 25.0);
    let [start, end] = ["trim-start", "trim-end"].map(|id| seconds_at(&leview, id).unwrap());
    assert!(
        (start - 12.0).abs() < 0.3 && (end - 25.0).abs() < 0.3,
        "{start} – {end}"
    );
    // The picture is the one where the handle was left.
    wait_for_picture(&leview, 0, (end * RATE) as usize);
    let length = leview.find("trim-selected").unwrap().get_name().unwrap();
    let length: f64 = length
        .rsplit(':')
        .next()
        .unwrap()
        .replace(',', ".")
        .parse()
        .unwrap();
    assert!((length - (end - start)).abs() < 0.11, "{length} s");

    // Where playback is, with the buttons.
    set(&leview, "trim-position", 14.0);
    leview.click("trim-start-here").unwrap();
    set(&leview, "trim-position", 16.0);
    leview.click("trim-end-here").unwrap();
    let said = expected(
        "Tramo: 0:14,0 – 0:16,0, 0:02,0",
        "Selected: 0:14.0 – 0:16.0, 0:02.0",
    );
    leview
        .wait_for(said, || {
            let name = leview.find("trim-selected").ok()?.get_name().ok()?;
            // The mark of the decimals is that of the region of Windows.
            (name.replace('.', ",") == said.replace('.', ",")).then_some(())
        })
        .unwrap();
    let play = expected("Reproducir el tramo", "Play selection");
    set(&leview, "trim-position", 40.0);
    leview.click("trim-play").unwrap();
    wait_for_name(
        &leview,
        "trim-play",
        expected("Reproduciendo el tramo", "Playing selection"),
    );
    wait_for_name(&leview, "trim-play", play);
    // It goes on at its end, stopped.
    for _ in 0..2 {
        wait_for_picture(&leview, 0, 400);
        assert_eq!(name(&leview, "play"), expected("Reproducir", "Play"));
        assert!((seconds_at(&leview, "trim-position").unwrap() - 16.0).abs() < 0.06);
        sleep(Duration::from_millis(700));
    }
    film.is_alone();
}

/// FR-29/AC-2 and P17/AC-1. The result is then in the player.
#[test]
fn a_quick_cut_begins_where_it_was_said_and_has_all_that_was_chosen() {
    let film = Media::of(FILM, "Bay.mp4");
    let leview = film.edit();
    choose_part(&leview);
    let before = leview.find("trim-earlier").unwrap().get_name().unwrap();
    assert!(before.contains("0:10"), "{before}");
    leview.press("{ctrl}s").unwrap();
    let before = leview.find("film-earlier").unwrap().get_name().unwrap();
    assert!(
        before.contains("0:10") && before.contains("0:12"),
        "{before}"
    );
    leview.press("{enter}").unwrap();
    let copy = format!("{}.mp4", trimmed("Bay"));
    wait_for_title(&leview, &format!("{copy} - Leview"));
    wait_for_name(
        &leview,
        "file-notice",
        expected("Copia guardada", "Copy saved"),
    );
    leview.find("timeline").unwrap();
    assert_eq!(film.names(), [copy.as_str(), "Bay.mp4"]);
    assert!(film.is_intact());
    let copy = film.beside(&copy);
    let numbers = numbers(&copy);
    println!(
        "quick: from {:?} to {:?}, {}",
        numbers.first(),
        numbers.last(),
        numbers.len()
    );
    assert_eq!(numbers[0], 250);
    // A few more at the end do no harm.
    assert!((624..=634).contains(numbers.last().unwrap()));
    // Compressed pictures are not in the order in which they are seen, so some may be missing among those that are left over.
    let missing: Vec<_> = (250..628)
        .filter(|number| !numbers.contains(number))
        .collect();
    println!("missing: {missing:?}");
    assert!(missing.iter().all(|number| *number > 624), "{missing:?}");
    assert_eq!(tracks(&copy), tracks(&film.path));
    // It is the same picture and not another one like it.
    let first = |path: &Path, from: &str| packets(path, from, 100);
    assert_eq!(first(&copy, "0"), first(&film.path, "10"));
}

/// The bytes of the first pictures from a second on, as they are compressed.
fn packets(path: &Path, from: &str, count: usize) -> Vec<String> {
    let output = Command::new(tool("ffmpeg.exe"))
        .args(["-v", "error", "-nostdin", "-ss", from, "-i"])
        .arg(path)
        .args([
            "-map",
            "0:v:0",
            "-c",
            "copy",
            "-frames:v",
            &count.to_string(),
        ])
        .args(["-f", "framemd5", "-"])
        .output()
        .unwrap();
    assert!(output.status.success(), "{output:?}");
    let text = String::from_utf8(output.stdout).unwrap();
    let lines = text.lines().filter(|line| !line.starts_with('#'));
    lines
        .map(|line| line.rsplit(' ').next().unwrap().to_owned())
        .collect()
}

/// FR-29/AC-3.
#[test]
fn an_exact_cut_has_only_what_was_chosen() {
    let film = Media::of(FILM, "Bay.mp4");
    let leview = film.edit();
    choose_part(&leview);
    leview.click("trim-exact").unwrap();
    wait_until_gone(&leview, "trim-earlier");
    leview.press("{ctrl}s").unwrap();
    leview.find("save-name").unwrap();
    assert!(!has(&leview, "film-earlier"));
    leview.invoke("dialog-accept").unwrap();
    let copy = format!("{}.mp4", trimmed("Bay"));
    wait_for_title(&leview, &format!("{copy} - Leview"));
    let numbers = numbers(&film.beside(&copy));
    println!(
        "exact: from {:?} to {:?}, {}",
        numbers.first(),
        numbers.last(),
        numbers.len()
    );
    assert!(numbers[0].abs_diff(300) <= 1);
    assert!(numbers.last().unwrap().abs_diff(624) <= 1);
    assert!(film.is_intact());
    // And that is what the player shows.
    leview
        .wait_for("one of its pictures", || {
            shown(&leview, 0).filter(|number| (300..626).contains(number))
        })
        .unwrap();
}

/// FR-29/AC-4.
#[test]
fn a_save_that_is_cancelled_leaves_the_editor_as_it_was() {
    let film = Media::of(HEAVY, "Bay.mp4");
    let leview = film.about_to_save_for_long();
    film.begin_long_save(&leview);
    let percent = || {
        let bar = leview.find("save-progress").ok()?;
        bar.get_pattern::<UIRangeValuePattern>()
            .ok()?
            .get_value()
            .ok()
    };
    let first = leview
        .wait_for("some progress", || percent().filter(|now| *now > 0.0))
        .unwrap();
    leview
        .wait_for("more progress", || percent().filter(|now| *now > first))
        .unwrap();
    leview.press("{esc}").unwrap();
    let said = expected(
        "Guardado cancelado. No quedó ningún archivo.",
        "Save cancelled. No file was left behind.",
    );
    wait_for_name(&leview, "file-notice", said);
    film.is_alone();
    assert_eq!(ffmpeg_of(&leview), None);
    assert_eq!(seconds_at(&leview, "trim-start"), Some(1.0));
    assert!(leview.find("edit-save").unwrap().is_enabled().unwrap());
}

/// FR-29/AC-5.
#[test]
fn the_tracks_are_kept_and_the_one_that_cannot_be_is_announced() {
    let film = Media::of("video/several-tracks.mkv", "Bay.mkv");
    let leview = film.edit();
    choose_part(&leview);
    leview.press("{ctrl}s").unwrap();
    leview.find("save-name").unwrap();
    let said = said_in_dialog(&leview);
    println!("{said}");
    let lost = expected("Una pista no se puede conservar", "One track can’t be kept");
    assert!(said.contains(lost), "{said}");
    // Nobody has to think that it is the picture of the video.
    assert!(said.contains(expected("portada", "cover")), "{said}");
    assert!(!leview.find("save-replace").unwrap().is_enabled().unwrap());
    leview.press("{enter}").unwrap();
    let copy = format!("{}.mkv", trimmed("Bay"));
    wait_for_title(&leview, &format!("{copy} - Leview"));
    let own = tracks(&film.path);
    assert_eq!(tracks(&film.beside(&copy)), own[..own.len() - 1]);
    assert!(film.is_intact());
}

/// FR-29/AC-6.
#[test]
fn an_flv_is_only_saved_as_a_copy_that_is_an_mp4() {
    let film = Media::of("video/keyframes-10s.flv", "Bay.flv");
    let leview = film.edit();
    choose_part(&leview);
    leview.press("{ctrl}s").unwrap();
    leview.find("save-name").unwrap();
    let said = said_in_dialog(&leview);
    println!("{said}");
    let format = expected(
        "La copia será MP4, porque Leview no puede escribir FLV. Por el mismo motivo no se puede reemplazar el original.",
        "The copy will be MP4, because Leview can’t write FLV. For the same reason the original can’t be replaced.",
    );
    assert!(said.contains(format), "{said}");
    assert!(!leview.find("save-replace").unwrap().is_enabled().unwrap());
    leview.press("{enter}").unwrap();
    let copy = format!("{}.mp4", trimmed("Bay"));
    wait_for_title(&leview, &format!("{copy} - Leview"));
    let copy = film.beside(&copy);
    let told = probe(&copy);
    assert!(
        told["format"]["format_name"]
            .as_str()
            .unwrap()
            .contains("mp4")
    );
    assert_eq!(tracks(&copy), tracks(&film.path));
    let numbers = numbers(&copy);
    assert!(
        numbers[0] <= 300 && *numbers.last().unwrap() >= 624,
        "{numbers:?}"
    );
    assert!(film.is_intact());
}

/// FR-29/AC-7.
#[test]
fn closing_during_a_save_asks_whether_to_wait_or_to_cancel() {
    let film = Media::of(HEAVY, "Bay.mp4");
    let mut leview = film.about_to_save_for_long();
    film.begin_long_save(&leview);
    leview.close().unwrap();
    leview.find("save-leave").unwrap();
    let said = said_in_dialog(&leview);
    assert!(
        said.contains(expected("Todavía se está guardando", "Still saving")),
        "{said}"
    );
    leview.invoke("save-leave").unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
    film.is_alone();
    drop(leview);

    let leview = film.about_to_save_for_long();
    film.begin_long_save(&leview);
    leview.close().unwrap();
    leview.find("save-leave").unwrap();
    // To wait is the main button.
    leview.press("{enter}").unwrap();
    wait_until_gone(&leview, "save-leave");
    let copy = format!("{}.mp4", trimmed("Bay"));
    let title = format!("{copy} - Leview");
    // It takes longer than what is waited for once.
    let done = (0..4).any(|_| leview.titled(&title).is_ok());
    assert!(done);
    assert!(film.is_intact());
    assert_eq!(film.names().len(), 2, "{:?}", film.names());
}

/// FR-29/AC-8. Only the `ffmpeg.exe` of this Leview is ended.
#[test]
fn a_save_that_fails_says_so_and_can_be_tried_again() {
    let film = Media::of(HEAVY, "Bay.mp4");
    let leview = film.about_to_save_for_long();
    film.begin_long_save(&leview);
    end_ffmpeg(&leview);
    wait_until_gone(&leview, "save-progress");
    let said = said_in_dialog(&leview);
    println!("{said}");
    let title = expected("El video no se guardó", "The video wasn’t saved");
    let why = expected(
        "Leview no pudo escribir el archivo.",
        "Leview couldn’t write the file.",
    );
    assert!(said.contains(title) && said.contains(why), "{said}");
    film.is_alone();
    leview.press("{esc}").unwrap();
    wait_until_gone(&leview, "dialog");
    assert_eq!(seconds_at(&leview, "trim-start"), Some(1.0));
}

/// FR-30, P17/AC-4 and BR-01: turned and without sound in the editor, in the file that takes the place of the original, and
/// in the player.
#[test]
fn a_video_is_replaced_by_itself_turned_and_without_sound() {
    let film = Media::of(FILM, "Bay.mp4");
    let pictures = packets(&film.path, "0", 1500);
    let leview = film.edit();
    set(&leview, "trim-position", 20.0);
    leview.click("turn-right").unwrap();
    wait_for_picture(&leview, 1, 500);
    leview.click("turn-right").unwrap();
    wait_for_picture(&leview, 2, 500);
    leview.press("{ctrl}z").unwrap();
    wait_for_picture(&leview, 1, 500);
    leview.toggle("trim-mute").unwrap();
    leview.press("{ctrl}s").unwrap();
    leview.find("save-name").unwrap();
    leview.click("save-replace").unwrap();
    let question = expected("¿Reemplazar Bay.mp4?", "Replace Bay.mp4?");
    wait_for_name(&leview, "dialog", question);
    assert!(film.is_intact());
    leview.click("dialog-accept").unwrap();
    let said = expected("Se reemplazó Bay.mp4", "Bay.mp4 was replaced");
    wait_for_name(&leview, "file-notice", said);
    assert_eq!(film.names(), ["Bay.mp4"]);
    assert_eq!(tracks(&film.path), ["video h264"]);
    assert_eq!(turned(&film.path), 90);
    assert_eq!(packets(&film.path, "0", 1500), pictures);
    leview
        .wait_for("the turned picture in the player", || shown(&leview, 1))
        .unwrap();
}

/// The player had let go of the video to replace it.
#[test]
fn a_replacement_that_is_cancelled_gives_the_video_back() {
    let film = Media::of(HEAVY, "Bay.mp4");
    let leview = film.about_to_save_for_long();
    leview.invoke("save-replace").unwrap();
    wait_for_name(
        &leview,
        "dialog",
        expected("¿Reemplazar Bay.mp4?", "Replace Bay.mp4?"),
    );
    // Without a confirmation nothing happens.
    leview.press("{esc}").unwrap();
    leview.find("save-name").unwrap();
    film.is_alone();
    leview.invoke("save-replace").unwrap();
    wait_for_name(
        &leview,
        "dialog",
        expected("¿Reemplazar Bay.mp4?", "Replace Bay.mp4?"),
    );
    film.begin_long_save(&leview);
    leview.press("{esc}").unwrap();
    leview.find("file-notice").unwrap();
    film.is_alone();
    wait_until_enabled(&leview, "trim-start-here");
    assert_eq!(name(&leview, "play"), expected("Reproducir", "Play"));
    // It plays again, which is seen in its picture.
    let look = || Picture::of(&leview.find("video").unwrap()).unwrap();
    let is_black = |picture: &Picture| {
        let [width, height] = picture.size();
        picture.count(0) > (width * height) as usize * 9 / 10
    };
    leview
        .wait_for("the picture", || (!is_black(&look())).then_some(()))
        .unwrap();
    let before = seconds_at(&leview, "trim-position").unwrap();
    leview.press(" ").unwrap();
    leview
        .wait_for("playback", || {
            (seconds_at(&leview, "trim-position")? > before + 0.5).then_some(())
        })
        .unwrap();
}

/// FR-45 and P17/AC-6, without the pointer.
#[test]
fn a_part_is_saved_with_the_keyboard_in_a_few_steps() {
    let film = Media::of(FILM, "-y it's 100% & \u{1F3AC}.mp4");
    let leview = Leview::start(&[&film.path]).unwrap();
    wait_until_enabled(&leview, "edit");
    let mut steps = 0;
    let mut press = |keys: &str| {
        leview.press(keys).unwrap();
        steps += 1;
    };
    // Playback is somewhere after the beginning, which is what is cut.
    leview
        .wait_for("two seconds", || (shown(&leview, 0)? > 50).then_some(()))
        .unwrap();
    press("e");
    leview.find("trim-start").unwrap();
    wait_until_enabled(&leview, "trim-start-here");
    // Tab goes over everything, in the order in which it is seen.
    let mut seen = Vec::new();
    while seen.last().map(String::as_str) != Some("trim-end-here") {
        leview.press("{tab}").unwrap();
        sleep(Duration::from_millis(60));
        let part = leview.focused().unwrap();
        assert!(!part.get_name().unwrap().is_empty());
        seen.push(part.get_automation_id().unwrap());
        assert!(seen.len() < 40, "{seen:?}");
        if seen.last().is_some_and(|id| id == "trim-start") {
            leview.press("{home}").unwrap();
            for _ in 0..3 {
                leview.press("{right}").unwrap();
            }
        }
    }
    println!("{seen:?}");
    for id in [
        "edit-leave",
        "turn-left",
        "turn-right",
        "trim-mute",
        "trim-start",
        "trim-end",
        "trim-position",
        "play",
        "trim-play",
        "trim-start-here",
    ] {
        assert!(seen.iter().any(|one| one == id), "{id} is not in {seen:?}");
    }
    assert!((seconds_at(&leview, "trim-start").unwrap() - 0.3).abs() < 0.001);
    let at = |wanted: f64| {
        leview
            .wait_for(&format!("the start at {wanted}"), || {
                ((seconds_at(&leview, "trim-start")? - wanted).abs() < 0.001).then_some(())
            })
            .unwrap();
    };
    leview.press("{ctrl}z").unwrap();
    leview.press("{ctrl}z").unwrap();
    leview.press("{ctrl}z").unwrap();
    at(0.0);
    leview.press("{ctrl}y").unwrap();
    leview.press("{ctrl}y").unwrap();
    leview.press("{ctrl}y").unwrap();
    at(0.3);
    // The short way: E, the button, Ctrl+S and Enter.
    leview.invoke("trim-start-here").unwrap();
    press("{ctrl}s");
    leview.find("save-name").unwrap();
    press("{enter}");
    let copy = format!("{}.mp4", trimmed("-y it's 100% & \u{1F3AC}"));
    wait_for_title(&leview, &format!("{copy} - Leview"));
    assert_eq!(film.names().len(), 2);
    assert!(film.is_intact() && film.beside(&copy).exists());
    // With the button that marks the start.
    assert!(steps < 8, "{steps}");
}

/// The least window, in both languages: nothing of the bars is out of it, and what is chosen is over the picture.
#[test]
fn everything_is_inside_the_narrowest_window() {
    let film = Media::of(FILM, "Bay.mp4");
    let mut outside = Vec::new();
    for language in ["es", "en"] {
        let settings = format!(
            r#"{{"version":1,"background":false,"volume":0,"default_app_offer_done":true,"language":"{language}"}}"#
        );
        let leview = film.edit_with(Leview::start_with_settings(&[&film.path], &settings).unwrap());
        choose_part(&leview);
        let own = ["turn-left", "turn-right", "trim-mute"];
        let out = trim::outside(&leview, &own, || wait_for_picture(&leview, 0, 625));
        outside.extend(out.iter().map(|one| format!("in {language}, {one}")));
    }
    assert!(outside.is_empty(), "{outside:#?}");
}

/// NFR-09: the window goes on answering while every core compresses.
#[test]
fn leview_answers_during_an_exact_cut() {
    let film = Media::of(HEAVY, "Bay.mp4");
    let leview = film.edit_with(Leview::start_optimised(&[&film.path]).unwrap());
    set(&leview, "trim-start", 1.0);
    leview.click("trim-exact").unwrap();
    leview.press("{ctrl}s").unwrap();
    leview.find("save-name").unwrap();
    film.begin_long_save(&leview);
    let window: isize = leview
        .window()
        .unwrap()
        .get_native_window_handle()
        .unwrap()
        .into();
    let mut waits = Vec::new();
    for _ in 0..100 {
        waits.push(answer(HWND(window as *mut c_void)));
        sleep(Duration::from_millis(20));
    }
    assert!(has(&leview, "save-progress"), "it had already ended");
    waits.sort();
    println!("half in {:?}, the slowest {:?}", waits[50], waits[99]);
    assert!(waits[99] < Duration::from_millis(100), "{:?}", waits[99]);
    leview.press("{esc}").unwrap();
    leview.find("file-notice").unwrap();
    film.is_alone();
}

/// How long the thread of a window takes to answer a message that does nothing.
fn answer(window: HWND) -> Duration {
    let since = Instant::now();
    #[expect(unsafe_code, reason = "Windows has no other way to ask it")]
    // SAFETY: the message has no data, and a window that is gone only makes it fail.
    let answered = unsafe {
        SendMessageTimeoutW(
            window,
            WM_NULL,
            WPARAM(0),
            LPARAM(0),
            SMTO_NORMAL,
            5_000,
            None,
        )
    };
    assert_ne!(answered.0, 0, "it does not answer");
    since.elapsed()
}

/// FR-30 with a cut.
#[test]
fn a_part_is_saved_turned_and_without_sound() {
    let film = Media::of(FILM, "Bay.mp4");
    let leview = film.edit();
    choose_part(&leview);
    leview.click("trim-exact").unwrap();
    leview.invoke("turn-left").unwrap();
    leview.toggle("trim-mute").unwrap();
    leview.press("{ctrl}s").unwrap();
    leview.find("save-name").unwrap();
    leview.press("{enter}").unwrap();
    let copy = format!("{}.mp4", trimmed("Bay"));
    wait_for_title(&leview, &format!("{copy} - Leview"));
    leview
        .wait_for("one of its pictures, turned", || {
            shown(&leview, 3).filter(|number| (299..626).contains(number))
        })
        .unwrap();
    assert_eq!(tracks(&film.beside(&copy)), ["video h264"]);
    assert!(film.is_intact());
}

/// P17/AC-5. That nothing reads what it names is in the tests of the workers.
#[test]
fn a_playlist_with_the_name_of_a_video_is_not_edited() {
    let film = Media::of(FILM, "inside.mp4");
    let list = film.beside("Bay.mp4");
    let path = film.path.display();
    fs::write(&list, format!("#EXTM3U\n#EXTINF:60,Bay\n{path}\n")).unwrap();
    let leview = Leview::start(&[&list]).unwrap();
    sleep(Duration::from_secs(3));
    leview.press("e").unwrap();
    sleep(Duration::from_secs(1));
    assert!(!has(&leview, "trim-start") && !has(&leview, "timeline"));
    assert!(film.is_intact());
}
