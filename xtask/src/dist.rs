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
pub const LIMIT: u64 = 150_000_000;
const PROGRAM: &str = "leview.exe";
const SOURCES: &str = "SOURCES.md";
/// What only the Leview of the tests knows (P19/AC-4).
const ONLY_FOR_TESTS: [&str; 2] = ["LEVIEW_UPDATE_URL", "LEVIEW_UPDATE_KEY"];

pub fn run() -> anyhow::Result<()> {
    let installer = Build::released().make()?;
    println!("\n{}", installer.display());
    Ok(())
}

/// An installer that is about to be made.
pub struct Build<'a> {
    pub version: &'a str,
    /// Where it is left.
    pub folder: PathBuf,
    /// It is for the tests of the updates: see [`crate::trial`].
    pub is_trial: bool,
}

impl Build<'_> {
    /// The one that users have.
    pub fn released() -> Self {
        Self {
            version: VERSION,
            folder: crate::root().join("target").join("dist"),
            is_trial: false,
        }
    }

    /// Builds the installer and says where it is.
    pub fn make(&self) -> anyhow::Result<PathBuf> {
        // Before the build, which takes minutes.
        let compiler = doctor::inno_setup().with_context(|| {
            format!(
                "Inno Setup 6 is not installed: {}",
                doctor::INNO_SETUP_INSTALL
            )
        })?;
        fetch_native::run()?;
        licences::run(true)?;
        let program = self.program()?;

        let files = self.folder.join("files");
        stage(&program, &files)?;
        if self.is_trial {
            mark(&files.join(SOURCES), self.version)?;
        }
        let installer = self.folder.join(self.installer_name());
        let _ = fs::remove_file(&installer);
        println!("Compressing…");
        let status = Command::new(compiler)
            .arg("/Q")
            .arg(format!("/DVersion={}", self.version))
            .arg(format!("/DFiles={}", files.display()))
            .arg(format!("/DOutput={}", self.folder.display()))
            .arg(format!("/DIdentity={}", self.identity()))
            .args(self.is_trial.then_some("/DTrial"))
            .arg(crate::root().join("installer").join("leview.iss"))
            .status()
            .context("Inno Setup could not start")?;
        ensure!(status.success(), "Inno Setup could not make the installer");

        let bytes = fs::metadata(&installer)
            .context("Inno Setup left no installer")?
            .len();
        check_size(bytes)?;
        println!("{}: {}", self.installer_name(), megabytes(bytes));
        Ok(installer)
    }

    /// What the script calls it. The updates look for the one of the users by this name, so a trial has another one: nobody
    /// signs it by mistake.
    fn installer_name(&self) -> String {
        if self.is_trial {
            format!("Leview-update-trial-{}-setup.exe", self.version)
        } else {
            format!("Leview-{}-setup.exe", self.version)
        }
    }

    fn identity(&self) -> &'static str {
        if self.is_trial {
            identity::TRIAL_ID
        } else {
            identity::ID
        }
    }

    /// Builds `leview.exe` and says where it is.
    fn program(&self) -> anyhow::Result<PathBuf> {
        let mut target = crate::root().join("target");
        let mut cargo = Command::new("cargo");
        cargo
            .args(["build", "--release", "--locked", "--package", "leview"])
            .current_dir(crate::root());
        if self.is_trial {
            // Apart, so that nobody takes it for the one that is released.
            target = self.folder.join("build");
            cargo
                .args(["--features", "e2e", "--target-dir"])
                .arg(&target)
                .env("LEVIEW_E2E_VERSION", self.version);
        }
        let status = cargo.status().context("cargo could not start")?;
        ensure!(status.success(), "Leview could not be built");
        let program = target.join("release").join(PROGRAM);
        let known = only_for_tests(&fs::read(&program)?);
        ensure!(
            known.is_none() != self.is_trial,
            "{} {}",
            program.display(),
            known.map_or("has not the feature e2e".to_owned(), |name| format!(
                "knows {name}, which only the one of the tests can"
            ))
        );
        Ok(program)
    }
}

/// What a program has inside that the released one cannot have.
fn only_for_tests(program: &[u8]) -> Option<&'static str> {
    ONLY_FOR_TESTS.into_iter().find(|name| {
        let wide: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
        let has = |text: &[u8]| memchr::memmem::find(program, text).is_some();
        has(name.as_bytes()) || has(&wide)
    })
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
fn stage(program: &Path, folder: &Path) -> anyhow::Result<()> {
    if folder.exists() {
        fs::remove_dir_all(folder)?;
    }
    fs::create_dir_all(folder)?;
    let root = crate::root();
    let built = root.join("target").join("release");
    let names = fetch_native::installed()?;
    for name in names {
        fs::copy(built.join(&name), folder.join(&name)).with_context(|| name.clone())?;
    }
    fs::copy(program, folder.join(PROGRAM)).context(PROGRAM)?;
    fs::copy(root.join("LICENSE"), folder.join("LICENSE.txt"))?;
    fs::copy(root.join("native/SOURCES.md"), folder.join(SOURCES))?;
    let list = fs::read_to_string(root.join(licences::LIST))?;
    fs::write(
        folder.join("THIRD-PARTY-LICENCES.txt"),
        licences_text(&list)?,
    )?;
    Ok(())
}

/// Says in a file which trial it is of. Two trials differ in nothing else but the program, which is the last file that is
/// installed, and a test has to see that those before it are put back when an installation fails.
fn mark(file: &Path, version: &str) -> anyhow::Result<()> {
    let text = fs::read_to_string(file)?;
    fs::write(file, format!("{text}\nUpdate trial {version}\n"))?;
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

    /// P19/AC-4.
    #[test]
    fn a_program_that_can_be_updated_from_elsewhere_is_not_released() {
        assert_eq!(only_for_tests(b"MZ leview"), None);
        for name in ONLY_FOR_TESTS {
            assert_eq!(only_for_tests(format!("MZ {name}!").as_bytes()), Some(name));
            let wide: Vec<u8> = name.encode_utf16().flat_map(u16::to_le_bytes).collect();
            assert_eq!(only_for_tests(&wide), Some(name));
        }
    }

    /// The installer of the tests touches nothing of the Leview of the user.
    #[test]
    fn the_installer_of_the_tests_is_another_program() {
        let script = fs::read_to_string(crate::root().join("installer/leview.iss")).unwrap();
        let mut is_only_for_users = false;
        for line in script.lines() {
            match line.trim() {
                "#ifndef Trial" => is_only_for_users = true,
                "#else" | "#endif" => is_only_for_users = false,
                line => {
                    let touches = line.contains("0B6E3B0F-6C0D")
                        || line.contains(r"{localappdata}\Leview")
                        || line.contains(r#"#define Name "Leview""#)
                        || line.contains(r#"#define Installer "Leview-" "#)
                        || line.contains("{userprograms}")
                        || line.contains("postinstall")
                        || line.contains("Tell('");
                    assert!(is_only_for_users || !touches, "{line}");
                }
            }
        }
        for line in [
            r"DefaultDirName={localappdata}\Programs\{#Name}",
            r#"Type: filesandordirs; Name: "{localappdata}\{#Name}""#,
            "VersionInfoDescription={#Name}",
            "VersionInfoProductName={#Name}",
            "OutputBaseFilename={#Installer}",
        ] {
            assert!(script.lines().any(|found| found == line), "{line}");
        }
        let of_users = Build::released();
        let trial = Build {
            is_trial: true,
            ..Build::released()
        };
        let version: leview_core::update::Version = VERSION.parse().unwrap();
        assert_eq!(of_users.installer_name(), version.installer());
        assert_ne!(trial.installer_name(), version.installer());
        assert_ne!(trial.identity(), of_users.identity());
    }

    /// P20/AC-6. Nothing else that is installed is of others: see `stage`.
    #[test]
    fn everything_of_others_that_is_installed_has_its_licence() {
        let root = crate::root();
        let list = fs::read_to_string(root.join(licences::LIST)).unwrap();
        let list: licences::List = serde_json::from_str(&list).unwrap();
        let sources = fs::read_to_string(root.join("native/SOURCES.md")).unwrap();
        let mut origins = fetch_native::origins().unwrap();
        assert_eq!(origins.len(), fetch_native::installed().unwrap().len());
        for library in fetch_native::libraries().unwrap() {
            let name = format!("{} {}", library.name, library.version);
            origins.push((name.clone(), name));
        }
        for (file, origin) in origins {
            let (name, version) = origin.rsplit_once(' ').unwrap();
            let component = list
                .components
                .iter()
                .find(|component| component.name == name && component.version == version);
            let component = component.unwrap_or_else(|| panic!("{file} has no licence"));
            assert!(!component.texts.is_empty(), "{file}");
            assert!(
                sources.contains(&file) && sources.contains(version),
                "{file}"
            );
        }
        for component in &list.components {
            // More than the note of who changed it.
            let mut texts = component.texts.iter().map(|place| &list.texts[*place]);
            assert!(texts.any(|text| text.len() > 400), "{}", component.name);
        }
    }

    /// A failure half-way cannot leave a new program with the libraries of before.
    #[test]
    fn the_program_is_the_last_file_that_changes() {
        let script = fs::read_to_string(crate::root().join("installer/leview.iss")).unwrap();
        let (_, files) = script.split_once("\n[Files]").unwrap();
        let (files, _) = files.split_once("\n[").unwrap();
        let files: Vec<_> = files
            .lines()
            .filter(|line| line.starts_with("Source:"))
            .collect();
        assert_eq!(files.len(), 2);
        assert!(files[0].contains(r#"Excludes: "leview.exe""#));
        assert!(files[1].contains(r#"{#Files}\leview.exe""#));
        assert!(
            script
                .lines()
                .any(|line| line == "AllowCancelDuringInstall=no")
        );
    }

    #[test]
    fn a_trial_says_its_version_in_a_file_that_is_not_the_program() {
        let file = std::env::temp_dir().join(format!("leview-mark-{}.md", std::process::id()));
        fs::write(&file, "# Sources\n").unwrap();
        mark(&file, "0.1.1").unwrap();
        let text = fs::read_to_string(&file).unwrap();
        fs::remove_file(&file).unwrap();
        assert_eq!(text, "# Sources\n\nUpdate trial 0.1.1\n");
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
