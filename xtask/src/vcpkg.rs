//! libheif with the two decoders that it needs, built from their source code with vcpkg at a fixed version, as
//! `native/manifest.toml` says. All of it stays in `native/cache/vcpkg`: it changes nothing of the computer.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, ensure};
use serde::Deserialize;

use crate::download::{digest, download};

const TRIPLET: &str = "x64-windows-static";
/// More than the program of vcpkg needs.
const PROGRAM_BYTES: u64 = 64 << 20;

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Vcpkg {
    /// The version of its recipes, and the commit that it has to be.
    tag: String,
    commit: String,
    /// Its program, which is published apart.
    url: String,
    sha256: String,
    /// What is built, as vcpkg writes it.
    package: String,
}

/// A library that is built, which goes inside the program.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
pub struct Library {
    pub name: String,
    pub version: String,
    pub licence: String,
    /// The address of its source code.
    pub source: String,
    /// The file that has it.
    file: String,
}

impl Vcpkg {
    /// Builds the libraries, unless those of this version are already there. It takes a few minutes.
    pub fn build(&self, cache: &Path, libraries: &[Library]) -> anyhow::Result<()> {
        let ours = crate::root().join("native").join("vcpkg");
        let folder = cache.join("vcpkg");
        let tree = folder.join("tree");
        let stamp = folder.join("made.txt");
        let made = self.stamp(&ours, libraries)?;
        let built = tree.join("installed").join(TRIPLET).join("lib");
        let is_there = || {
            libraries
                .iter()
                .all(|library| built.join(&library.file).is_file())
        };
        if fs::read_to_string(&stamp).is_ok_and(|text| text == made) && is_there() {
            return Ok(());
        }
        println!("Building libheif from its source code. It takes a few minutes…");
        if folder.exists() {
            fs::remove_dir_all(&folder)?;
        }
        fs::create_dir_all(&folder)?;
        self.clone_recipes(&tree)?;
        let program = tree.join("vcpkg.exe");
        download(&self.url, &self.sha256, PROGRAM_BYTES, &program)?;

        // What it keeps for the user goes here too.
        let local = folder.join("local");
        fs::create_dir_all(&local)?;
        let mut command = Command::new(&program);
        for (name, _) in std::env::vars_os() {
            if name.to_string_lossy().starts_with("VCPKG_") {
                command.env_remove(name);
            }
        }
        let status = command
            .arg("install")
            .arg(&self.package)
            .args(["--triplet", TRIPLET, "--host-triplet", TRIPLET])
            .arg(joined("--overlay-ports=", &ours.join("ports")))
            .arg(joined("--overlay-triplets=", &ours.join("triplets")))
            .args([
                "--binarysource=clear",
                "--disable-metrics",
                "--clean-after-build",
            ])
            .env("VCPKG_ROOT", &tree)
            .env("LOCALAPPDATA", &local)
            .env("APPDATA", &local)
            .current_dir(&tree)
            .status()
            .context("vcpkg could not start")?;
        ensure!(status.success(), "vcpkg could not build {}", self.package);
        for library in libraries {
            library.check(&tree)?;
        }
        ensure!(is_there(), "a library is missing in {}", built.display());
        fs::write(stamp, made)?;
        Ok(())
    }

    fn clone_recipes(&self, tree: &Path) -> anyhow::Result<()> {
        let status = Command::new("git")
            .args(["-c", "advice.detachedHead=false", "clone", "--quiet"])
            .args(["--depth", "1", "--branch", &self.tag])
            .arg("https://github.com/microsoft/vcpkg")
            .arg(tree)
            .status()
            .context("git could not start")?;
        ensure!(status.success(), "vcpkg could not be downloaded");
        let output = Command::new("git")
            .arg("-C")
            .arg(tree)
            .args(["rev-parse", "HEAD"])
            .output()?;
        let commit = String::from_utf8(output.stdout)?;
        ensure!(
            commit.trim() == self.commit,
            "the tag {} is the commit {} and not the one of the manifest",
            self.tag,
            commit.trim()
        );
        Ok(())
    }

    /// Everything that changes what is built.
    fn stamp(&self, ours: &Path, libraries: &[Library]) -> anyhow::Result<String> {
        let mut all = format!("{} {} {}\n", self.commit, self.sha256, self.package);
        for library in libraries {
            all += &format!("{} {}\n", library.name, library.version);
        }
        let mut files = Vec::new();
        list(ours, &mut files)?;
        files.sort();
        for file in files {
            // The same with the ends of line of any computer.
            let text = fs::read_to_string(&file)?.replace("\r\n", "\n");
            let name = file.strip_prefix(ours)?.display();
            all += &format!("{name} {}\n", digest(text.as_bytes())?);
        }
        Ok(digest(all.as_bytes())?)
    }
}

impl Library {
    /// The version that was built has to be the one that the manifest says, and with it the list of licences.
    fn check(&self, tree: &Path) -> anyhow::Result<()> {
        #[derive(Deserialize)]
        struct Described {
            packages: Vec<Package>,
        }
        #[derive(Deserialize)]
        struct Package {
            name: String,
            #[serde(rename = "versionInfo", default)]
            version: String,
        }
        let share = tree.join("installed").join(TRIPLET).join("share");
        let path = share.join(&self.name).join("vcpkg.spdx.json");
        let text = fs::read_to_string(&path).with_context(|| path.display().to_string())?;
        let described: Described = serde_json::from_str(&text)?;
        let found = described
            .packages
            .iter()
            .find(|package| package.name == self.name)
            // vcpkg adds the number of its own changes.
            .and_then(|package| package.version.split('#').next())
            .unwrap_or_default();
        ensure!(
            found == self.version,
            "{} {found} was built and the manifest says {}",
            self.name,
            self.version
        );
        Ok(())
    }
}

fn joined(option: &str, path: &Path) -> std::ffi::OsString {
    let mut option = std::ffi::OsString::from(option);
    option.push(path);
    option
}

fn list(folder: &Path, files: &mut Vec<PathBuf>) -> anyhow::Result<()> {
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        if entry.file_type()?.is_dir() {
            list(&entry.path(), files)?;
        } else {
            files.push(entry.path());
        }
    }
    Ok(())
}
