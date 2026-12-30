//! `cargo xtask release <version>`: checks, builds, signs and publishes a version (decision 0011). Nothing leaves
//! the computer until the maintainer types the version.

use std::ffi::OsStr;
use std::path::Path;
use std::process::{Command, Stdio};
use std::{fs, io};

use anyhow::{Context, anyhow, bail, ensure};
use leview_core::update::{PUBLIC_KEY, REPOSITORY, Version};
use minisign_verify::{PublicKey, Signature};
use sha2::{Digest, Sha256};

use crate::{check, dist, doctor, licences};

pub struct Options {
    /// Does everything except to sign and to publish.
    pub is_rehearsal: bool,
    pub end_to_end: bool,
}

pub fn run(version: &str, options: &Options) -> anyhow::Result<()> {
    let version: Version = version
        .parse()
        .map_err(|_| anyhow!("{version} is not a version such as 1.2.3"))?;
    let is_rehearsal = options.is_rehearsal;
    let problems = problems(version, is_rehearsal)?;
    if !problems.is_empty() {
        let list = problems.join("\n  - ");
        if !is_rehearsal {
            bail!("it cannot be released:\n  - {list}");
        }
        println!("A real release would stop here:\n  - {list}\nThe rehearsal goes on.");
    }

    // What is checked and built has to be what is published, although it takes long.
    let commit = git(&["rev-parse", "HEAD"])?;
    check::run(options.end_to_end)?;
    let installer = dist::Build::released().make()?;
    let signature = installer.with_file_name(version.signature());
    let _ = fs::remove_file(&signature);
    let notes = installer.with_file_name("notes.md");
    let sources = fs::read_to_string(crate::root().join("native/SOURCES.md"))?;
    fs::write(&notes, notes_text(version, &sha256(&installer)?, &sources))?;
    ensure!(
        git(&["rev-parse", "HEAD"])? == commit,
        "there is another commit since the checks began"
    );

    if !is_rehearsal {
        ensure!(
            git(&["status", "--porcelain"])?.is_empty(),
            "the files changed during the checks"
        );
        sign(&installer, &signature, version)?;
        check_signature(PUBLIC_KEY, &installer, &signature, version)?;
        println!("The signature is of the key that is in this version.");
    }

    println!("\nRelease {} of {REPOSITORY}", version.tag());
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
        "\nThis publishes it for everybody, and those who have Leview are told of it.\nType {version} to publish it, \
         or anything else to stop."
    );
    let mut answer = String::new();
    io::stdin().read_line(&mut answer)?;
    if answer.trim() != version.to_string() {
        println!("Nothing was published.");
        return Ok(());
    }
    publish(version, &commit, &[&installer, &signature], &notes)
}

/// Everything that prevents the release, to say it at once. A rehearsal does not ask GitHub.
fn problems(version: Version, is_rehearsal: bool) -> anyhow::Result<Vec<String>> {
    let mut problems = Vec::new();
    if version.to_string() != dist::VERSION {
        problems.push(format!(
            "the version in Cargo.toml is {}, not {version}",
            dist::VERSION
        ));
    }
    if !git(&["status", "--porcelain"])?.is_empty() {
        problems.push("there are changes that are not in a commit".to_owned());
    }
    if let Some(problem) = key_problem(PUBLIC_KEY) {
        problems.push(problem);
    }
    problems.extend(licences::unresolved()?.iter().map(licence_problem));
    let tag = version.tag();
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

/// Those who install a version without the key never get another one.
fn key_problem(key: Option<&str>) -> Option<String> {
    const PLACE: &str = "PUBLIC_KEY in crates/leview-core/src/update.rs, as docs/releasing.md says";
    match key {
        None => Some(format!("the public key of the updates is missing: {PLACE}")),
        Some(key) if PublicKey::from_base64(key).is_err() => {
            Some(format!("the public key of the updates is not one: {PLACE}"))
        }
        Some(_) => None,
    }
}

fn licence_problem(library: &String) -> String {
    format!(
        "the licence of a library is NOT RESOLVED: {library}. It needs a build without the library, or a written \
         decision of the maintainer, as docs/releasing.md says"
    )
}

/// Does what Leview does with it before it runs it.
fn check_signature(
    key: Option<&str>,
    installer: &Path,
    signature: &Path,
    version: Version,
) -> anyhow::Result<()> {
    let key = key.context("there is no public key")?;
    let key = PublicKey::from_base64(key).map_err(|error| anyhow!("the public key: {error}"))?;
    let signature = Signature::decode(&fs::read_to_string(signature)?)
        .map_err(|error| anyhow!("the signature: {error}"))?;
    ensure!(
        signature.trusted_comment() == version.trusted_comment(),
        "the signature is of {:?}",
        signature.trusted_comment()
    );
    key.verify(&fs::read(installer)?, &signature, false)
        .map_err(|error| anyhow!("the signature is not of the key in Leview: {error}"))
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
fn sign(installer: &Path, signature: &Path, version: Version) -> anyhow::Result<()> {
    println!("\nrsign asks for the password of the update key.");
    let status = Command::new("rsign")
        .arg("sign")
        .arg("-t")
        .arg(version.trusted_comment())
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

fn publish(version: Version, commit: &str, files: &[&Path], notes: &Path) -> anyhow::Result<()> {
    let tag = version.tag();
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
fn notes_text(version: Version, sha256: &str, sources: &str) -> String {
    let installer = version.installer();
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

    fn version(text: &str) -> Version {
        text.parse().unwrap()
    }

    #[test]
    fn the_version_of_the_project_is_one_that_the_updates_can_compare() {
        assert!(Version::parse(dist::VERSION).is_some());
    }

    #[test]
    fn nothing_is_published_without_the_key_of_the_updates() {
        assert!(key_problem(None).unwrap().contains("is missing"));
        assert!(key_problem(Some("RWQ")).unwrap().contains("is not one"));
        // One that is made here and signs nothing real.
        let pair = minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519);
        let pair = pair.unwrap();
        let key = pair.pk.to_base64();
        assert_eq!(key_problem(Some(&key)), None);
        let has = problems(version("99.0.0"), true).unwrap();
        let is_missing = has.iter().any(|it| it.contains("public key"));
        assert_eq!(is_missing, PUBLIC_KEY.is_none());

        let folder = std::env::temp_dir().join(format!("leview-release-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let (installer, signature) = (folder.join("setup.exe"), folder.join("setup.exe.minisig"));
        fs::write(&installer, "an installer").unwrap();
        let comment = Some("leview 1.2.3 x64");
        let signed = minisign::sign(None, &pair.sk, &b"an installer"[..], comment, None).unwrap();
        fs::write(&signature, signed.into_string()).unwrap();
        let check = |key: Option<&str>, text: &str| {
            check_signature(key, &installer, &signature, version(text)).is_ok()
        };
        assert!(check(Some(&key), "1.2.3"));
        assert!(!check(Some(&key), "1.2.4"));
        assert!(!check(None, "1.2.3"));
        let other =
            minisign::KeyPair::generate_unencrypted_keypair(minisign::KeyAlgorithm::Ed25519);
        assert!(!check(Some(&other.unwrap().pk.to_base64()), "1.2.3"));
        fs::write(&installer, "another installer").unwrap();
        assert!(!check(Some(&key), "1.2.3"));
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn nothing_is_published_with_a_licence_that_is_not_resolved() {
        let problem = licence_problem(&"thing (one.dll): it says so".to_owned());
        for part in ["NOT RESOLVED: thing (one.dll): it says so", "decision"] {
            assert!(problem.contains(part), "{problem}");
        }
        // Those that native/libraries.toml marks today, if there are any.
        let has = problems(version("99.0.0"), true).unwrap();
        let told = has.iter().filter(|it| it.contains("NOT RESOLVED")).count();
        let unresolved = licences::unresolved().unwrap();
        assert_eq!(told, unresolved.len());
        for library in &unresolved {
            assert!(has.contains(&licence_problem(library)), "{library}");
        }
    }

    #[test]
    fn the_text_has_the_maker_the_sum_and_the_sources() {
        let sources = fs::read_to_string(crate::root().join("native/SOURCES.md")).unwrap();
        let text = notes_text(version("1.2.3"), "abc", &sources);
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
    fn the_button_of_the_readme_downloads_this_version() {
        let readme = fs::read_to_string(crate::root().join("README.md")).unwrap();
        let this = version(dist::VERSION);
        let address = format!(
            "https://github.com/{REPOSITORY}/releases/download/{}/{}",
            this.tag(),
            this.installer()
        );
        assert!(readme.contains(&address), "{address}");
        let downloads = readme.matches("/releases/download/").count();
        assert_eq!(downloads, readme.matches(&address).count(), "another one");
    }

    #[test]
    fn another_version_is_a_problem() {
        let has = |text: &str| {
            let problems = problems(version(text), true).unwrap();
            problems.iter().any(|it| it.contains("in Cargo.toml"))
        };
        assert!(has("99.0.0"));
        assert!(!has(dist::VERSION));
    }
}
