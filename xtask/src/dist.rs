//! `cargo xtask dist`: builds the installer from nothing but the repository and what `fetch-native` downloads.

use std::fmt::Write;
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, bail, ensure};
use leview_win::identity;

use crate::{doctor, fetch_native, licences};

pub const VERSION: &str = env!("CARGO_PKG_VERSION");
/// NFR-05.
const LIMIT: u64 = 150_000_000;
const PROGRAM: &str = "leview.exe";

pub fn run() -> anyhow::Result<()> {
    let installer = make()?;
    println!("\n{}", installer.display());
    Ok(())
}

/// Builds the installer and says where it is.
pub fn make() -> anyhow::Result<PathBuf> {
    // Before the build, which takes minutes.
    let compiler = doctor::inno_setup().with_context(|| {
        format!(
            "Inno Setup 6 is not installed: {}",
            doctor::INNO_SETUP_INSTALL
        )
    })?;
    fetch_native::run()?;
    licences::run(true)?;
    let status = Command::new("cargo")
        .args(["build", "--release", "--locked", "--package", "leview"])
        .current_dir(crate::root())
        .status()
        .context("cargo could not start")?;
    ensure!(status.success(), "Leview could not be built");

    let folder = crate::root().join("target").join("dist");
    let files = folder.join("files");
    stage(&files)?;
    let installer = folder.join(installer_name(VERSION));
    let _ = fs::remove_file(&installer);
    println!("Compressing…");
    let status = Command::new(compiler)
        .arg("/Q")
        .arg(format!("/DVersion={VERSION}"))
        .arg(format!("/DFiles={}", files.display()))
        .arg(format!("/DOutput={}", folder.display()))
        .arg(format!("/DIdentity={}", identity::ID))
        .arg(crate::root().join("installer").join("leview.iss"))
        .status()
        .context("Inno Setup could not start")?;
    ensure!(status.success(), "Inno Setup could not make the installer");

    let bytes = fs::metadata(&installer)
        .context("Inno Setup left no installer")?
        .len();
    check_size(bytes)?;
    println!("{}: {}", installer_name(VERSION), megabytes(bytes));
    Ok(installer)
}

pub fn installer_name(version: &str) -> String {
    format!("Leview-{version}-setup.exe")
}

pub fn megabytes(bytes: u64) -> String {
    format!("{:.1} MB", bytes as f64 / 1e6)
}

fn check_size(bytes: u64) -> anyhow::Result<()> {
    if bytes > LIMIT {
        bail!(
            "the installer has {}, and it can have {} at most",
            megabytes(bytes),
            megabytes(LIMIT)
        );
    }
    Ok(())
}

/// Leaves in `folder` what is installed, and nothing else.
fn stage(folder: &Path) -> anyhow::Result<()> {
    if folder.exists() {
        fs::remove_dir_all(folder)?;
    }
    fs::create_dir_all(folder)?;
    let root = crate::root();
    let built = root.join("target").join("release");
    let names = fetch_native::installed()?;
    let programs = names.iter().map(String::as_str).chain([PROGRAM]);
    for name in programs {
        fs::copy(built.join(name), folder.join(name)).with_context(|| name.to_owned())?;
    }
    fs::copy(root.join("LICENSE"), folder.join("LICENSE.txt"))?;
    fs::copy(root.join("native/SOURCES.md"), folder.join("SOURCES.md"))?;
    let list = fs::read_to_string(root.join(licences::LIST))?;
    fs::write(
        folder.join("THIRD-PARTY-LICENCES.txt"),
        licences_text(&list)?,
    )?;
    Ok(())
}

/// The list of licences that Leview shows, for whoever does not open it.
fn licences_text(list: &str) -> anyhow::Result<String> {
    let list: licences::List = serde_json::from_str(list).context(licences::LIST)?;
    let mut text = String::from("Leview has these components of others, each with its licence.\n");
    for component in &list.components {
        let source = component.source.as_deref().unwrap_or_default();
        write!(
            text,
            "\n{} {}\nLicence: {}\n",
            component.name, component.version, component.licence
        )?;
        if !source.is_empty() {
            writeln!(text, "Source: {source}")?;
        }
        let places: Vec<_> = component
            .texts
            .iter()
            .map(|place| (place + 1).to_string())
            .collect();
        writeln!(text, "Text: {}", places.join(", "))?;
    }
    for (place, licence) in list.texts.iter().enumerate() {
        write!(
            text,
            "\n{}\nText {}\n\n{licence}\n",
            "=".repeat(80),
            place + 1
        )?;
    }
    Ok(text)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_installer_that_is_too_big_is_refused() {
        assert!(check_size(LIMIT).is_ok());
        let error = check_size(LIMIT + 100_000).unwrap_err().to_string();
        assert_eq!(
            error,
            "the installer has 150.1 MB, and it can have 150.0 MB at most"
        );
    }

    #[test]
    fn the_licences_are_written_with_their_texts() {
        let list = fs::read_to_string(crate::root().join(licences::LIST)).unwrap();
        let text = licences_text(&list).unwrap();
        for part in [
            "\nlibmpv 0.42.0\nLicence: GPL-3.0-or-later\nSource: https://",
            "\ngpui 0.3.0\n",
            "GNU GENERAL PUBLIC LICENSE",
        ] {
            assert!(text.contains(part), "{part}");
        }
    }

    /// The addresses of the sources have to be those of what is installed.
    #[test]
    fn the_sources_name_each_download() {
        let sources = fs::read_to_string(crate::root().join("native/SOURCES.md")).unwrap();
        for url in fetch_native::addresses().unwrap() {
            assert!(sources.contains(&url), "{url} is not in native/SOURCES.md");
        }
    }

    /// The compiler refuses a script with a name that nobody has given it.
    #[test]
    fn every_shortcut_has_the_identity_of_the_program() {
        let script = fs::read_to_string(crate::root().join("installer/leview.iss")).unwrap();
        let (_, icons) = script.split_once("[Icons]").unwrap();
        let (icons, _) = icons.split_once("\n[").unwrap();
        let shortcuts: Vec<_> = icons
            .lines()
            .filter(|line| line.starts_with("Name:"))
            .collect();
        assert!(!shortcuts.is_empty());
        for shortcut in shortcuts {
            let identity = r##"; AppUserModelID: "{#Identity}""##;
            assert!(shortcut.trim_end().ends_with(identity), "{shortcut}");
        }
    }

    #[test]
    fn the_installer_says_who_made_it_in_both_languages() {
        let script = fs::read_to_string(crate::root().join("installer/leview.iss")).unwrap();
        for line in [
            "AppPublisher=Servaltek",
            "PrivilegesRequired=lowest",
            "en.BeveledLabel=Made by Servaltek",
            "es.BeveledLabel=Hecho por Servaltek",
        ] {
            assert!(script.lines().any(|found| found == line), "{line}");
        }
        let texts = |language: &str| {
            let mut names: Vec<_> = script
                .lines()
                .filter_map(|line| line.strip_prefix(language)?.split_once('='))
                .map(|(name, _)| name.to_owned())
                .collect();
            names.sort();
            names
        };
        assert_eq!(texts("en."), texts("es."));
    }
}
