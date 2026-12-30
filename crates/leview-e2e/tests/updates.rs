//! The updates (FR-43, FR-44), with nobody at the computer. They come from this computer.
//!
//! The ignored tests have real installers: they install, update and uninstall the trial of `cargo xtask update-trial`, which is
//! another program than Leview. They are run apart:
//! `cargo test -p leview-e2e --test updates -- --ignored --test-threads=1`. The others install nothing.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

mod common;

use std::fs::{self, OpenOptions};
use std::os::windows::fs::OpenOptionsExt;
use std::path::{Path, PathBuf};
use std::sync::atomic::{AtomicBool, Ordering};
use std::thread;
use std::time::Duration;

use common::expected;
use leview_core::update::Version;
use leview_e2e::updates::{Case, InstalledTrial, UpdateServer, trial_installers, trials};
use leview_e2e::{IN_BACKGROUND, Leview, SILENT};
use leview_win::process::{children, is_running};
use leview_win::recycle::TrialFolder;
use uiautomation::UIElement;
use uiautomation::patterns::{
    UIInvokePattern, UIRangeValuePattern, UITogglePattern, UIValuePattern,
};

const FILM: &str = "Film.mkv";
const PHOTO: &str = "a.png";
const SONGS: [&str; 3] = ["01 Costa sur.mp3", "02 Sal.flac", "03 Bruma.ogg"];

/// Copies of samples in a folder of their own.
fn samples() -> TrialFolder {
    let folder = TrialFolder::new("e2e-updates").unwrap();
    let samples = Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/fixtures");
    for (sample, name) in [
        ("image/chart.png", PHOTO),
        ("video/long-90min.mkv", FILM),
        ("music/01 Costa sur.mp3", SONGS[0]),
        ("music/02 Sal en las ventanas.flac", SONGS[1]),
        ("music/03 Bruma.ogg", SONGS[2]),
    ] {
        fs::copy(samples.join(sample), folder.path().join(name)).unwrap();
    }
    folder
}

/// Waits until a worker waits for the next image: it runs the program that the installer replaces.
#[track_caller]
fn wait_for_spare(leview: &Leview) {
    leview.wait_for_event("spare_started", 1).unwrap();
    let workers = children(leview.process()).unwrap();
    assert!(workers.into_iter().any(is_running));
}

/// Offers the newest trial.
fn serve(case: Case) -> UpdateServer {
    let newest = trial_installers().unwrap().pop().unwrap();
    UpdateServer::start(&newest, case).unwrap()
}

/// The program that the newest installer has, which is the last one that was built.
fn newest_program() -> Vec<u8> {
    fs::read(trials().join("files/leview.exe")).unwrap()
}

fn titled(leview: &Leview, file: &str) -> UIElement {
    leview.titled(&format!("{file} - Leview")).unwrap()
}

fn invoke(leview: &Leview, window: &UIElement, id: &str) {
    let button = leview.find_in(window, id).unwrap();
    let button = button.get_pattern::<UIInvokePattern>().unwrap();
    button.invoke().unwrap();
}

/// The second where it is.
fn elapsed(leview: &Leview, window: &UIElement) -> Option<u64> {
    let timeline = leview.find_in(window, "timeline").ok()?;
    let text = timeline.get_pattern::<UIValuePattern>().ok()?;
    let text = text.get_value().ok()?;
    let clock = text.rsplit(' ').next()?;
    clock.split(':').try_fold(0, |total, part| {
        Some(total * 60 + part.parse::<u64>().ok()?)
    })
}

#[track_caller]
fn wait_for_paused(leview: &Leview, window: &UIElement) {
    let play = expected("Reproducir", "Play");
    let is_paused = leview.wait_for("a player that waits", || {
        (leview.find_in(window, "play").ok()?.get_name().ok()? == play).then_some(())
    });
    is_paused.unwrap();
}

/// The text of the notice over the file.
fn said(leview: &Leview) -> String {
    leview.find("file-notice").unwrap();
    let parts = leview.parts_of("file-notice").unwrap();
    let texts = parts.iter().filter_map(|part| part.get_name().ok());
    let known = [discarded(), failed(), not_installed()];
    let found = texts.filter(|text| known.contains(&text.as_str()));
    let mut found: Vec<_> = found.collect();
    found.dedup();
    assert_eq!(found.len(), 1, "{found:?}");
    found.remove(0)
}

fn discarded() -> &'static str {
    expected(
        "La actualización se descartó porque no se pudo verificar. Leview sigue funcionando como antes.",
        "The update was discarded because it couldn’t be verified. Leview keeps working as before.",
    )
}

fn failed() -> &'static str {
    expected(
        "No se pudo descargar la actualización. Leview sigue funcionando como antes.",
        "The update couldn’t be downloaded. Leview keeps working as before.",
    )
}

fn not_installed() -> &'static str {
    expected(
        "No se pudo instalar la actualización. Leview sigue funcionando como antes.",
        "The update couldn’t be installed. Leview keeps working as before.",
    )
}

/// What the user is told of each wrong update.
fn refusal(case: Case) -> &'static str {
    match case {
        Case::Cut | Case::Redirect => failed(),
        _ => discarded(),
    }
}

/// A newer version that has nothing to install, for the tests without installers.
fn serve_nothing(folder: &TrialFolder, case: Case) -> UpdateServer {
    let installer = folder.path().join("Leview-update-trial-9.2.0-setup.exe");
    fs::write(&installer, vec![7; 200_000]).unwrap();
    UpdateServer::start(&installer, case).unwrap()
}

fn open_settings(leview: &Leview, window: &UIElement) -> UIElement {
    invoke(leview, window, "settings");
    let settings = titled(leview, expected("Configuración", "Settings"));
    // Its section may be out of view, where a press does nothing. The keyboard brings it into view.
    settings.set_focus().unwrap();
    let is_there = (0..40).any(|_| {
        leview.press("{Tab}").unwrap();
        let focused = leview.focused().unwrap();
        focused.get_automation_id().unwrap() == "update-daily"
    });
    assert!(is_there);
    settings
}

/// Waits until the settings say this of the updates.
#[track_caller]
fn wait_for_status(leview: &Leview, settings: &UIElement, text: &str) {
    let has_it = leview.wait_for(text, || {
        let status = leview.find_in(settings, "update-status").ok()?;
        (status.get_name().ok()? == text).then_some(())
    });
    has_it.unwrap();
}

fn has(leview: &Leview, window: &UIElement, id: &str) -> bool {
    let parts = leview.parts_of_window(window).unwrap();
    parts
        .iter()
        .any(|part| part.get_automation_id().is_ok_and(|found| found == id))
}

/// More than what Leview waits after its start before it asks.
const REST: Duration = Duration::from_secs(7);
const NO_FILES: [&str; 0] = [];
const NEWER: [&str; 2] = ["Leview 9.2 está disponible", "Leview 9.2 is available"];

/// FR-43/AC-1 and AC-3, P19/AC-3.
#[test]
fn the_notice_covers_nothing_and_goes_away_for_good() {
    let samples = samples();
    let server = serve_nothing(&samples, Case::Good);
    let files = [PHOTO, FILM].map(|name| samples.path().join(name));
    let mut leview = Leview::start_for_updates(&files, SILENT, &server).unwrap();
    let photo = titled(&leview, PHOTO);
    let window = titled(&leview, FILM);
    let bounds = |window: &UIElement, id: &str| {
        let element = leview.find_in(window, id).unwrap();
        element.get_bounding_rectangle().unwrap()
    };
    for window in [&photo, &window] {
        let notice = leview.find_in(window, "update-notice").unwrap();
        assert_eq!(notice.get_name().unwrap(), expected(NEWER[0], NEWER[1]));
    }
    let bottom = bounds(&photo, "update-notice").get_bottom();
    assert!(bottom <= bounds(&photo, "image").get_top());
    // The title bar of a video is over it, and hides. The notice is a part of it.
    let close = bounds(&window, "window-close");
    let notice = bounds(&window, "update-notice");
    let (top, bottom) = (notice.get_top(), notice.get_bottom());
    assert!(top >= close.get_top() && bottom <= close.get_bottom());
    // It goes on playing.
    let before = elapsed(&leview, &window).unwrap();
    leview
        .wait_for("two more seconds", || {
            (elapsed(&leview, &window)? >= before + 2).then_some(())
        })
        .unwrap();
    let play = leview.find_in(&window, "play").unwrap();
    assert_eq!(play.get_name().unwrap(), expected("Pausa", "Pause"));

    invoke(&leview, &photo, "update-dismiss");
    for window in [&photo, &window] {
        leview
            .wait_for("the end of the notice", || {
                (!has(&leview, window, "update-notice")).then_some(())
            })
            .unwrap();
    }
    leview
        .wait_for("the version that was dismissed", || {
            let settings = leview.settings().ok()?;
            (settings["dismissed_update"] == "9.2.0").then_some(())
        })
        .unwrap();
    // Not in another start either, where it does not ask again on the same day.
    let kept = leview.settings().unwrap().to_string();
    for _ in 0..2 {
        leview.close().unwrap();
    }
    leview.wait_for_exit().unwrap();
    drop(leview);
    let leview = Leview::start_for_updates(&NO_FILES, &kept, &server).unwrap();
    thread::sleep(REST);
    let start = leview.window().unwrap();
    assert!(!has(&leview, &start, "update-notice"));
    let settings = open_settings(&leview, &start);
    wait_for_status(&leview, &settings, expected(NEWER[0], NEWER[1]));
    leview.find_in(&settings, "update-now").unwrap();

    // It has asked once, and what it says of the user is the version of Leview.
    let asked = server.asked();
    assert_eq!(asked.len(), 1, "{asked:?}");
    let mut lines: Vec<_> = asked[0].lines().map(str::to_lowercase).collect();
    assert_eq!(
        lines.remove(0),
        "get /repos/carbonesoftware/leview/releases/latest http/1.1"
    );
    lines.sort();
    let host = server.address.trim_start_matches("http://");
    let version = env!("CARGO_PKG_VERSION");
    let usual = [
        "accept: */*".to_owned(),
        format!("host: {host}"),
        format!("user-agent: leview/{version}"),
    ];
    lines.retain(|line| !line.starts_with("accept-encoding: "));
    assert_eq!(lines, usual);
}

/// FR-43/AC-4 and FR-44/AC-1.
#[test]
fn without_the_check_it_asks_only_when_the_user_does() {
    let folder = TrialFolder::new("e2e-updates").unwrap();
    let server = serve_nothing(&folder, Case::Good);
    let settings = SILENT.replace('}', r#","update_check":false}"#);
    let leview = Leview::start_for_updates(&NO_FILES, &settings, &server).unwrap();
    let start = leview.window().unwrap();
    let settings = open_settings(&leview, &start);
    let off = expected(
        "Leview no se conectará a internet por su cuenta",
        "Leview won’t connect to the internet by itself",
    );
    wait_for_status(&leview, &settings, off);
    thread::sleep(REST);
    assert_eq!(server.asked(), [] as [&str; 0]);

    invoke(&leview, &settings, "update-check");
    let newer = expected(NEWER[0], NEWER[1]);
    wait_for_status(&leview, &settings, newer);
    assert_eq!(server.asked().len(), 1);
    // Without the check, the windows say nothing of it. With it, they do, and nobody has to save anything.
    let is_said = || has(&leview, &start, "update-notice");
    assert!(!is_said());
    let daily = leview.find_in(&settings, "update-daily").unwrap();
    let daily = daily.get_pattern::<UITogglePattern>().unwrap();
    daily.toggle().unwrap();
    leview
        .wait_for("the notice", || is_said().then_some(()))
        .unwrap();
    leview
        .wait_for("the choice in the file", || {
            (leview.settings().ok()?["update_check"] == true).then_some(())
        })
        .unwrap();
}

/// FR-43/AC-5.
#[test]
fn without_connection_only_who_asks_is_told() {
    let folder = TrialFolder::new("e2e-updates").unwrap();
    let mut server = serve_nothing(&folder, Case::Good);
    // Nobody listens there any more.
    let free = std::net::TcpListener::bind("127.0.0.1:0").unwrap();
    server.address = format!("http://{}", free.local_addr().unwrap());
    drop(free);
    let leview = Leview::start_for_updates(&NO_FILES, SILENT, &server).unwrap();
    leview
        .wait_for("the check of the day", || {
            let times = leview.times_of("update_checked").ok()?;
            (!times.is_empty()).then_some(())
        })
        .unwrap();
    thread::sleep(Duration::from_secs(1));
    let start = leview.window().unwrap();
    for id in ["update-notice", "file-notice", "dialog"] {
        assert!(!has(&leview, &start, id), "{id}");
    }
    let settings = open_settings(&leview, &start);
    leview.find_in(&settings, "update-check").unwrap();
    assert!(!has(&leview, &settings, "update-status"));
    invoke(&leview, &settings, "update-check");
    let failed = expected(
        "No se pudo comprobar. Revisa la conexión e inténtalo de nuevo.",
        "Couldn’t check. Look at your connection and try again.",
    );
    wait_for_status(&leview, &settings, failed);
}

/// FR-43/AC-6, P19/AC-2 and AC-5, up to where an installer would run. The last one is signed, but Windows cannot run it.
#[test]
fn a_wrong_update_is_refused_and_the_window_goes_on() {
    let samples = samples();
    let photo = samples.path().join(PHOTO);
    for (case, text) in [
        Case::ChangedByte,
        Case::AnotherVersion,
        Case::OlderVersion,
        Case::AnotherKey,
        Case::Cut,
        Case::TooLarge,
        Case::Redirect,
    ]
    .map(|case| (case, refusal(case)))
    .into_iter()
    .chain([(Case::Good, not_installed())])
    {
        let server = serve_nothing(&samples, case);
        let leview = Leview::start_for_updates(&[&photo], SILENT, &server).unwrap();
        leview.find("image").unwrap();
        leview.invoke("update-accept").unwrap();
        assert_eq!(said(&leview), text, "{case:?}");
        let data = leview.folder().join("data");
        assert!(!data.join("reopen.json").exists(), "{case:?}");
        let left = fs::read_dir(data.join("updates")).map_or(0, Iterator::count);
        // One that was right is kept, in case the user tries again.
        assert_eq!(left, usize::from(case == Case::Good), "{case:?}");
        // The window goes on, and it can be tried again.
        let window = leview.window().unwrap();
        assert!(!has(&leview, &window, "dialog"), "{case:?}");
        leview.find("update-again").unwrap();
        leview.invoke("edit").unwrap();
        leview.find("crop-frame").unwrap();
    }
}

/// FR-43/AC-1 and AC-2, P19/AC-1 and AC-3.
#[test]
#[ignore = "it installs the trial of the updates"]
fn an_update_takes_a_click_and_the_windows_come_back() {
    let installed = InstalledTrial::oldest().unwrap();
    assert!(fs::read(installed.program()).unwrap() != newest_program());
    let server = serve(Case::Good);
    let samples = samples();
    let files: Vec<PathBuf> = [PHOTO, FILM]
        .iter()
        .chain(&SONGS)
        .map(|name| samples.path().join(name))
        .collect();
    let mut leview = Leview::start_installed(&installed, &files, &server).unwrap();

    // The film at 4:00, and the queue in its third song.
    let film = titled(&leview, FILM);
    leview
        .wait_for("playback", || {
            elapsed(&leview, &film).filter(|time| *time > 0)
        })
        .unwrap();
    invoke(&leview, &film, "play");
    wait_for_paused(&leview, &film);
    let timeline = leview.find_in(&film, "timeline").unwrap();
    let timeline = timeline.get_pattern::<UIRangeValuePattern>().unwrap();
    timeline.set_value(240.0).unwrap();
    leview
        .wait_for("4:00", || (elapsed(&leview, &film)? == 240).then_some(()))
        .unwrap();
    for name in &SONGS[..2] {
        invoke(&leview, &titled(&leview, name), "next");
    }
    titled(&leview, SONGS[2]);
    let titles = leview.titles().unwrap();
    assert_eq!(titles.len(), 3, "{titles:?}");

    invoke(&leview, &titled(&leview, PHOTO), "update-accept");
    leview.follow_update().unwrap();
    leview
        .wait_for("the windows of before", || {
            (leview.titles().ok()? == titles).then_some(())
        })
        .unwrap();
    assert!(fs::read(installed.program()).unwrap() == newest_program());
    let film = titled(&leview, FILM);
    wait_for_paused(&leview, &film);
    leview
        .wait_for("the film at 4:00", || {
            let time = elapsed(&leview, &film)?;
            (239..=241).contains(&time).then_some(())
        })
        .unwrap();
    wait_for_paused(&leview, &titled(&leview, SONGS[2]));
    // Nothing remains, and there is nothing newer.
    let data = leview.folder().join("data");
    assert!(!data.join("reopen.json").exists());
    assert!(!installed.folder().join("previous").exists());
    leview
        .wait_for("the end of the notice", || {
            let settings = leview.settings().ok()?;
            settings["available_update"].is_null().then_some(())
        })
        .unwrap();

    for request in server.asked() {
        let names = request.lines().skip(1);
        for name in names.map(|line| line.split(':').next().unwrap().to_lowercase()) {
            let is_usual = ["user-agent", "accept", "host", "accept-encoding"];
            assert!(is_usual.contains(&&*name), "{request}");
        }
        assert!(request.contains("Leview/1.0.0"), "{request}");
    }
}

/// P1/AC-7 of the background: nobody has to close a Leview without windows before installing or uninstalling.
#[test]
#[ignore = "it installs the trial of the updates"]
fn a_hidden_leview_makes_room_for_the_installer() {
    let installed = InstalledTrial::oldest().unwrap();
    let hide = || {
        let leview = Leview::start_installed_hidden(&installed).unwrap();
        leview.wait_for_event("background_started", 1).unwrap();
        wait_for_spare(&leview);
        leview
    };
    let mut leview = hide();
    installed.install_newest().unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
    assert!(fs::read(installed.program()).unwrap() == newest_program());
    drop(leview);

    let mut leview = hide();
    installed.uninstall().unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
}

/// P1/AC-7 of the background, with the windows of the installer and of the uninstaller: they say nothing of a Leview without
/// windows, and still ask about one that the user sees.
#[test]
#[ignore = "it installs the trial of the updates"]
fn the_wizards_ask_only_about_the_windows_that_the_user_sees() {
    const READY: &str = "Setup is now ready to begin installing";
    const COMPLETE: &str = "Setup has finished installing";
    // The boxes have the buttons of Windows, in its language.
    const OK: [&str; 2] = ["OK", "Aceptar"];
    let installed = InstalledTrial::oldest().unwrap();
    let hide = || {
        let leview = Leview::start_installed_hidden(&installed).unwrap();
        leview.wait_for_event("background_started", 1).unwrap();
        wait_for_spare(&leview);
        leview
    };
    let mut leview = hide();
    let mut wizard = installed.open_newest_installer().unwrap();
    wizard.answer(READY, &["Install"]).unwrap();
    wizard.answer(COMPLETE, &["Finish"]).unwrap();
    wizard.wait_for_end().unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
    assert!(fs::read(installed.program()).unwrap() == newest_program());
    drop(leview);

    // It goes on in the background without its window, unless the installer also asks it to leave.
    let server = serve(Case::NothingNew);
    let mut leview =
        Leview::start_installed_with(&installed, &NO_FILES, IN_BACKGROUND, &server).unwrap();
    let mut wizard = installed.open_newest_installer().unwrap();
    wizard.answer(READY, &["Install"]).unwrap();
    wizard.answer("Leview is open", &OK).unwrap();
    wizard.answer(COMPLETE, &["Finish"]).unwrap();
    wizard.wait_for_end().unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
    drop(leview);

    let mut leview = hide();
    let mut wizard = installed.open_uninstaller().unwrap();
    wizard.answer("completely remove", &["Yes", "Sí"]).unwrap();
    wizard.answer("successfully removed", &OK).unwrap();
    wizard.wait_for_end().unwrap();
    installed.wait_until_uninstalled().unwrap();
    assert!(leview.wait_for_exit().unwrap().success());
}

/// P1/AC-7 of the background: the user closes everything while the new version is on its way.
#[test]
#[ignore = "it installs the trial of the updates"]
fn an_update_without_windows_comes_back_without_them() {
    let installed = InstalledTrial::oldest().unwrap();
    let server = serve(Case::Slow);
    let args = NO_FILES;
    let mut leview =
        Leview::start_installed_with(&installed, &args, IN_BACKGROUND, &server).unwrap();
    wait_for_spare(&leview);
    leview.invoke("update-accept").unwrap();
    leview.find("update-notice").unwrap();
    leview.close().unwrap();
    leview.follow_hidden_update().unwrap();
    leview.wait_for_event("background_started", 1).unwrap();
    thread::sleep(Duration::from_secs(1));
    assert_eq!(leview.window_count().unwrap(), 0);
    assert!(fs::read(installed.program()).unwrap() == newest_program());
    // It is there for the next file.
    let samples = samples();
    leview.start_later(&[samples.path().join(PHOTO)]).unwrap();
    titled(&leview, PHOTO);
}

/// A turned photo that nobody has saved, and a film in another window, where the update is accepted: while something is
/// edited, its title bar has other things.
fn start_with_edits(
    installed: &InstalledTrial,
    folder: &TrialFolder,
    server: &UpdateServer,
) -> (Leview, [UIElement; 2]) {
    let files = [PHOTO, FILM].map(|name| folder.path().join(name));
    let leview = Leview::start_installed(installed, &files, server).unwrap();
    let windows = [PHOTO, FILM].map(|name| titled(&leview, name));
    let [photo, film] = &windows;
    leview.find_in(photo, "image").unwrap();
    invoke(&leview, photo, "edit");
    let rotate = leview.find_in(photo, "tool-rotate").unwrap();
    let rotate = rotate.get_pattern::<UITogglePattern>().unwrap();
    rotate.toggle().unwrap();
    invoke(&leview, photo, "turn-right");
    invoke(&leview, film, "update-accept");
    leview.find_in(photo, "update-later").unwrap();
    (leview, windows)
}

/// FR-43/AC-2: the edits.
#[test]
#[ignore = "it installs the trial of the updates"]
fn the_user_is_asked_about_the_edits() {
    let installed = InstalledTrial::oldest().unwrap();
    let server = serve(Case::Good);
    let samples = samples();
    let before = fs::read(samples.path().join(PHOTO)).unwrap();
    let (mut leview, [photo, film]) = start_with_edits(&installed, &samples, &server);
    // For later, everything goes on as it was.
    invoke(&leview, &photo, "update-later");
    leview
        .wait_for("the end of the question", || {
            (!has(&leview, &photo, "dialog")).then_some(())
        })
        .unwrap();
    leview.find_in(&photo, "turn-right").unwrap();
    // Save…, and then the dialog of always. The update goes on by itself.
    invoke(&leview, &film, "update-accept");
    leview.find_in(&photo, "update-later").unwrap();
    invoke(&leview, &photo, "dialog-accept");
    leview.find_in(&photo, "save-name").unwrap();
    invoke(&leview, &photo, "dialog-accept");
    leview.follow_update().unwrap();
    assert!(fs::read(installed.program()).unwrap() == newest_program());
    titled(&leview, FILM);
    let titles = leview.titles().unwrap();
    assert_eq!(titles.len(), 2, "{titles:?}");
    let copy = titles.iter().find(|title| title.contains(".png")).unwrap();
    let copy = copy.strip_suffix(" - Leview").unwrap();
    assert_ne!(copy, PHOTO);
    assert!(fs::read(samples.path().join(PHOTO)).unwrap() == before);
    // The original is lying down, and the copy is standing up.
    let [(width, height), turned] =
        [PHOTO, copy].map(|name| image::image_dimensions(samples.path().join(name)).unwrap());
    assert_eq!(turned, (height, width));
}

/// FR-43/AC-2: the edits are lost only if the user says so.
#[test]
#[ignore = "it installs the trial of the updates"]
fn the_user_can_give_up_the_edits() {
    let installed = InstalledTrial::oldest().unwrap();
    let server = serve(Case::Good);
    let samples = samples();
    let before = fs::read(samples.path().join(PHOTO)).unwrap();
    let (mut leview, [photo, _]) = start_with_edits(&installed, &samples, &server);
    invoke(&leview, &photo, "dialog-other");
    leview.follow_update().unwrap();
    titled(&leview, PHOTO);
    titled(&leview, FILM);
    assert!(fs::read(samples.path().join(PHOTO)).unwrap() == before);
    assert!(fs::read(installed.program()).unwrap() == newest_program());
}

/// P19/AC-5: another Leview of the same folder does not end, so the installer gives up before it changes anything.
#[test]
#[ignore = "it installs the trial of the updates"]
fn an_installation_that_cannot_begin_leaves_the_version_of_before() {
    let installed = InstalledTrial::oldest().unwrap();
    let before = installed.contents().unwrap();
    let server = serve(Case::Good);
    let samples = samples();
    let photo = samples.path().join(PHOTO);
    // It has another data folder, so it is another instance.
    let other = Leview::start_installed(&installed, &[] as &[&str], &server).unwrap();
    let mut leview = Leview::start_installed(&installed, &[&photo], &server).unwrap();
    leview.find("image").unwrap();
    leview.invoke("update-accept").unwrap();
    leview.follow_update().unwrap();
    titled(&leview, PHOTO);
    assert_eq!(said(&leview), not_installed());
    assert!(installed.contents().unwrap() == before);
    other.find("open").unwrap();
}

/// FR-43/AC-6 and P19/AC-2.
#[test]
#[ignore = "it installs the trial of the updates"]
fn what_is_not_right_is_discarded_and_leview_goes_on() {
    let installed = InstalledTrial::oldest().unwrap();
    let before = installed.contents().unwrap();
    for case in [
        Case::ChangedByte,
        Case::AnotherVersion,
        Case::OlderVersion,
        Case::AnotherKey,
        Case::Cut,
        Case::TooLarge,
        Case::Redirect,
    ] {
        let server = serve(case);
        let leview = Leview::start_installed(&installed, &[] as &[&str], &server).unwrap();
        leview.invoke("update-accept").unwrap();
        assert_eq!(said(&leview), refusal(case), "{case:?}");
        leview.find("update-accept").unwrap();
        let updates = leview.folder().join("data/updates");
        let left = fs::read_dir(updates).map_or(0, Iterator::count);
        assert_eq!(left, 0, "{case:?}");
        assert!(installed.contents().unwrap() == before, "{case:?}");
    }
}

/// A file where a trial keeps its data if nobody gives it another folder. In the installer of the users, that is where
/// their settings are.
struct Marker(PathBuf);

impl Marker {
    fn new() -> Self {
        let local = std::env::var_os("LOCALAPPDATA").unwrap();
        let folder = Path::new(&local).join("Leview update trial");
        fs::create_dir_all(&folder).unwrap();
        let marker = Self(folder.join("marker-of-a-test.txt"));
        fs::write(&marker.0, MARK).unwrap();
        marker
    }

    fn is_there(&self) -> bool {
        fs::read(&self.0).is_ok_and(|text| text == MARK)
    }
}

const MARK: &[u8] = b"It goes away only with the trial";

impl Drop for Marker {
    fn drop(&mut self) {
        // The uninstaller has deleted both, if it has run. The folder stays if it has something of somebody else.
        let _ = fs::remove_file(&self.0);
        let _ = self.0.parent().map(fs::remove_dir);
    }
}

/// P19/AC-5: a file that nobody can replace stops the installer half-way, when it has already replaced others.
#[test]
#[ignore = "it installs the trial of the updates"]
fn an_installation_that_fails_leaves_the_version_of_before() {
    const READ: u32 = 1;
    let [old, new] = ["1.0.0", "1.0.1"].map(|version| Version::parse(version).unwrap());
    // Before the trial, so that it goes away after it.
    let marker = Marker::new();
    let installed = InstalledTrial::oldest().unwrap();
    assert!(marker.is_there());
    let before = installed.contents().unwrap();
    assert_eq!(installed.marked_version(), Some(old));
    let server = serve(Case::Good);
    let samples = samples();
    let photo = samples.path().join(PHOTO);
    let mut leview = Leview::start_installed(&installed, &[&photo], &server).unwrap();
    leview.find("image").unwrap();
    let locked = OpenOptions::new()
        .read(true)
        .share_mode(READ)
        .open(installed.folder().join("THIRD-PARTY-LICENCES.txt"))
        .unwrap();

    // Without having seen the file of the new version, nothing would say that the one of before was put back.
    let has_ended = AtomicBool::new(false);
    let was_replaced = thread::scope(|scope| {
        let watching = scope.spawn(|| {
            while !has_ended.load(Ordering::Relaxed) {
                if installed.marked_version() == Some(new) {
                    return true;
                }
                thread::sleep(Duration::from_millis(20));
            }
            false
        });
        let accepted = leview.invoke("update-accept");
        let followed = accepted.and_then(|()| leview.follow_update());
        // Also if it went wrong, or the other thread would never end.
        has_ended.store(true, Ordering::Relaxed);
        followed.unwrap();
        watching.join().unwrap()
    });
    assert!(was_replaced, "it failed before replacing anything");
    assert_eq!(installed.marked_version(), Some(old));
    assert!(!installed.folder().join("previous").exists());
    assert!(fs::read(installed.program()).unwrap() != newest_program());
    assert!(marker.is_there(), "the data of the user would be lost");
    titled(&leview, PHOTO);
    assert_eq!(said(&leview), not_installed());
    drop(locked);
    assert!(installed.contents().unwrap() == before);
}
