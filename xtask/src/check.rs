//! `cargo xtask check`: every check of the project, on this computer (decision 0011).

use std::process::Command;
use std::time::Instant;

use anyhow::{Context, bail};

struct Step {
    name: &'static str,
    args: &'static [&'static str],
}

const STEPS: [Step; 4] = [
    Step {
        name: "Format",
        args: &["fmt", "--all", "--check"],
    },
    Step {
        name: "Lint",
        args: &[
            "clippy",
            "--workspace",
            "--all-targets",
            "--",
            "-D",
            "warnings",
        ],
    },
    Step {
        // The Leview of the tests of the updates.
        name: "Lint with the feature e2e",
        args: &[
            "clippy",
            "--package",
            "leview",
            "--all-targets",
            "--features",
            "e2e",
            "--",
            "-D",
            "warnings",
        ],
    },
    Step {
        name: "Tests",
        args: &["test", "--workspace", "--exclude", "leview-e2e"],
    },
];

const END_TO_END: Step = Step {
    name: "End-to-end tests",
    // They take long, so all that fail are told at once.
    args: &[
        "test",
        "-p",
        "leview-e2e",
        "--no-fail-fast",
        "--",
        "--test-threads=1",
    ],
};

pub fn run(end_to_end: bool) -> anyhow::Result<()> {
    // The tests use them.
    crate::fixtures::run()?;
    crate::licences::run(true)?;
    for step in STEPS {
        step.run()?;
    }
    if end_to_end {
        println!("\nThe next tests open windows of Leview. Do not use the mouse or the keyboard.");
        END_TO_END.run()?;
    }
    println!("\nAll checks passed.");
    Ok(())
}

impl Step {
    fn run(&self) -> anyhow::Result<()> {
        println!("\n== {}: cargo {}", self.name, self.args.join(" "));
        let start = Instant::now();
        let status = Command::new("cargo")
            .args(self.args)
            .current_dir(crate::root())
            .status()
            .context("cargo could not start")?;
        if !status.success() {
            bail!("{} failed", self.name);
        }
        println!(
            "== {}: passed in {} s",
            self.name,
            start.elapsed().as_secs()
        );
        Ok(())
    }
}
