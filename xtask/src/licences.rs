//! `cargo xtask licences`: writes the list of everything by others that is in Leview, with its licences, which the
//! program shows in Settings. It fails if one is not in the allowed list (decision 0010).

use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::{Context, bail, ensure};
use serde::{Deserialize, Serialize};

use crate::fetch_native;

const TARGET: &str = "x86_64-pc-windows-msvc";
pub const LIST: &str = "crates/leview/assets/licences.json";
/// Texts for those that are published without theirs: `<component>.txt`, or `<licence>.txt` for the licences that
/// name nobody.
const TEXTS: &str = "native/licences";
const PROGRAM: &str = "leview";

/// Compatible with GPL-3.0, which is the licence of Leview.
const ALLOWED: [&str; 15] = [
    "0BSD",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-3-Clause",
    "BSL-1.0",
    "CC0-1.0",
    "GPL-3.0-or-later",
    "IJG",
    "ISC",
    "LGPL-3.0-or-later",
    "MIT",
    "MIT-0",
    "Unicode-3.0",
    "Unlicense",
    "Zlib",
];

/// How the files with a licence begin.
const NAMES: [&str; 6] = [
    "licence",
    "license",
    "copying",
    "copyright",
    "notice",
    "unlicense",
];

#[derive(Deserialize, Serialize)]
pub struct List {
    pub components: Vec<Component>,
    /// Each text once, because many components share theirs.
    pub texts: Vec<String>,
}

#[derive(Deserialize, Serialize)]
pub struct Component {
    pub name: String,
    pub version: String,
    pub licence: String,
    pub source: Option<String>,
    /// Places in [`List::texts`].
    pub texts: Vec<usize>,
}

#[derive(Deserialize)]
struct Metadata {
    packages: Vec<Package>,
    workspace_members: BTreeSet<String>,
}

#[derive(Deserialize)]
struct Package {
    id: String,
    name: String,
    version: String,
    license: Option<String>,
    repository: Option<String>,
    source: Option<String>,
    manifest_path: PathBuf,
}

#[derive(Deserialize)]
struct Native {
    archive: Vec<Archive>,
}

#[derive(Deserialize)]
struct Archive {
    name: String,
    url: String,
    licence: String,
}

/// `only_check` changes nothing, and fails if the list is not the one that there would be.
pub fn run(only_check: bool) -> anyhow::Result<()> {
    let list = make()?;
    let (components, texts) = (list.components.len(), list.texts.len());
    let content = format!("{}\n", serde_json::to_string_pretty(&list)?);
    let path = crate::root().join(LIST);
    if only_check {
        let before = fs::read_to_string(&path).unwrap_or_default();
        ensure!(
            before.replace("\r\n", "\n") == content,
            "{LIST} is not up to date: run cargo xtask licences"
        );
    } else {
        fs::write(&path, &content)?;
    }
    println!("{LIST}: {components} components and {texts} texts, all allowed");
    Ok(())
}

fn make() -> anyhow::Result<List> {
    let mut texts = Texts::default();
    let mut components = Vec::new();
    let native = fs::read_to_string(crate::root().join("native/manifest.toml"))?;
    let native: Native = toml::from_str(&native)?;
    for Archive { name, url, licence } in native.archive {
        let (name, version) = name.rsplit_once(' ').context("no version")?;
        components.push(Component {
            texts: texts.standard(name, &licence)?,
            name: name.to_owned(),
            version: version.to_owned(),
            licence,
            source: Some(url),
        });
    }
    for library in fetch_native::libraries()? {
        components.push(Component {
            texts: texts.standard(&library.name, &library.licence)?,
            name: library.name,
            version: library.version,
            licence: library.licence,
            source: Some(library.source),
        });
    }
    let licence = "MIT OR Apache-2.0";
    components.push(Component {
        name: "Rust standard library".to_owned(),
        version: rust_version()?,
        licence: licence.to_owned(),
        source: Some("https://github.com/rust-lang/rust".to_owned()),
        texts: texts.standard("Rust standard library", licence)?,
    });
    let mut wrong = Vec::new();
    let mut crates = crates()?;
    // GPUI is what the user most probably looks for.
    crates.sort_by_key(|package| {
        let name = package.name.to_lowercase();
        (name != "gpui", name, package.version.clone())
    });
    for package in crates {
        match component(&package, &mut texts) {
            Ok(component) => components.push(component),
            Err(error) => wrong.push(format!("{} {}: {error:#}", package.name, package.version)),
        }
    }
    for component in &components {
        if !is_allowed(&component.licence)? {
            wrong.push(format!(
                "{} {}: {} is not allowed",
                component.name, component.version, component.licence
            ));
        }
    }
    if !wrong.is_empty() {
        bail!("{}", wrong.join("\n"));
    }
    Ok(List {
        components,
        texts: texts.all,
    })
}

fn rust_version() -> anyhow::Result<String> {
    let output = Command::new("rustc").arg("--version").output()?;
    let said = String::from_utf8(output.stdout)?;
    let version = said.split_whitespace().nth(1);
    Ok(version
        .context("rustc does not say its version")?
        .to_owned())
}

/// Those of others that go into the program, in any order.
fn crates() -> anyhow::Result<Vec<Package>> {
    // Only `tree` leaves out what is there for the tests of the program or to build it.
    let tree = cargo(&[
        "tree",
        "--package",
        PROGRAM,
        "--edges",
        "normal",
        "--prefix",
        "none",
        "--format",
        "{p}",
        "--target",
        TARGET,
    ])?;
    let used: BTreeSet<_> = String::from_utf8(tree)?
        .lines()
        .filter_map(|line| {
            let mut words = line.split_whitespace();
            let (name, version) = (words.next()?, words.next()?);
            Some((name.to_owned(), version.trim_start_matches('v').to_owned()))
        })
        .collect();
    let metadata = cargo(&[
        "metadata",
        "--format-version",
        "1",
        "--filter-platform",
        TARGET,
    ])?;
    let Metadata {
        packages,
        workspace_members,
    } = serde_json::from_slice(&metadata)?;
    let (ours, others): (Vec<_>, Vec<_>) = packages
        .into_iter()
        .filter(|package| used.contains(&(package.name.clone(), package.version.clone())))
        .partition(|package| workspace_members.contains(&package.id));
    ensure!(
        ours.len() + others.len() == used.len(),
        "cargo tree and cargo metadata do not agree"
    );
    Ok(others)
}

fn cargo(args: &[&str]) -> anyhow::Result<Vec<u8>> {
    let output = Command::new("cargo")
        .args(args)
        .arg("--locked")
        .current_dir(crate::root())
        .output()?;
    ensure!(
        output.status.success(),
        "cargo {} failed: {}",
        args[0],
        String::from_utf8_lossy(&output.stderr)
    );
    Ok(output.stdout)
}

fn component(package: &Package, texts: &mut Texts) -> anyhow::Result<Component> {
    let licence = package.license.as_deref().context("it has no licence")?;
    // An old way of writing it.
    let licence = licence.replace(" / ", " OR ").replace('/', " OR ");
    let folder = package.manifest_path.parent().context("no folder")?;
    let mut own = own_texts(folder)?;
    // One of ours has no source: it is a copy that Leview has changed.
    if package.source.is_none() {
        let name = &package.name;
        own.insert(
            0,
            format!(
                "Leview uses a changed copy. The change is described in vendor/{name}/LEVIEW.md."
            ),
        );
    }
    let texts = if own.is_empty() {
        texts.standard(&package.name, &licence)?
    } else {
        own.into_iter().map(|text| texts.add(text)).collect()
    };
    Ok(Component {
        name: package.name.clone(),
        version: package.version.clone(),
        licence,
        source: package.repository.clone(),
        texts,
    })
}

/// The licences that a crate is published with.
fn own_texts(folder: &Path) -> anyhow::Result<Vec<String>> {
    let mut files = Vec::new();
    for entry in fs::read_dir(folder)? {
        let entry = entry?;
        let name = entry.file_name().to_string_lossy().to_lowercase();
        let is_licence = NAMES.iter().any(|start| name.starts_with(start));
        if is_licence && entry.file_type()?.is_file() {
            files.push((name, entry.path()));
        }
    }
    files.sort();
    let mut texts = Vec::new();
    for (_, path) in files {
        let text = String::from_utf8_lossy(&fs::read(&path)?).into_owned();
        // Some have only the name of a file that is not there.
        if text.lines().count() > 1 {
            texts.push(text);
        }
    }
    Ok(texts)
}

#[derive(Default)]
struct Texts {
    all: Vec<String>,
    places: BTreeMap<String, usize>,
}

impl Texts {
    fn add(&mut self, text: String) -> usize {
        let lines: Vec<_> = text
            .trim_start_matches('\u{feff}')
            .lines()
            .map(str::trim_end)
            .collect();
        let text = lines.join("\n").trim_matches('\n').to_owned();
        let place = self.all.len();
        *self.places.entry(text.clone()).or_insert_with(|| {
            self.all.push(text);
            place
        })
    }

    /// The text of ours for a component that brings none.
    fn standard(&mut self, component: &str, licence: &str) -> anyhow::Result<Vec<usize>> {
        let folder = crate::root().join(TEXTS);
        let own = folder.join(format!("{component}.txt"));
        if own.exists() {
            return Ok(vec![self.add(fs::read_to_string(own)?)]);
        }
        let found = words(licence)
            .map(|name| folder.join(format!("{name}.txt")))
            .find(|path| path.exists());
        let path = found.with_context(|| {
            format!("it has no text of {licence}: put it in {TEXTS}/{component}.txt")
        })?;
        Ok(vec![self.add(fs::read_to_string(path)?)])
    }
}

fn words(licence: &str) -> impl Iterator<Item = &str> {
    licence
        .split([' ', '(', ')'])
        .filter(|word| !word.is_empty())
}

/// Whether an SPDX expression can be met with the allowed licences.
fn is_allowed(expression: &str) -> anyhow::Result<bool> {
    let spaced = expression.replace('(', " ( ").replace(')', " ) ");
    let mut words = spaced.split_whitespace().peekable();
    let allowed = either(&mut words)?;
    ensure!(words.next().is_none(), "{expression} is not understood");
    Ok(allowed)
}

type Words<'a> = std::iter::Peekable<std::str::SplitWhitespace<'a>>;

fn either(words: &mut Words) -> anyhow::Result<bool> {
    let mut allowed = both(words)?;
    while words.next_if_eq(&"OR").is_some() {
        allowed |= both(words)?;
    }
    Ok(allowed)
}

fn both(words: &mut Words) -> anyhow::Result<bool> {
    let mut allowed = one(words)?;
    while words.next_if_eq(&"AND").is_some() {
        allowed &= one(words)?;
    }
    Ok(allowed)
}

fn one(words: &mut Words) -> anyhow::Result<bool> {
    let word = words.next().context("the licence ends too soon")?;
    if word == "(" {
        let allowed = either(words)?;
        ensure!(words.next() == Some(")"), "a parenthesis is not closed");
        return Ok(allowed);
    }
    if words.next_if_eq(&"WITH").is_some() {
        // An exception only gives more permission.
        words.next().context("the exception has no name")?;
    }
    Ok(ALLOWED.contains(&word))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn an_expression_needs_an_allowed_way_out() {
        for (licence, allowed) in [
            ("MIT", true),
            ("MIT OR Apache-2.0", true),
            ("Apache-2.0 OR GPL-2.0-only", true),
            ("GPL-2.0-only", false),
            ("MIT AND OpenSSL", false),
            ("(MIT OR OpenSSL) AND Unicode-3.0", true),
            ("Apache-2.0 WITH LLVM-exception OR SSPL-1.0", true),
            ("MIT OR Zlib AND SSPL-1.0", true),
            ("SSPL-1.0 OR Zlib AND SSPL-1.0", false),
        ] {
            assert_eq!(is_allowed(licence).unwrap(), allowed, "{licence}");
        }
        for wrong in ["", "MIT OR", "(MIT", "MIT Apache-2.0"] {
            assert!(is_allowed(wrong).is_err(), "{wrong}");
        }
    }

    #[test]
    fn a_text_is_kept_once() {
        let mut texts = Texts::default();
        assert_eq!(texts.add("One\r\nline  \r\n".to_owned()), 0);
        assert_eq!(texts.add("Two".to_owned()), 1);
        assert_eq!(texts.add("\nOne\nline".to_owned()), 0);
        assert_eq!(texts.all, ["One\nline", "Two"]);
    }
}
