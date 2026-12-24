//! `cargo xtask bench <scenario>`: how long things take and how much memory they use, with the program as
//! users have it. The times come from the events of `LEVIEW_TRACE`.

use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::time::{Duration, Instant, SystemTime, UNIX_EPOCH};
use std::{fs, thread};

use anyhow::{Context, bail};
use serde::Deserialize;

use crate::fixtures;

const RUNS: usize = 10;
/// Longest wait for a window or an image.
const PATIENCE: Duration = Duration::from_secs(30);
/// Time for a window to finish what it does after its image is on screen.
const SETTLE: Duration = Duration::from_secs(1);

/// Targets of the phase: P02/AC-1 and P02/AC-2.
const COLD_MS: f64 = 1000.0;
const WARM_MS: f64 = 500.0;
const MEMORY_MB: f64 = 200.0;

/// Time until an image of 12 megapixels is on screen, and the memory it takes.
pub fn image() -> anyhow::Result<()> {
    fixtures::run()?;
    let built = Command::new("cargo")
        .args(["build", "--release", "-p", "leview"])
        .current_dir(crate::root())
        .status()
        .context("cargo could not start")?;
    if !built.success() {
        bail!("Leview could not be built");
    }
    let images = fixtures::folder().join("image");
    let photo = images.join("photo-12mp.jpg");
    println!(
        "\nThis opens and closes windows of Leview {} times. Do not use the computer.",
        RUNS * 2
    );

    let (mut cold, mut memory) = (Vec::new(), Vec::new());
    for run in 0..RUNS {
        let leview = Leview::start(run, &photo)?;
        cold.push(leview.wait_for_images(1)? - leview.started);
        thread::sleep(SETTLE);
        memory.push(leview.private_memory()?);
    }
    let mut warm = Vec::new();
    for run in 0..RUNS {
        let leview = Leview::start(run, &images.join("sample.png"))?;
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
    if results.contains(&false) {
        bail!("a target is not met");
    }
    Ok(())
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

/// A Leview with its own data folder, so it is not the one of the user. It ends with this value.
struct Leview {
    first: Child,
    folder: PathBuf,
    started: u64,
}

/// An event of the trace.
#[derive(Deserialize)]
struct Event {
    t_us: u64,
    pid: u32,
    event: String,
}

impl Leview {
    fn start(run: usize, file: &Path) -> anyhow::Result<Self> {
        let folder = std::env::temp_dir().join(format!(
            "leview-bench-{}-{run}-{}",
            std::process::id(),
            now_us()
        ));
        fs::create_dir_all(&folder)?;
        let started = now_us();
        let first = command(&folder, file).spawn()?;
        Ok(Self {
            first,
            folder,
            started,
        })
    }

    fn command(&self, file: &Path) -> Command {
        command(&self.folder, file)
    }

    fn events(&self) -> Vec<Event> {
        let trace = fs::read_to_string(self.folder.join("trace.jsonl")).unwrap_or_default();
        // The last line may be half written.
        trace
            .lines()
            .filter_map(|line| serde_json::from_str(line).ok())
            .collect()
    }

    /// When the image number `count` was on screen.
    fn wait_for_images(&self, count: usize) -> anyhow::Result<u64> {
        let start = Instant::now();
        while start.elapsed() < PATIENCE {
            if let Some(event) = self
                .events()
                .into_iter()
                .filter(|event| event.event == "image_visible")
                .nth(count - 1)
            {
                return Ok(event.t_us);
            }
            thread::sleep(Duration::from_millis(10));
        }
        bail!("the image did not appear")
    }

    fn private_memory(&self) -> anyhow::Result<usize> {
        self.events()
            .iter()
            .filter(|event| event.event == "process_start")
            .map(|event| {
                let memory = leview_win::process::memory(event.pid)
                    .with_context(|| format!("process {}", event.pid))?;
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
        let _ = fs::remove_dir_all(&self.folder);
    }
}

fn command(folder: &Path, file: &Path) -> Command {
    let mut command = Command::new(crate::root().join("target/release/leview.exe"));
    command
        .arg(file)
        .env("LEVIEW_DATA_DIR", folder)
        .env("LEVIEW_TRACE", folder.join("trace.jsonl"));
    command
}

fn now_us() -> u64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .map_or(0, |elapsed| elapsed.as_micros() as u64)
}
