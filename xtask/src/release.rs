//! `cargo xtask release <version>`: checks, builds, signs and publishes a version (decision 0011). Nothing leaves
//! the computer until the maintainer types the version.

use std::ffi::OsStr;
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::{fs, io};

use anyhow::{Context, bail, ensure};
use sha2::{Digest, Sha256};

use crate::{check, dist, doctor};

const REPOSITORY: &str = "CarboneSoftware/leview";

pub struct Options {
    /// Does everything except to sign and to publish.
    pub is_rehearsal: bool,
    pub end_to_end: bool,
}

pub fn run(version: &str, options: &Options) -> anyhow::Result<()> {
    let is_rehearsal = options.is_rehearsal;
    let problems = problems(version, is_rehearsal)?;
    if !problems.is_empty() {
        let list = problems.join("\n  - ");
        if !is_rehearsal {
            bail!("it cannot be released:\n  - {list}");
        }
        println!("A real release would stop here:\n  - {list}\nThe rehearsal goes on.");
    }

    check::run(options.end_to_end)?;
    let installer = dist::make()?;
    let signature = signature(&installer);
    let _ = fs::remove_file(&signature);
    let notes = installer.with_file_name("notes.md");
    let sources = fs::read_to_string(crate::root().join("native/SOURCES.md"))?;
    fs::write(&notes, notes_text(version, &sha256(&installer)?, &sources))?;
    let commit = git(&["rev-parse", "HEAD"])?;

    if !is_rehearsal {
        // The checks and the build must have been of what is published.
        ensure!(
            git(&["status", "--porcelain"])?.is_empty(),
            "the files changed during the checks"
        );
        sign(&installer, &signature, version)?;
    }

    println!("\nRelease {} of {REPOSITORY}", tag(version));
    println!("  Commit: {commit}");
    describe(&installer)?;
    if is_rehearsal {
        println!("  {} (not signed in a rehearsal)", signature.display());
    } else {
        describe(&signature)?;
    }
    println!("  Text: {}", notes.display());
    if is_rehearsal {
        println!("\nThis was a rehearsal: nothing was signed and nothing left this computer.");
        return Ok(());
    }

    println!(
        "\nThis publishes it for everybody. The first public version must have the update key inside: without it, \
         those who install it never get another one.\nType {version} to publish it, or anything else to stop."
    );
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    if answer.trim() != version {
        println!("Nothing was published.");
        return Ok(());
    }
    publish(version, &commit, &[&installer, &signature], &notes)
}

fn tag(version: &str) -> String {
    format!("v{version}")
}

fn signature(installer: &Path) -> PathBuf {
    let mut name = installer.as_os_str().to_owned();
    name.push(".minisig");
    PathBuf::from(name)
}

/// What the updates look for in the signature (architecture, section 5.9).
fn trusted_comment(version: &str) -> String {
    format!("leview {version} x64")
}

/// Everything that prevents the release, to say it at once. A rehearsal does not ask GitHub.
fn problems(version: &str, is_rehearsal: bool) -> anyhow::Result<Vec<String>> {
    let mut problems = Vec::new();
    if version != dist::VERSION {
        problems.push(format!(
            "the version in Cargo.toml is {}, not {version}",
            dist::VERSION
        ));
    }
    if !git(&["status", "--porcelain"])?.is_empty() {
        problems.push("there are changes that are not in a commit".to_owned());
    }
    let tag = tag(version);
    if !git(&["tag", "--list", &tag])?.is_empty() {
        problems.push(format!("the tag {tag} already exists"));
    } else if !is_rehearsal && !git(&["ls-remote", "--tags", "origin", &tag])?.is_empty() {
        problems.push(format!("the tag {tag} already exists on GitHub"));
    }
    if git(&["branch", "--remotes", "--contains", "HEAD"])?.is_empty() {
        problems.push("this commit is not on GitHub".to_owned());
    }
    for (name, version, install) in [
        ("rsign", doctor::rsign(), doctor::RSIGN_INSTALL),
        ("GitHub CLI", doctor::github(), doctor::GITHUB_INSTALL),
    ] {
        if version.is_none() {
            problems.push(format!("{name} is not installed: {install}"));
        }
    }
    Ok(problems)
}

fn git(args: &[&str]) -> anyhow::Result<String> {
    let output = Command::new("git")
        .args(args)
        .current_dir(crate::root())
        .env("GIT_TERMINAL_PROMPT", "0")
        .stderr(Stdio::inherit())
        .output()
        .context("git could not start")?;
    ensure!(output.status.success(), "git {} failed", args.join(" "));
    Ok(String::from_utf8(output.stdout)?.trim().to_owned())
}

/// The maintainer types the password in `rsign`, which reads the key. Neither passes through here.
fn sign(installer: &Path, signature: &Path, version: &str) -> anyhow::Result<()> {
    println!("\nrsign asks for the password of the update key.");
    let status = Command::new("rsign")
        .arg("sign")
        .arg("-t")
        .arg(trusted_comment(version))
        .arg("-x")
        .arg(signature)
        .arg(installer)
        .status()
        .context("rsign could not start")?;
    ensure!(
        status.success() && signature.is_file(),
        "the installer was not signed"
    );
    Ok(())
}

fn publish(version: &str, commit: &str, files: &[&Path], notes: &Path) -> anyhow::Result<()> {
    let tag = tag(version);
    let title = format!("Leview {version}");
    let args = [
        "release",
        "create",
        &tag,
        "--repo",
        REPOSITORY,
        "--target",
        commit,
        "--title",
        &title,
        "--notes-file",
    ];
    let status = Command::new("gh")
        .args(args)
        .arg(notes)
        .args(files.iter().map(|file| file.as_os_str()))
        .status()
        .context("gh could not start")?;
    ensure!(status.success(), "GitHub did not publish the release");
    Ok(())
}

fn describe(file: &Path) -> anyhow::Result<()> {
    let bytes = fs::metadata(file)?.len();
    println!("  {}", file.display());
    println!("    {} ({bytes} bytes)", dist::megabytes(bytes));
    println!("    SHA-256 {}", sha256(file)?);
    Ok(())
}

fn sha256(file: impl AsRef<OsStr>) -> anyhow::Result<String> {
    let digest = Sha256::digest(fs::read(Path::new(file.as_ref()))?);
    Ok(digest.iter().map(|byte| format!("{byte:02x}")).collect())
}

/// The text of the release. The sources go in it because of the licence of mpv and FFmpeg.
fn notes_text(version: &str, sha256: &str, sources: &str) -> String {
    let installer = dist::installer_name(version);
    // Below the title of this text.
    let sources: Vec<_> = sources
        .lines()
        .map(|line| match line.starts_with('#') {
            true => format!("#{line}"),
            false => line.to_owned(),
        })
        .collect();
    format!(
        "Leview {version} for Windows 11 x64. Made by Servaltek.\n\n\
         Download `{installer}` and open it. It needs no administrator.\n\n\
         SHA-256: `{sha256}`\n\n{}\n",
        sources.join("\n")
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_names_are_those_that_the_updates_look_for() {
        assert_eq!(tag("1.2.3"), "v1.2.3");
        assert_eq!(trusted_comment("1.2.3"), "leview 1.2.3 x64");
        let installer = Path::new(r"C:\dist").join(dist::installer_name("1.2.3"));
        assert_eq!(
            signature(&installer),
            Path::new(r"C:\dist\Leview-1.2.3-setup.exe.minisig")
        );
    }

    #[test]
    fn the_text_has_the_maker_the_sum_and_the_sources() {
        let sources = fs::read_to_string(crate::root().join("native/SOURCES.md")).unwrap();
        let text = notes_text("1.2.3", "abc", &sources);
        for part in [
            "Made by Servaltek",
            "`Leview-1.2.3-setup.exe`",
            "SHA-256: `abc`",
            "\n## Source code of the programs inside Leview\n",
            "\n### Libraries inside `libmpv-2.dll`\n",
        ] {
            assert!(text.contains(part), "{part}");
        }
        // GitHub accepts no more.
        assert!(text.len() < 125_000);
    }

    #[test]
    fn another_version_is_a_problem() {
        let has = |version: &str| {
            let problems = problems(version, true).unwrap();
            problems.iter().any(|it| it.contains("in Cargo.toml"))
        };
        assert!(has("99.0.0"));
        assert!(!has(dist::VERSION));
    }
}
