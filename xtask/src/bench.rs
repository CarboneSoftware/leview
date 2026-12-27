//! `cargo xtask bench <scenario>`: how long things take and how much memory they use, with the program as
//! users have it. The times come from the events of `LEVIEW_TRACE`.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{fs, thread};

use anyhow::{Context, bail};
use leview_win::process::{children, memory};
use leview_win::sandbox::Trial;
use serde::Deserialize;
use uiautomation::UIAutomation;
use uiautomation::patterns::UIInvokePattern;
use uiautomation::types::{TreeScope, UIProperty};
use uiautomation::variants::Variant;

use crate::{fixtures, folders, songs, videos};

const RUNS: usize = 10;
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
/// P05/AC-1 and P05/AC-2.
const FIRST_SOUND_MS: f64 = 1000.0;
const AUDIO_MEMORY_MB: f64 = 100.0;
/// P04/AC-1.
const CHANGE_MS: f64 = 200.0;
/// From here on, a video uses all the memory that it is going to use.
const STEADY: Duration = Duration::from_secs(10);

/// Time until an image of 12 megapixels is on screen, and the memory it takes.
pub fn image() -> anyhow::Result<()> {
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
    let mb = memory
        .into_iter()
        .map(|bytes| bytes as f64 / f64::from(1 << 20))
        .collect();
    let results = [
        report("Visible, with Leview closed", ms(cold), COLD_MS, "ms"),
        report("Visible, with a window open", ms(warm), WARM_MS, "ms"),
        report("Private memory of all its processes", mb, MEMORY_MB, "MB"),
    ];
    println!(
        "{:36} {first_ever:6.0} ms (no target)",
        "First image ever, with Leview closed"
    );
    if results.contains(&false) {
        bail!("a target is not met");
    }
    Ok(())
}

/// Time until the first frame of a 1080p video is on screen, and how well one of 60 frames per second plays.
pub fn video() -> anyhow::Result<()> {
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
    fs::write(data.0.join("settings.json"), r#"{"version":1,"volume":0}"#)?;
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
        memory.push(leview.private_memory()? as f64 / f64::from(1 << 20));
        thread::sleep(SETTLE);
    }
    let dropped: f64 = leview.wait_for("frames_dropped", 1)?.detail.parse()?;
    let percent = dropped * 100.0 / f64::from(videos::SMOOTH_FRAMES);

    println!("\nH.264 video of 1080p at 60 frames per second, {RUNS} runs.\n");
    let results = [
        report(
            "First frame, with Leview closed",
            cold,
            FIRST_FRAME_MS,
            "ms",
        ),
        report(
            "Private memory of all its processes",
            memory,
            VIDEO_MEMORY_MB,
            "MB",
        ),
        percent < DROPPED_PERCENT,
    ];
    println!(
        "{:36} {dropped:6} of {} ({percent:.2} %; target: less than {DROPPED_PERCENT} %)",
        "Dropped frames",
        videos::SMOOTH_FRAMES
    );
    println!(
        "{:36} {first_ever:6.0} ms (no target)",
        "First frame of the first video ever"
    );
    if results.contains(&false) {
        bail!("a target is not met");
    }
    Ok(())
}

/// Time until a song sounds, and the memory it takes once its cover is on screen and nobody needs the worker that
/// read it. The song is muted, as in the other measurements, but it goes to the speakers as any other.
pub fn audio() -> anyhow::Result<()> {
    fixtures::run()?;
    let _trial = build()?;
    let song = songs::measured(&fixtures::folder().join("bench"))?;
    println!(
        "\nThis opens and closes windows of Leview {} times, for a minute and a half. Do not use the computer.",
        RUNS + 1
    );

    let data = Folder::new()?;
    fs::write(data.0.join("settings.json"), r#"{"version":1,"volume":0}"#)?;
    let (mut cold, mut described, mut early) = (Vec::new(), Vec::new(), Vec::new());
    for _ in 0..RUNS {
        let leview = Leview::start_with(&data.0, &song)?;
        let sounds = leview.wait_for("audio_started", 1)?.t_us - leview.started;
        let shown = leview.wait_for("tags_shown", 1)?.t_us - leview.started;
        cold.push(sounds as f64 / 1000.0);
        described.push(shown as f64 / 1000.0);
        thread::sleep(SETTLE);
        early.push(leview.private_memory()? as f64 / f64::from(1 << 20));
    }

    let leview = Leview::start_with(&data.0, &song)?;
    leview.wait_for("worker_idle", 1)?;
    let mut memory = Vec::new();
    for _ in 0..RUNS {
        thread::sleep(SETTLE);
        memory.push(leview.private_memory()? as f64 / f64::from(1 << 20));
    }

    println!("\nMP3 song with tags and a cover, {RUNS} runs.\n");
    let results = [
        report(
            "First sound, with Leview closed",
            cold,
            FIRST_SOUND_MS,
            "ms",
        ),
        report(
            "Private memory, without the worker of the tags",
            memory,
            AUDIO_MEMORY_MB,
            "MB",
        ),
        report(
            "Private memory in the first 30 s, with that worker",
            early,
            AUDIO_MEMORY_MB,
            "MB",
        ),
    ];
    described.sort_by(f64::total_cmp);
    println!("Title and cover on screen at {:.0} ms", described[RUNS / 2]);
    if results.contains(&false) {
        bail!("a target is not met");
    }
    Ok(())
}

/// Time from the press of Next until the next image of 12 megapixels is on screen, once per second. The button
/// is pressed as a screen reader does, without the pointer.
pub fn browse() -> anyhow::Result<()> {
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
    let is_met = report("Next image visible", changes, CHANGE_MS, "ms");
    let ms = |time: u64| time as f64 / 1000.0;
    println!(
        "Folder of 10,000 images: visible at {:.0} ms, folder read at {:.0} ms, next image in {:.0} ms (no target)",
        ms(shown),
        ms(read),
        ms(second - asked)
    );
    if !is_met {
        bail!("a target is not met");
    }
    Ok(())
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

/// Prints the median, which is what counts. It says whether it is under the target.
fn report(name: &str, mut values: Vec<f64>, target: f64, unit: &str) -> bool {
    values.sort_by(f64::total_cmp);
    let middle = values.len() / 2;
    let median = f64::midpoint(values[middle - 1], values[middle]);
    println!(
        "{name:36} {median:6.0} {unit} (from {:.0} to {:.0}; target: less than {target:.0})",
        values[0],
        values[values.len() - 1]
    );
    median < target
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

    /// The button that goes to the next file. The window makes what UI Automation sees when it is first asked
    /// for it.
    fn next_button(&self) -> anyhow::Result<UIInvokePattern> {
        let automation = UIAutomation::new()?;
        let start = Instant::now();
        loop {
            match self.find_next_button(&automation) {
                Err(_) if start.elapsed() < PATIENCE => thread::sleep(Duration::from_millis(50)),
                found => return found.context("the button Next"),
            }
        }
    }

    fn find_next_button(&self, automation: &UIAutomation) -> anyhow::Result<UIInvokePattern> {
        let is = |property, value| automation.create_property_condition(property, value, None);
        let process = i32::try_from(self.first.id())?;
        let window = automation.get_root_element()?.find_first(
            TreeScope::Children,
            &is(UIProperty::ProcessId, Variant::from(process))?,
        )?;
        let button = window.find_first(
            TreeScope::Descendants,
            &is(UIProperty::AutomationId, Variant::from("next"))?,
        )?;
        Ok(button.get_pattern()?)
    }

    /// That of the first process and of all those that it started and that Windows says are running.
    fn private_memory(&self) -> anyhow::Result<usize> {
        let first = self.first.id();
        let mut processes = children(first)?;
        processes.push(first);
        processes
            .into_iter()
            .map(|id| {
                let memory = memory(id).with_context(|| format!("process {id}"))?;
                Ok(memory.private)
            })
            .sum()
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
