//! `cargo xtask bench <scenario>`: how long things take and how much memory they use, with the program as
//! users have it. The times come from the events of `LEVIEW_TRACE`. `all` measures every limit of NFR-03 to NFR-06.

use std::num::NonZeroIsize;
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{fs, thread};

use anyhow::{Context, bail};
use leview_win::process::{children, memory};
use leview_win::sandbox::Trial;
use leview_win::startup::BACKGROUND_ARGUMENT;
use leview_win::window::{Press, answer_time, main_screen, tell_pointer};
use serde::Deserialize;
use uiautomation::patterns::{
    UIInvokePattern, UIRangeValuePattern, UITogglePattern, UIWindowPattern,
};
use uiautomation::types::{TreeScope, UIProperty, WindowVisualState};
use uiautomation::variants::Variant;
use uiautomation::{UIAutomation, UIElement};

use crate::{dist, fixtures, folders, songs, videos};

const RUNS: usize = 10;
const MB: f64 = (1 << 20) as f64;
/// Longest wait for a window, an image or the end of the video.
const PATIENCE: Duration = Duration::from_secs(90);
/// Time for a window to finish what it does after its image is on screen.
const SETTLE: Duration = Duration::from_secs(1);

/// Targets of the phase: P02/AC-1 and P02/AC-2.
const COLD_MS: f64 = 1000.0;
const WARM_MS: f64 = 500.0;
const MEMORY_MB: f64 = 200.0;
/// P03/AC-1, P03/AC-2 and P03/AC-3.
const FIRST_FRAME_MS: f64 = 1500.0;
const DROPPED_PERCENT: f64 = 0.5;
const VIDEO_MEMORY_MB: f64 = 300.0;
/// P2/AC-2 of the change that brought the background: what it saves, at least.
const SAVED_MS: f64 = 100.0;
/// P05/AC-1 and P05/AC-2.
const FIRST_SOUND_MS: f64 = 1000.0;
const AUDIO_MEMORY_MB: f64 = 100.0;
/// P04/AC-1.
const CHANGE_MS: f64 = 200.0;
/// P12/AC-1, and any other control.
const FOLLOW_MS: f64 = 100.0;
/// P16/AC-1, and in how many points of the timeline it is measured.
const PREVIEW_MS: f64 = 300.0;
const POINTS: usize = 20;
/// P16/AC-2: for how long the pointer moves, and the time between two of its moves.
const MOVING: Duration = Duration::from_secs(10);
const MOVE: Duration = Duration::from_millis(8);
/// Pixels from the timeline to where nothing is asked for.
const AWAY: i32 = -200;
/// Between two changes of a slider.
const STILL: Duration = Duration::from_millis(200);
/// Changes of a slider while a hand moves it.
const MANY: usize = 120;
/// From here on, a video uses all the memory that it is going to use.
const STEADY: Duration = Duration::from_secs(10);

type Scenario = fn() -> anyhow::Result<Vec<Row>>;

/// Those that measure the limits of NFR-03 to NFR-06.
const LIMITS: [(&str, Scenario); 7] = [
    ("image", image),
    ("browse", browse),
    ("video", video),
    ("preview", preview),
    ("audio", audio),
    ("controls", controls),
    ("edit", edit),
];

pub fn run(name: &str) -> anyhow::Result<()> {
    let scenario = match name {
        "all" => return all(),
        // No requirement gives it a limit.
        "background" => background,
        _ => {
            let known = LIMITS.into_iter().find(|(known, _)| *known == name);
            known
                .with_context(|| format!("there is no bench {name}"))?
                .1
        }
    };
    if scenario()?.iter().any(|row| !row.is_met) {
        bail!("a target is not met");
    }
    Ok(())
}

/// Every limit in one table, with the computer where they were measured. One that is not met does not stop the others.
fn all() -> anyhow::Result<()> {
    let mut rows = Vec::new();
    let installer = dist::Build::released().make()?;
    let size = fs::metadata(&installer)?.len();
    rows.push((
        "dist",
        Row {
            needs: SIZE,
            what: "Installer".to_owned(),
            value: dist::megabytes(size),
            limit: format!("<= {}", dist::megabytes(dist::LIMIT)),
            is_met: size <= dist::LIMIT,
        },
    ));
    let mut failures = Vec::new();
    for (name, scenario) in LIMITS {
        println!("\n--- bench {name}");
        match scenario() {
            Ok(more) => rows.extend(more.into_iter().map(|row| (name, row))),
            Err(error) => failures.push(format!("{name}: {error:#}")),
        }
    }
    rows.sort_by_key(|(_, row)| row.needs);

    println!(
        "\nLeview {}, in this computer:\n{}\n",
        dist::VERSION,
        computer()?
    );
    println!(
        "Unless a row says another size, the windows have the one that Leview gives them the first time. Their memory depends on it.\n"
    );
    println!(
        "{:7} {:9} {:50} {:>16} {:>12}",
        "", "bench", "", "measured", "limit"
    );
    for (name, row) in &rows {
        let Row {
            needs,
            what,
            value,
            limit,
            is_met,
        } = row;
        let missed = if *is_met { "" } else { "  NOT MET" };
        println!("{needs:7} {name:9} {what:50} {value:>16} {limit:>12}{missed}");
    }
    for failure in &failures {
        println!("Not measured: {failure}");
    }
    let missed = rows.iter().filter(|(_, row)| !row.is_met).count();
    if missed > 0 || !failures.is_empty() {
        bail!(
            "{missed} limits are not met, and {} scenarios could not be measured",
            failures.len()
        );
    }
    Ok(())
}

/// What the numbers depend on, and nothing about whose computer it is.
fn computer() -> anyhow::Result<String> {
    const ASK: &str = "\
        $s = Get-CimInstance Win32_OperatingSystem; \
        $p = @(Get-CimInstance Win32_Processor)[0]; \
        $m = (Get-CimInstance Win32_ComputerSystem).TotalPhysicalMemory; \
        '  ' + $s.Caption + ', ' + $s.Version; \
        '  ' + $p.Name.Trim() + ', ' + $p.NumberOfCores + ' cores'; \
        '  ' + [math]::Round($m / 1GB) + ' GB of memory'; \
        $v = @(Get-CimInstance Win32_VideoController); \
        $v | ForEach-Object { '  ' + $_.Name + ', driver ' + $_.DriverVersion }; \
        $w = @($v | Where-Object CurrentHorizontalResolution)[0]; \
        '  Screen of ' + $w.CurrentHorizontalResolution + ' x ' + $w.CurrentVerticalResolution; \
        $w.CurrentHorizontalResolution";
    let said = Command::new("powershell.exe")
        .args(["-NoProfile", "-Command", ASK])
        .output()
        .context("PowerShell could not start")?;
    let said = String::from_utf8_lossy(&said.stdout);
    let (text, width) = said
        .trim_end()
        .rsplit_once('\n')
        .context("PowerShell did not describe the computer")?;
    let mut text = text.trim_end().to_owned();
    // Windows tells this program sizes as if the scale were 100 %.
    if let (Some(screen), Ok(width)) = (main_screen(), width.trim().parse::<f64>()) {
        text += &format!(
            ", at {:.0} %",
            width / f64::from(screen.width) * f64::from(screen.scale) * 100.0
        );
    }
    Ok(text)
}

/// Time until an image of 12 megapixels is on screen, and the memory it takes.
fn image() -> anyhow::Result<Vec<Row>> {
    fixtures::run()?;
    let _trial = build()?;
    let images = fixtures::folder().join("image");
    let photo = images.join("photo-12mp.jpg");
    println!(
        "\nThis opens and closes windows of Leview {} times. Do not use the computer.",
        RUNS * 2 + 1
    );

    // The first one ever also makes the sandbox of the worker. The profile lives as long as `_trial`.
    let first_ever = {
        let leview = Leview::start(&photo)?;
        leview.wait_for_images(1)? - leview.started
    } as f64
        / 1000.0;
    let (mut cold, mut memory) = (Vec::new(), Vec::new());
    for _ in 0..RUNS {
        let leview = Leview::start(&photo)?;
        cold.push(leview.wait_for_images(1)? - leview.started);
        thread::sleep(SETTLE);
        memory.push(leview.private_memory()?);
    }
    let mut warm = Vec::new();
    for _ in 0..RUNS {
        let leview = Leview::start(&images.join("sample.png"))?;
        leview.wait_for_images(1)?;
        thread::sleep(SETTLE);
        let started = now_us();
        let status = leview.command(&photo).status()?;
        if !status.success() {
            bail!("the second process of Leview failed");
        }
        warm.push(leview.wait_for_images(2)? - started);
    }

    println!("\nImage of 12 megapixels, {RUNS} runs. The disk already had the files in memory.\n");
    let ms = |times: Vec<u64>| times.into_iter().map(|time| time as f64 / 1000.0).collect();
    let rows = vec![
        report(
            SPEED,
            "Visible, with Leview closed",
            ms(cold),
            COLD_MS,
            "ms",
        ),
        report(
            SPEED,
            "Visible, with a window open",
            ms(warm),
            WARM_MS,
            "ms",
        ),
        report_memory("Private memory of all its processes", memory, MEMORY_MB),
    ];
    println!(
        "{:36} {first_ever:6.0} ms (no target)",
        "First image ever, with Leview closed"
    );
    Ok(rows)
}

/// How much sooner an image of 12 megapixels is on screen if Leview waits in the background than if it is closed, one after
/// the other so that both find the same computer. And the memory of the one that waits.
fn background() -> anyhow::Result<Vec<Row>> {
    fixtures::run()?;
    let _trial = build()?;
    let photo = fixtures::folder().join("image/photo-12mp.jpg");
    println!(
        "\nThis opens and closes windows of Leview {} times, for two minutes. Do not use the computer.",
        RUNS * 3 + 1
    );
    let ms = |time: u64| time as f64 / 1000.0;
    let closed = || -> anyhow::Result<f64> {
        let leview = Leview::start(&photo)?;
        let time = leview.wait_for_images(1)? - leview.started;
        thread::sleep(SETTLE);
        Ok(ms(time))
    };

    // It makes the sandbox of the worker, which is not measured.
    closed()?;
    let (mut cold, mut first, mut later) = (Vec::new(), Vec::new(), Vec::new());
    let mut waiting = [const { Vec::new() }; 3];
    let mut resident = [const { Vec::new() }; 2];
    let mut afterwards = Vec::new();
    for run in 0..RUNS {
        // Neither of the two always goes after the other.
        if run % 2 == 0 {
            cold.push(closed()?);
        }
        {
            let leview = Leview::start_hidden()?;
            leview.wait_for("background_started", 1)?;
            let spare = leview.wait_for("spare_started", 1)?;
            thread::sleep(SETTLE);
            let workers = children(leview.first.id())?;
            if workers.len() != 1 || spare.detail != workers[0].to_string() {
                bail!("there are {} workers waiting", workers.len());
            }
            let each = [memory(leview.first.id())?, memory(workers[0])?];
            let private = each.each_ref().map(|it| it.private as f64 / MB);
            for (all, one) in
                waiting
                    .iter_mut()
                    .zip([private[0], private[1], private[0] + private[1]])
            {
                all.push(one);
            }
            for (all, one) in resident.iter_mut().zip(&each) {
                all.push(one.resident as f64 / MB);
            }

            // The first one since Windows started it, and one after its last window has closed.
            for (count, times) in [&mut first, &mut later].into_iter().enumerate() {
                let started = now_us();
                let status = leview.command(&photo).status()?;
                if !status.success() {
                    bail!("the second process of Leview failed");
                }
                times.push(ms(leview.wait_for_images(count + 1)? - started));
                leview.wait_for("spare_started", count + 2)?;
                thread::sleep(SETTLE);
                let window: UIWindowPattern =
                    leview.window(&UIAutomation::new()?)?.get_pattern()?;
                window.close()?;
                thread::sleep(SETTLE);
            }
            if children(leview.first.id())?.len() != 1 {
                bail!("the worker of a closed window goes on");
            }
            afterwards.push(leview.private_memory()?);
        }
        if run % 2 == 1 {
            cold.push(closed()?);
        }
    }

    println!("\nImage of 12 megapixels, {RUNS} runs. The disk already had the files in memory.\n");
    let cold = report_only("Visible, with Leview closed", cold, "ms");
    let first = report_only("Visible, the first one in the background", first, "ms");
    let later = report_only("Visible, a later one in the background", later, "ms");
    println!("\nWhat Leview takes while it waits without windows. Private memory:");
    for (name, values) in ["Interface", "Spare worker", "Both"].iter().zip(waiting) {
        report_only(name, values, "MB");
    }
    afterwards.sort_by(|one, other| one.whole.total_cmp(&other.whole));
    let each = afterwards[RUNS / 2].each.clone();
    let whole = afterwards.into_iter().map(|it| it.whole).collect();
    report_only("Both, after closing two windows", whole, "MB");
    println!("  {each}");
    println!("In memory before any window, with what other processes use too:");
    for (name, values) in ["Interface", "Spare worker"].iter().zip(resident) {
        report_only(name, values, "MB");
    }
    println!();
    let saved = |what: &str, time: f64| {
        let saved = cold - time;
        println!("{what:44} {saved:6.0} ms (target: at least {SAVED_MS:.0})");
        Row {
            needs: OWN,
            what: what.to_owned(),
            value: format!("{saved:.0} ms"),
            limit: format!(">= {SAVED_MS:.0} ms"),
            is_met: saved >= SAVED_MS,
        }
    };
    Ok(vec![
        saved("Saved by the background, first one", first),
        saved("Saved by the background, later one", later),
    ])
}

/// Time until the first frame of a 1080p video is on screen, and how well one of 60 frames per second plays.
fn video() -> anyhow::Result<Vec<Row>> {
    fixtures::run()?;
    let _trial = build()?;
    let video = videos::smooth(&fixtures::folder().join("bench"))?;
    println!(
        "\nThis opens and closes windows of Leview {} times, for two minutes. Do not use the computer.",
        RUNS + 2
    );

    // All the runs share a folder, as those of a user do: what mpv compiles for the graphics card the first
    // time is kept there.
    let data = Folder::new()?;
    fs::write(
        data.0.join("settings.json"),
        r#"{"version":1,"background":false,"volume":0}"#,
    )?;
    let first_frame = || -> anyhow::Result<u64> {
        let leview = Leview::start_with(&data.0, &video)?;
        let time = leview.wait_for("video_first_frame", 1)?.t_us - leview.started;
        thread::sleep(SETTLE);
        Ok(time)
    };
    let first_ever = first_frame()? as f64 / 1000.0;
    let mut cold = Vec::new();
    for _ in 0..RUNS {
        cold.push(first_frame()? as f64 / 1000.0);
    }

    let leview = Leview::start_with(&data.0, &video)?;
    leview.wait_for("video_first_frame", 1)?;
    thread::sleep(STEADY);
    let mut memory = Vec::new();
    for _ in 0..RUNS {
        memory.push(leview.private_memory()?);
        thread::sleep(SETTLE);
    }
    let dropped: f64 = leview.wait_for("frames_dropped", 1)?.detail.parse()?;

    println!("\nH.264 video of 1080p at 60 frames per second, {RUNS} runs.\n");
    let rows = vec![
        report(
            SPEED,
            "First frame, with Leview closed",
            cold,
            FIRST_FRAME_MS,
            "ms",
        ),
        report_memory(
            "Private memory of all its processes",
            memory,
            VIDEO_MEMORY_MB,
        ),
        dropped_row(QUALITY, dropped, f64::from(videos::SMOOTH_FRAMES)),
    ];
    println!(
        "{:36} {first_ever:6.0} ms (no target)",
        "First frame of the first video ever"
    );
    Ok(rows)
}

/// Time until a song sounds, and the memory it takes once its cover is on screen and nobody needs the worker that
/// read it. The song is muted, as in the other measurements, but it goes to the speakers as any other.
fn audio() -> anyhow::Result<Vec<Row>> {
    fixtures::run()?;
    let _trial = build()?;
    let song = songs::measured(&fixtures::folder().join("bench"))?;
    println!(
        "\nThis opens and closes windows of Leview {} times, for two minutes and a half. Do not use the computer.",
        RUNS + 1
    );

    let data = Folder::new()?;
    fs::write(
        data.0.join("settings.json"),
        r#"{"version":1,"background":false,"volume":0}"#,
    )?;
    let (mut cold, mut described, mut early) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..RUNS {
        let leview = Leview::start_with(&data.0, &song)?;
        let sounds = leview.wait_for("audio_started", 1)?.t_us - leview.started;
        let shown = leview.wait_for("tags_shown", 1)?.t_us - leview.started;
        cold.push(sounds as f64 / 1000.0);
        described.push(shown as f64 / 1000.0);
        thread::sleep(SETTLE);
        early.push(leview.private_memory()?);
    }

    let leview = Leview::start_with(&data.0, &song)?;
    leview.wait_for("worker_idle", 1)?;
    let mut memory = Vec::new();
    for _ in 0..RUNS {
        thread::sleep(SETTLE);
        memory.push(leview.private_memory()?);
    }

    println!("\nMP3 song with tags and a cover, {RUNS} runs.\n");
    let rows = vec![
        report(
            SPEED,
            "First sound, with Leview closed",
            cold,
            FIRST_SOUND_MS,
            "ms",
        ),
        report_memory(
            "Private memory, without the worker of the tags",
            memory,
            AUDIO_MEMORY_MB,
        ),
        report_memory(
            "Private memory a second after the cover is seen",
            early,
            AUDIO_MEMORY_MB,
        ),
    ];
    described.sort_by(f64::total_cmp);
    println!("Title and cover on screen at {:.0} ms", described[RUNS / 2]);
    Ok(rows)
}

/// Time from the press of Next until the next image of 12 megapixels is on screen, once per second. The button
/// is pressed as a screen reader does, without the pointer.
fn browse() -> anyhow::Result<Vec<Row>> {
    fixtures::run()?;
    let _trial = build()?;
    println!("\nThis opens two windows of Leview, for half a minute. Do not use the computer.");

    let leview = Leview::start(&fixtures::folder().join("folder-12mp/IMG_1.jpg"))?;
    leview.wait_for_images(1)?;
    leview.wait_for("folder_read", 1)?;
    thread::sleep(SETTLE);
    let next = leview.next_button()?;
    let mut changes = Vec::new();
    for change in 1..folders::PHOTOS as usize {
        next.invoke()?;
        let shown = leview.wait_for_images(change + 1)?;
        let asked = leview.wait_for("input", change)?.t_us;
        changes.push((shown - asked) as f64 / 1000.0);
        thread::sleep(SETTLE);
    }
    drop(leview);

    let many = Leview::start(&fixtures::folder().join("folder-10000/IMG_1.jpg"))?;
    let shown = many.wait_for_images(1)? - many.started;
    let read = many.wait_for("folder_read", 1)?.t_us - many.started;
    many.next_button()?.invoke()?;
    let second = many.wait_for_images(2)?;
    let asked = many.wait_for("input", 1)?.t_us;

    println!(
        "\nFolder of images of 12 megapixels, {} changes.\n",
        changes.len()
    );
    let rows = vec![report(
        SPEED,
        "Next image visible",
        changes,
        CHANGE_MS,
        "ms",
    )];
    let ms = |time: u64| time as f64 / 1000.0;
    println!(
        "Folder of 10,000 images: visible at {:.0} ms, folder read at {:.0} ms, next image in {:.0} ms (no target)",
        ms(shown),
        ms(read),
        ms(second - asked)
    );
    Ok(rows)
}

/// Time from each change of a slider of the editor until the image of 12 megapixels on screen has it, or a later one: with
/// the first size of the window and with all the screen, with the whole image and with its own size, one change after
/// another and as many as a hand makes. The sliders are moved as a screen reader does, without the pointer. Nothing is
/// saved. The same with a stroke that is being drawn, for which the window is told where a pointer goes.
fn edit() -> anyhow::Result<Vec<Row>> {
    fixtures::run()?;
    let _trial = build()?;
    println!(
        "\nThis opens a window of Leview, for two minutes and a half. Do not use the computer."
    );

    let leview = Leview::start(&fixtures::folder().join("image/photo-12mp.jpg"))?;
    leview.wait_for_images(1)?;
    thread::sleep(SETTLE);
    let asked = now_us();
    leview.press("edit")?;
    let ready = (leview.wait_for("edit_ready", 1)?.t_us - asked) as f64 / 1000.0;

    println!("\nImage of 12 megapixels, {RUNS} changes one by one and {MANY} together.");
    let mut rows = Vec::new();
    let mut memory = Vec::new();
    for state in [WindowVisualState::Normal, WindowVisualState::Maximized] {
        let window: UIWindowPattern = leview.window(&UIAutomation::new()?)?.get_pattern()?;
        window.set_window_visual_state(state)?;
        thread::sleep(SETTLE);
        leview.press("fit")?;
        for is_whole in [true, false] {
            while !is_whole && leview.zoom()? < 100 {
                leview.press("zoom-in")?;
                thread::sleep(STILL);
            }
            thread::sleep(SETTLE);
            let [width, height] = ["edit_stage_width", "edit_stage_height"]
                .map(|side| leview.last(side).unwrap_or_default());
            let zoom = leview.zoom()?;
            println!("\nStage of {width} x {height} pixels, image at {zoom} %");
            let on = format!("{width} x {height}, {zoom} %");
            for (name, tool, slider, most) in [
                ("Colours", "tool-adjust", "adjust-contrast", 80.0),
                ("Angle", "tool-rotate", "edit-tilt", 200.0),
            ] {
                leview
                    .control(tool)?
                    .get_pattern::<UITogglePattern>()?
                    .toggle()?;
                thread::sleep(SETTLE);
                for (way, count, pause) in [
                    ("one by one", RUNS, STILL),
                    ("together", MANY, Duration::from_millis(1)),
                ] {
                    let times = leview.follow_slider(slider, most, count, pause)?;
                    rows.push(report_all(
                        &format!("{name}, {way}: {on}"),
                        times,
                        FOLLOW_MS,
                    ));
                }
            }
            // P13/AC-4.
            leview
                .control("tool-draw")?
                .get_pattern::<UITogglePattern>()?
                .toggle()?;
            thread::sleep(SETTLE);
            for (way, count, pause) in [
                ("one by one", RUNS, STILL),
                ("together", MANY, Duration::from_millis(1)),
            ] {
                let times = leview.follow_stroke(count, pause)?;
                rows.push(report_all(
                    &format!("Stroke, {way}: {on}"),
                    times,
                    FOLLOW_MS,
                ));
            }
            // So that the colours of the next ones are measured without them.
            for _ in 0..2 {
                leview.press("undo")?;
            }
        }
        memory.push(leview.private_memory()?.whole.round());
    }
    println!(
        "\nReady to be edited in {ready:.0} ms. Private memory of all its processes, with each window: {memory:?} MB (no target)"
    );
    Ok(rows)
}

/// How long a window takes to hear what the user does: while it goes through images of 12 megapixels, while it saves one, and
/// while a video plays, where it is also measured until a button says what it did. Nothing uses the pointer.
fn controls() -> anyhow::Result<Vec<Row>> {
    fixtures::run()?;
    let _trial = build()?;
    println!("\nThis opens three windows of Leview, for a minute. Do not use the computer.");

    let leview = Leview::start(&fixtures::folder().join("folder-12mp/IMG_1.jpg"))?;
    leview.wait_for_images(1)?;
    leview.wait_for("folder_read", 1)?;
    let next = leview.next_button()?;
    let mut loading = Vec::new();
    for change in 1..folders::PHOTOS as usize {
        next.invoke()?;
        loading.extend(leview.answers_until("image_visible", change + 1)?);
    }
    drop(leview);

    let copies = Folder::new()?;
    let photo = copies.0.join("photo.jpg");
    fs::copy(fixtures::folder().join("image/photo-12mp.jpg"), &photo)?;
    let leview = Leview::start(&photo)?;
    leview.wait_for_images(1)?;
    leview.press("edit")?;
    leview.wait_for("edit_ready", 1)?;
    leview
        .control("tool-rotate")?
        .get_pattern::<UITogglePattern>()?
        .toggle()?;
    leview.press("turn-right")?;
    leview.press_when_ready("edit-save")?;
    leview.press_when_ready("dialog-accept")?;
    let saving = leview.answers_until("saved", 1)?;
    drop(leview);

    let data = Folder::new()?;
    fs::write(
        data.0.join("settings.json"),
        r#"{"version":1,"background":false,"volume":0}"#,
    )?;
    let video = videos::smooth(&fixtures::folder().join("bench"))?;
    let leview = Leview::start_with(&data.0, &video)?;
    leview.wait_for("video_first_frame", 1)?;
    let mute = leview.control("mute")?;
    let press: UIInvokePattern = mute.get_pattern()?;
    let mut said = Vec::new();
    for _ in 0..RUNS {
        let before = mute.get_name()?;
        let start = Instant::now();
        press.invoke()?;
        while mute.get_name()? == before {
            if start.elapsed() > PATIENCE {
                bail!("the button does not change");
            }
        }
        said.push(start.elapsed().as_secs_f64() * 1000.0);
        thread::sleep(STILL);
    }

    println!("\nWhat a window takes to answer.");
    Ok(vec![
        report_all("While images are opened", loading, FOLLOW_MS),
        report_all("While an image is saved", saving, FOLLOW_MS),
        report_all("Mute, until its button changes", said, FOLLOW_MS),
    ])
}

/// Time until there is a picture over the timeline of a film of two hours, and the frames that a video of 60 per second
/// loses while the pointer moves along it. The memory of the film before the pictures and with them. The windows are told where a pointer goes, and that of the user stays where it is.
fn preview() -> anyhow::Result<Vec<Row>> {
    fixtures::run()?;
    let _trial = build()?;
    let folder = fixtures::folder().join("bench");
    let (film, smooth) = (videos::film(&folder)?, videos::smooth(&folder)?);
    println!("\nThis opens three windows of Leview, for two minutes. Do not use the computer.");
    let data = Folder::new()?;
    fs::write(
        data.0.join("settings.json"),
        r#"{"version":1,"background":false,"volume":0,"video_history":false}"#,
    )?;

    let (mut rows, mut times, mut afterwards) = (Vec::new(), Vec::new(), Vec::new());
    let mut first = 0.0;
    // What mpv compiles for the graphics card is only made with the first video, and takes memory in it.
    for turn in ["first video ever", "later"] {
        println!("\nFilm of two hours, {turn}.");
        let leview = Leview::start_with(&data.0, &film)?;
        leview.wait_for("video_first_frame", 1)?;
        thread::sleep(STEADY);
        let timeline = leview.timeline()?;
        let mut before = Vec::new();
        for _ in 0..RUNS {
            before.push(leview.private_memory()?);
            thread::sleep(STILL);
        }
        let mut during = Vec::new();
        times.clear();
        for point in 0..=POINTS {
            // Far from the one before, as the points of a user are.
            let part = (0.5 + point as f64 * 0.618).fract();
            timeline.point_at(part, 0)?;
            let asked = leview.wait_for("preview_asked", point + 1)?;
            let time = leview.wait_for("preview_visible", point + 1)?.t_us - asked.t_us;
            if point == 0 {
                // This one also starts the second player.
                first = time as f64 / 1000.0;
            } else {
                times.push(time as f64 / 1000.0);
            }
            during.push(leview.private_memory()?);
            thread::sleep(STILL);
        }
        // Nobody looks at the timeline any more.
        timeline.point_at(0.5, AWAY)?;
        leview.wait_for("preview_ended", 1)?;
        thread::sleep(SETTLE);
        afterwards.push(format!("{turn}: {}", leview.private_memory()?.each));
        rows.push(report_memory(
            &format!("Film, {turn}"),
            before,
            VIDEO_MEMORY_MB,
        ));
        rows.push(report_most(
            &format!("Film, {turn}, with pictures"),
            during,
            VIDEO_MEMORY_MB,
        ));
    }

    let leview = Leview::start_with(&data.0, &smooth)?;
    leview.wait_for("video_first_frame", 1)?;
    thread::sleep(STEADY);
    let timeline = leview.timeline()?;
    let start = Instant::now();
    let mut moves = 0_u32;
    while start.elapsed() < MOVING {
        // From one end to the other one in two seconds, and back.
        let part = (start.elapsed().as_secs_f64() / 2.0) % 2.0;
        timeline.point_at(1.0 - (part - 1.0).abs(), moves as i32 % 2)?;
        moves += 1;
        thread::sleep(MOVE);
    }
    timeline.point_at(0.5, AWAY)?;
    let count = |name: &str| {
        let events = leview.events().into_iter();
        events.filter(|event| event.event == name).count()
    };
    let (asked, drawn) = (count("preview_asked"), count("preview_visible"));
    thread::sleep(SETTLE);
    let later = [count("preview_asked"), count("preview_visible")];
    let dropped: f64 = leview.wait_for("frames_dropped", 1)?.detail.parse()?;

    println!("\nH.264 film of 1080p and two hours, {POINTS} points.\n");
    rows.extend([
        report(OWN, "Picture over the timeline", times, PREVIEW_MS, "ms"),
        // All those of the video are counted, but only those of these seconds are what they are compared with.
        dropped_row(OWN, dropped, MOVING.as_secs_f64() * 60.0),
        Row {
            needs: OWN,
            what: "Nothing goes on once the pointer leaves".to_owned(),
            value: format!("{later:?}"),
            limit: format!("{:?}", [asked, drawn]),
            // One can be on its way to the screen when the pointer leaves.
            is_met: asked == later[0] && later[1] <= drawn + 1,
        },
    ]);
    println!(
        "{:36} {first:6.0} ms (no target)",
        "The first picture of all"
    );
    println!(
        "Private memory once nobody looks, {}",
        afterwards.join("; ")
    );
    println!(
        "With the pointer moving for {} s there were {asked} points and {drawn} pictures. After it: {later:?}",
        MOVING.as_secs()
    );
    Ok(rows)
}

/// The timeline of a window, to tell it where a pointer is.
struct Timeline {
    window: isize,
    left: i32,
    middle: i32,
    width: i32,
}

impl Timeline {
    /// A point of it, and how many pixels below its middle.
    fn point_at(&self, part: f64, below: i32) -> anyhow::Result<()> {
        let across = (f64::from(self.width - 1) * part).round() as i32;
        let at = [self.left + across, self.middle + below];
        Ok(tell_pointer(self.window, Press::Move, at)?)
    }
}

fn program() -> PathBuf {
    crate::root().join("target/release/leview.exe")
}

/// The copy that is measured. What Windows keeps for its images goes away with this value.
fn build() -> anyhow::Result<Trial> {
    let built = Command::new("cargo")
        .args(["build", "--release", "-p", "leview"])
        .current_dir(crate::root())
        .status()
        .context("cargo could not start")?;
    if !built.success() {
        bail!("Leview could not be built");
    }
    Ok(Trial::of(&program())?)
}

/// The requirements that say the limits. `OWN` is of a phase, and no requirement asks for it.
const SPEED: &str = "NFR-03";
const MEMORY: &str = "NFR-04";
const SIZE: &str = "NFR-05";
const QUALITY: &str = "NFR-06";
const OWN: &str = "phase";

/// Something that has a limit, once it is measured.
struct Row {
    needs: &'static str,
    what: String,
    value: String,
    limit: String,
    is_met: bool,
}

/// Prints the median, which is what counts.
fn report(needs: &'static str, name: &str, mut values: Vec<f64>, target: f64, unit: &str) -> Row {
    let median = median(&mut values);
    println!(
        "{name:36} {median:6.0} {unit} (from {:.0} to {:.0}; target: less than {target:.0})",
        values[0],
        values[values.len() - 1]
    );
    Row {
        needs,
        what: name.to_owned(),
        value: format!("{median:.0} {unit}"),
        limit: format!("< {target:.0} {unit}"),
        is_met: median < target,
    }
}

/// It leaves them in order.
fn median(values: &mut [f64]) -> f64 {
    values.sort_by(f64::total_cmp);
    f64::midpoint(values[(values.len() - 1) / 2], values[values.len() / 2])
}

/// Prints the median of something without a target, and gives it.
fn report_only(name: &str, mut values: Vec<f64>, unit: &str) -> f64 {
    let median = median(&mut values);
    println!(
        "{name:44} {median:6.0} {unit} (from {:.0} to {:.0})",
        values[0],
        values[values.len() - 1]
    );
    median
}

/// The private memory of all the processes of a Leview.
struct Memory {
    /// In MB.
    whole: f64,
    /// That of each one.
    each: String,
}

/// Prints the median, and what each process had then.
fn report_memory(name: &str, mut samples: Vec<Memory>, target: f64) -> Row {
    samples.sort_by(|one, other| one.whole.total_cmp(&other.whole));
    let whole = samples.iter().map(|sample| sample.whole).collect();
    let row = report(MEMORY, name, whole, target, "MB");
    println!("  {}", samples[samples.len() / 2].each);
    row
}

/// The same with the most that there was, for what lasts for a moment.
fn report_most(name: &str, samples: Vec<Memory>, target: f64) -> Row {
    let most = samples
        .into_iter()
        .max_by(|one, other| one.whole.total_cmp(&other.whole));
    report_memory(
        &format!("{name} (most)"),
        most.into_iter().collect(),
        target,
    )
}

/// Prints the median, what almost all of them are under, and the slowest one. The first two have the target.
fn report_all(name: &str, mut values: Vec<f64>, target: f64) -> Row {
    values.sort_by(f64::total_cmp);
    let at = |part: f64| values[((values.len() - 1) as f64 * part).round() as usize];
    let (median, most) = (at(0.5), at(0.95));
    println!(
        "  {name:48} median {median:4.0} ms, 95 % under {most:4.0} ms, slowest {:4.0} ms (target: less than {target:.0})",
        at(1.0)
    );
    Row {
        needs: SPEED,
        what: name.to_owned(),
        value: format!("{most:.0} ms (95 %)"),
        limit: format!("< {target:.0} ms"),
        is_met: median < target && most < target,
    }
}

fn dropped_row(needs: &'static str, dropped: f64, all: f64) -> Row {
    let percent = dropped * 100.0 / all;
    println!(
        "{:36} {dropped:6} of {all} ({percent:.2} %; target: less than {DROPPED_PERCENT} %)",
        "Dropped frames"
    );
    Row {
        needs,
        what: "Dropped frames".to_owned(),
        value: format!("{percent:.2} %"),
        limit: format!("< {DROPPED_PERCENT} %"),
        is_met: percent < DROPPED_PERCENT,
    }
}

/// A temporary folder, which ends with this value.
struct Folder(PathBuf);

impl Folder {
    fn new() -> anyhow::Result<Self> {
        let name = format!("leview-bench-{}-{}", std::process::id(), now_us());
        let folder = std::env::temp_dir().join(name);
        fs::create_dir_all(&folder)?;
        Ok(Self(folder))
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// A Leview whose data folder is not the one of the user. It ends with this value.
struct Leview {
    first: Child,
    /// Of its trace.
    folder: Folder,
    data: PathBuf,
    started: u64,
}

/// An event of the trace.
#[derive(Deserialize)]
struct Event {
    t_us: u64,
    process: String,
    pid: u32,
    event: String,
    #[serde(default)]
    detail: String,
}

impl Leview {
    /// With an empty data folder.
    fn start(file: &Path) -> anyhow::Result<Self> {
        let folder = Folder::new()?;
        let data = folder.0.clone();
        Self::start_in(folder, data, file)
    }

    fn start_with(data: &Path, file: &Path) -> anyhow::Result<Self> {
        Self::start_in(Folder::new()?, data.to_owned(), file)
    }

    /// As Windows starts it with the user, once they have asked for it. The user is not told of here, nor Windows.
    fn start_hidden() -> anyhow::Result<Self> {
        let folder = Folder::new()?;
        let data = folder.0.clone();
        fs::write(
            data.join("settings.json"),
            r#"{"version":1,"background":true}"#,
        )?;
        Self::start_in(folder, data, Path::new(BACKGROUND_ARGUMENT))
    }

    fn start_in(folder: Folder, data: PathBuf, file: &Path) -> anyhow::Result<Self> {
        let started = now_us();
        let first = command(&folder.0, &data, file).spawn()?;
        Ok(Self {
            first,
            folder,
            data,
            started,
        })
    }

    fn command(&self, file: &Path) -> Command {
        command(&self.folder.0, &self.data, file)
    }

    fn events(&self) -> Vec<Event> {
        let trace = fs::read_to_string(self.folder.0.join("trace.jsonl")).unwrap_or_default();
        // The last line may be half written.
        trace
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// When the image number `count` was on screen.
    fn wait_for_images(&self, count: usize) -> anyhow::Result<u64> {
        Ok(self.wait_for("image_visible", count)?.t_us)
    }

    /// The event number `count` with this name.
    fn wait_for(&self, name: &str, count: usize) -> anyhow::Result<Event> {
        let start = Instant::now();
        while start.elapsed() < PATIENCE {
            if let Some(event) = self
                .events()
                .into_iter()
                .filter(|event| event.event == name)
                .nth(count - 1)
            {
                return Ok(event);
            }
            thread::sleep(Duration::from_millis(10));
        }
        bail!("{name} did not happen")
    }

    /// How long the window takes to answer, in milliseconds, again and again until that event has happened so many times.
    fn answers_until(&self, name: &str, count: usize) -> anyhow::Result<Vec<f64>> {
        let window: isize = self
            .window(&UIAutomation::new()?)?
            .get_native_window_handle()?
            .into();
        let window = NonZeroIsize::new(window).context("the window has no number")?;
        let start = Instant::now();
        let mut answers = Vec::new();
        loop {
            let has_happened = self.events().iter().filter(|it| it.event == name).count() >= count;
            let time = answer_time(window, PATIENCE).context("the window does not answer")?;
            answers.push(time.as_secs_f64() * 1000.0);
            if has_happened {
                return Ok(answers);
            }
            if start.elapsed() > PATIENCE {
                bail!("{name} did not happen");
            }
            thread::sleep(Duration::from_millis(2));
        }
    }

    /// The last number that was said with this name.
    fn last(&self, name: &str) -> Option<u64> {
        let mut events = self.events().into_iter();
        let last = events.rfind(|event| event.event == name)?;
        last.detail.parse().ok()
    }

    /// Presses a button as a screen reader does.
    fn press(&self, id: &str) -> anyhow::Result<()> {
        let button: UIInvokePattern = self.control(id)?.get_pattern()?;
        button.invoke().with_context(|| format!("pressing {id}"))
    }

    /// The same with one that cannot be pressed yet.
    fn press_when_ready(&self, id: &str) -> anyhow::Result<()> {
        let start = Instant::now();
        while !self.control(id)?.is_enabled()? {
            if start.elapsed() > PATIENCE {
                bail!("{id} cannot be pressed");
            }
            thread::sleep(STILL);
        }
        self.press(id)
    }

    /// The zoom of the image that is edited, as it is written.
    fn zoom(&self) -> anyhow::Result<u32> {
        let text = self.control("zoom-level")?.get_name()?;
        let digits: String = text.chars().filter(char::is_ascii_digit).collect();
        digits.parse().with_context(|| format!("the zoom {text}"))
    }

    /// Moves a slider of the editor so many times, up to `most`.
    fn follow_slider(
        &self,
        slider: &str,
        most: f64,
        count: usize,
        pause: Duration,
    ) -> anyhow::Result<Vec<f64>> {
        let slider: UIRangeValuePattern = self.control(slider)?.get_pattern()?;
        self.follow(count, pause, |step| {
            // From a side to the other one, so that all of them change something.
            let side = if step % 2 == 0 { 1.0 } else { -1.0 };
            Ok(slider.set_value((side * most * step as f64 / count as f64).round())?)
        })
    }

    /// Draws a stroke across the image, with so many moves of the pointer. The window hears them, and the pointer of the
    /// user stays where it is.
    fn follow_stroke(&self, count: usize, pause: Duration) -> anyhow::Result<Vec<f64>> {
        /// When a window takes the mouse for a drag, Windows may tell it where the pointer of the user is, whose button is
        /// up. That ends the stroke, and it is drawn again.
        const TRIES: usize = 6;
        let mut tries = 1;
        loop {
            match self.try_stroke(count, pause) {
                Err(error) if tries < TRIES => {
                    println!("  (a stroke ended before its time: {error})");
                    tries += 1;
                    thread::sleep(SETTLE);
                }
                times => return times,
            }
        }
    }

    fn try_stroke(&self, count: usize, pause: Duration) -> anyhow::Result<Vec<f64>> {
        let automation = UIAutomation::new()?;
        let window: isize = self.window(&automation)?.get_native_window_handle()?.into();
        let stage = self.control("image")?.get_bounding_rectangle()?;
        let (width, height) = (f64::from(stage.get_width()), f64::from(stage.get_height()));
        let at = |step: usize| {
            let part = step as f64 / count as f64;
            let across = width * (0.2 + 0.6 * part);
            let down = height * (0.5 + 0.3 * (part * 20.0).sin());
            [
                stage.get_left() + across as i32,
                stage.get_top() + down as i32,
            ]
        };
        tell_pointer(window, Press::Down, at(0))?;
        let times = self.follow(count, pause, |step| {
            Ok(tell_pointer(window, Press::Drag, at(step))?)
        });
        tell_pointer(window, Press::Up, at(count))?;
        times
    }

    /// Changes something in the editor so many times, and says how long each change took to be on screen, in milliseconds.
    /// If a later one was there first, that is what counts.
    fn follow(
        &self,
        count: usize,
        pause: Duration,
        change: impl Fn(usize) -> anyhow::Result<()>,
    ) -> anyhow::Result<Vec<f64>> {
        let before = self.last("edit_input").unwrap_or_default();
        for step in 1..=count {
            change(step)?;
            thread::sleep(pause);
        }
        let start = Instant::now();
        while self.last("edit_response") < self.last("edit_input") {
            if start.elapsed() > PATIENCE {
                bail!("the image does not follow the changes");
            }
            thread::sleep(STILL);
        }
        let events = self.events();
        let of = |name: &str| -> Vec<(u64, u64)> {
            let events = events.iter().filter(|event| event.event == name);
            let number = |event: &Event| Some((event.detail.parse().ok()?, event.t_us));
            events.filter_map(number).collect()
        };
        let responses = of("edit_response");
        let mut times = Vec::new();
        for (number, asked) in of("edit_input") {
            let shown = responses.iter().find(|(shown, _)| *shown >= number);
            if let Some((_, shown)) = shown.filter(|_| number > before) {
                times.push((shown - asked) as f64 / 1000.0);
            }
        }
        if times.len() < count / 2 {
            bail!("only {} of {count} changes were heard", times.len());
        }
        Ok(times)
    }

    fn timeline(&self) -> anyhow::Result<Timeline> {
        let window = self.window(&UIAutomation::new()?)?;
        let window = window.get_native_window_handle()?.into();
        // With its controls hidden, a move only shows them.
        let place = self.control("timeline")?.get_bounding_rectangle()?;
        let timeline = Timeline {
            window,
            left: place.get_left(),
            middle: (place.get_top() + place.get_bottom()) / 2,
            width: place.get_width(),
        };
        // If the pointer was never over the window, it only learns from the first move where it is, and from the second one that
        // it moves.
        for part in [0.4, 0.6] {
            timeline.point_at(part, AWAY)?;
            thread::sleep(STILL);
        }
        Ok(timeline)
    }

    /// The button that goes to the next file.
    fn next_button(&self) -> anyhow::Result<UIInvokePattern> {
        Ok(self.control("next")?.get_pattern()?)
    }

    /// A control. The window makes what UI Automation sees when it is first asked for it.
    fn control(&self, id: &str) -> anyhow::Result<UIElement> {
        let automation = UIAutomation::new()?;
        let start = Instant::now();
        loop {
            match self.find_control(&automation, id) {
                Err(_) if start.elapsed() < PATIENCE => thread::sleep(Duration::from_millis(50)),
                found => return found.with_context(|| format!("the control {id}")),
            }
        }
    }

    fn window(&self, automation: &UIAutomation) -> anyhow::Result<UIElement> {
        let process = Variant::from(i32::try_from(self.first.id())?);
        let is = automation.create_property_condition(UIProperty::ProcessId, process, None)?;
        Ok(automation
            .get_root_element()?
            .find_first(TreeScope::Children, &is)?)
    }

    fn find_control(&self, automation: &UIAutomation, id: &str) -> anyhow::Result<UIElement> {
        let id = Variant::from(id);
        let id = automation.create_property_condition(UIProperty::AutomationId, id, None)?;
        let window = self.window(automation)?;
        Ok(window.find_first(TreeScope::Descendants, &id)?)
    }

    /// That of the first process and of all those that it started and that Windows says are running.
    fn private_memory(&self) -> anyhow::Result<Memory> {
        let first = self.first.id();
        let events = self.events();
        let mut processes = vec![first];
        processes.extend(children(first)?);
        let (mut whole, mut each) = (0.0, Vec::new());
        for id in processes {
            let private = memory(id).with_context(|| format!("process {id}"))?.private as f64 / MB;
            let event = events.iter().find(|event| event.pid == id);
            let name = event.map_or("other", |event| event.process.as_str());
            whole += private;
            each.push(format!("{name} {private:.0}"));
        }
        Ok(Memory {
            whole,
            each: format!("{} MB", each.join(", ")),
        })
    }
}

impl Drop for Leview {
    fn drop(&mut self) {
        // Its workers end with it.
        let _ = self.first.kill();
        let _ = self.first.wait();
    }
}

fn command(folder: &Path, data: &Path, file: &Path) -> Command {
    let mut command = Command::new(program().with_file_name("trial/leview.exe"));
    command
        .arg(file)
        .env("LEVIEW_DATA_DIR", data)
        .env("LEVIEW_TRACE", folder.join("trace.jsonl"));
    command
}

fn now_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_micros() as u64)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The report is for others too.
    #[test]
    fn the_computer_is_described_without_its_name_or_that_of_its_user() {
        let text = computer().unwrap();
        println!("{text}");
        assert!(text.contains("Screen of "), "{text}");
        for name in ["COMPUTERNAME", "USERNAME"] {
            let name = std::env::var(name).unwrap();
            assert!(!text.contains(&name));
        }
    }
}
