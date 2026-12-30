//! `cargo xtask fetch-native`: libmpv and FFmpeg, as `native/manifest.toml` says, beside the program that
//! cargo builds, and libheif for the program to be built with it.

use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, ensure};
use serde::Deserialize;

use crate::download::download;
use crate::vcpkg::{Library, Vcpkg};

/// More than any archive needs.
const ARCHIVE_BYTES: u64 = 512 << 20;

#[derive(Deserialize)]
struct Manifest {
    archive: Vec<Archive>,
    vcpkg: Vcpkg,
    library: Vec<Library>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Archive {
    name: String,
    url: String,
    sha256: String,
    /// For people: nothing here depends on it.
    #[serde(rename = "licence")]
    _licence: String,
    #[serde(default, rename = "texts")]
    _texts: Vec<String>,
    /// Where its files go in `native/cache`.
    folder: String,
    /// The files that are taken out of the archive. They lose their folders.
    files: Vec<String>,
    /// Those that go beside the program.
    installed: Vec<String>,
}

fn cache() -> PathBuf {
    crate::root().join("native").join("cache")
}

/// The FFmpeg that makes the samples. It exists after [`run`].
pub fn ffmpeg() -> PathBuf {
    cache().join("ffmpeg").join("ffmpeg.exe")
}

fn manifest() -> anyhow::Result<Manifest> {
    const PATH: &str = "native/manifest.toml";
    let manifest = fs::read_to_string(crate::root().join(PATH)).context(PATH)?;
    toml::from_str(&manifest).context(PATH)
}

/// The files that go beside the program.
pub fn installed() -> anyhow::Result<Vec<String>> {
    let archives = manifest()?.archive.into_iter();
    Ok(archives.flat_map(|archive| archive.installed).collect())
}

/// The name and version of the archive that each one comes from.
#[cfg(test)]
pub fn origins() -> anyhow::Result<Vec<(String, String)>> {
    let archives = manifest()?.archive.into_iter();
    let files = archives.flat_map(|archive| {
        let name = archive.name;
        let installed = archive.installed.into_iter();
        installed.map(move |file| (file, name.clone()))
    });
    Ok(files.collect())
}

/// The libraries that go inside the program.
pub fn libraries() -> anyhow::Result<Vec<Library>> {
    Ok(manifest()?.library)
}

/// Where each archive and each library comes from.
#[cfg(test)]
pub fn addresses() -> anyhow::Result<Vec<String>> {
    let manifest = manifest()?;
    let archives = manifest.archive.into_iter().map(|archive| archive.url);
    let libraries = manifest.library.into_iter().map(|library| library.source);
    Ok(archives.chain(libraries).collect())
}

pub fn run() -> anyhow::Result<()> {
    let manifest = manifest()?;
    for archive in &manifest.archive {
        let folder = cache().join(&archive.folder);
        archive
            .fetch(&folder)
            .with_context(|| archive.name.clone())?;
        for profile in ["debug", "release"] {
            let program = crate::root().join("target").join(profile);
            fs::create_dir_all(&program)?;
            for name in &archive.installed {
                place(&folder.join(name), &program.join(name))
                    .with_context(|| format!("{name} in {}", program.display()))?;
            }
        }
    }
    manifest.vcpkg.build(&cache(), &manifest.library)?;
    println!(
        "libheif is built. libmpv and FFmpeg are beside the program, in target/debug and target/release"
    );
    Ok(())
}

impl Archive {
    /// Leaves its files in `folder`, unless those of this version are already there.
    fn fetch(&self, folder: &Path) -> anyhow::Result<()> {
        let stamp = folder.join("made.txt");
        let is_there = |name: &str| folder.join(file_name(name)).is_file();
        if fs::read_to_string(&stamp).is_ok_and(|text| text == self.stamp())
            && self.files.iter().all(|name| is_there(name))
        {
            return Ok(());
        }
        if folder.exists() {
            fs::remove_dir_all(folder)?;
        }
        fs::create_dir_all(folder)?;
        let extension = self.url.rsplit('.').next().unwrap_or_default();
        let archive = cache().join(format!("{}.{extension}", self.folder));
        println!("Downloading {}…", self.name);
        download(&self.url, &self.sha256, ARCHIVE_BYTES, &archive)?;
        extract(&archive, folder, &self.files)?;
        fs::remove_file(archive)?;
        fs::write(stamp, self.stamp())?;
        Ok(())
    }

    fn stamp(&self) -> String {
        format!("{} {}", self.sha256, self.files.join(" "))
    }
}

/// Takes these files out of the archive with the `tar` of Windows, which also reads ZIP and 7-Zip.
fn extract(archive: &Path, folder: &Path, files: &[String]) -> anyhow::Result<()> {
    let windows = std::env::var_os("SystemRoot").context("SystemRoot is not set")?;
    let status = Command::new(Path::new(&windows).join(r"System32\tar.exe"))
        .arg("-xf")
        .arg(archive)
        .arg("-C")
        .arg(folder)
        .args(files)
        .status()
        .context("tar could not start")?;
    ensure!(status.success(), "tar could not read the archive");
    for name in files {
        let (from, to) = (folder.join(name), folder.join(file_name(name)));
        if from != to {
            fs::rename(from, to)?;
        }
        // The folder that it leaves empty.
        if let Some((top, _)) = name.split_once('/')
            && files.last() == Some(name)
        {
            fs::remove_dir_all(folder.join(top))?;
        }
    }
    Ok(())
}

fn file_name(name: &str) -> &str {
    name.rsplit('/').next().unwrap_or(name)
}

/// Puts a file in another folder of the same disk without a second copy of its content.
fn place(from: &Path, to: &Path) -> anyhow::Result<()> {
    if let Ok(old) = fs::metadata(to) {
        let new = fs::metadata(from)?;
        if old.len() == new.len() && old.modified()? == new.modified()? {
            return Ok(());
        }
        fs::remove_file(to)?;
    }
    if fs::hard_link(from, to).is_err() {
        fs::copy(from, to)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_the_files_of_the_list_are_taken_out_without_their_folders() {
        let folder = std::env::temp_dir().join(format!("leview-native-{}", std::process::id()));
        let source = folder.join("source");
        fs::create_dir_all(source.join("top/bin")).unwrap();
        fs::write(source.join("top/bin/wanted.dll"), "wanted").unwrap();
        fs::write(source.join("top/bin/other.dll"), "other").unwrap();
        let archive = folder.join("archive.zip");
        let windows = std::env::var_os("SystemRoot").unwrap();
        let made = Command::new(Path::new(&windows).join(r"System32\tar.exe"))
            .args(["-a", "-cf"])
            .arg(&archive)
            .arg("-C")
            .arg(&source)
            .arg("top")
            .status()
            .unwrap();
        assert!(made.success());

        let out = folder.join("out");
        fs::create_dir_all(&out).unwrap();
        extract(&archive, &out, &["top/bin/wanted.dll".to_owned()]).unwrap();
        let names: Vec<_> = fs::read_dir(&out)
            .unwrap()
            .map(|entry| entry.unwrap().file_name())
            .collect();
        assert_eq!(names, ["wanted.dll"]);

        // A newer version replaces what was beside the program.
        let program = folder.join("program.dll");
        fs::write(&program, "old").unwrap();
        place(&out.join("wanted.dll"), &program).unwrap();
        assert_eq!(fs::read(&program).unwrap(), b"wanted");
        fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn the_manifest_can_be_read() {
        for archive in &manifest().unwrap().archive {
            assert!(archive.url.starts_with("https://"));
            assert_eq!(archive.sha256.len(), 64);
            for name in &archive.installed {
                assert!(archive.files.iter().any(|file| file_name(file) == name));
            }
        }
    }
}
