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

/// The libraries inside the programs of others, with the licence of each one.
const LIBRARIES: &str = "native/libraries.toml";
/// Where the source code of those libraries is.
const SOURCES: &str = "native/SOURCES.md";
/// The address of those that SOURCES.md names by their package.
const PACKAGES: &str = "https://repo.msys2.org/mingw/sources";

/// Compatible with GPL-3.0, which is the licence of Leview. Only GPL-2.0 and later allow the change to 3.0, but every
/// LGPL-2.1 does, in its section 3.
const ALLOWED: [&str; 32] = [
    "0BSD",
    "Apache-2.0",
    "BSD-2-Clause",
    "BSD-2-Clause-Patent",
    "BSD-3-Clause",
    "BSD-3-Clause-Clear",
    "BSL-1.0",
    "CC0-1.0",
    "FTL",
    "GPL-2.0-or-later",
    "GPL-3.0-only",
    "GPL-3.0-or-later",
    "IJG",
    "ISC",
    "LGPL-2.0-or-later",
    "LGPL-2.1-only",
    "LGPL-2.1-or-later",
    "LGPL-3.0-or-later",
    "MIT",
    "MIT-0",
    "MIT-Modern-Variant",
    "MPL-2.0",
    "TU-Berlin-2.0",
    "Unicode-3.0",
    "Unicode-DFS-2016",
    "Unlicense",
    "WTFPL",
    "ZPL-2.1",
    "Zlib",
    "bzip2-1.0.6",
    "curl",
    "libpng-2.0",
];

/// Licences that only one component can have. That of Inno Setup is of a program apart, the one that uninstalls Leview. That
/// of NVIDIA is of some files of glslang, and asks to keep its text and not to use its name.
const ALLOWED_IN: [(&str, &str); 2] = [
    ("InnoSetup", "Inno Setup (unins000.exe)"),
    ("LicenseRef-NVIDIA-glslang", "shaderc (libmpv-2.dll)"),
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
    /// What there is of it besides its licence.
    #[serde(default)]
    texts: Vec<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Libraries {
    library: Vec<Library>,
}

/// A library that comes already built inside a program of others.
#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Library {
    program: String,
    name: String,
    revision: String,
    licence: String,
    /// Where it comes from, when SOURCES.md does not say it.
    source: Option<String>,
    texts: Vec<String>,
    /// Why a licence that is not allowed is still to be resolved. It is told each time, and nothing is released
    /// meanwhile.
    unresolved: Option<String>,
    /// The document where the maintainer decided to include it with a licence that is not allowed.
    decision: Option<String>,
}

impl Library {
    /// As the list of licences names it.
    fn title(&self) -> String {
        format!("{} ({})", self.name, self.program)
    }

    /// What is wrong with its licence and with what is said about it.
    fn problem(&self) -> anyhow::Result<Option<String>> {
        let (title, licence) = (self.title(), &self.licence);
        Ok(
            match (
                is_allowed(licence, &title)?,
                &self.unresolved,
                &self.decision,
            ) {
                (true, None, None) | (false, Some(_), None) => None,
                (true, ..) => Some(format!(
                    "{title}: {licence} is allowed, so it needs neither unresolved nor decision"
                )),
                (false, None, None) => Some(format!(
                    "{title}: {licence} is not allowed, and it has no decision"
                )),
                (false, Some(_), Some(_)) => Some(format!(
                    "{title}: it has a decision, so it is not unresolved"
                )),
                (false, None, Some(file)) if !crate::root().join(file).is_file() => {
                    Some(format!("{title}: there is no {file}"))
                }
                (false, None, Some(_)) => None,
            },
        )
    }
}

/// A row of the tables of SOURCES.md: the program, the library and its revision.
type Row = (String, String, String);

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
    println!("{LIST}: {components} components and {texts} texts");
    for library in unresolved()? {
        eprintln!("NOT RESOLVED: {library}");
    }
    Ok(())
}

fn make() -> anyhow::Result<List> {
    let mut texts = Texts::default();
    let mut components = Vec::new();
    let native = fs::read_to_string(crate::root().join("native/manifest.toml"))?;
    let native: Native = toml::from_str(&native)?;
    for Archive {
        name,
        url,
        licence,
        texts: more,
    } in native.archive
    {
        let (name, version) = name.rsplit_once(' ').context("no version")?;
        let mut places = texts.standard(name, &licence)?;
        places.extend(texts.read(&more)?);
        components.push(Component {
            texts: places,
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
        if !is_allowed(&component.licence, &component.name)? {
            wrong.push(format!(
                "{} {}: {} is not allowed",
                component.name, component.version, component.licence
            ));
        }
    }
    if !wrong.is_empty() {
        bail!("{}", wrong.join("\n"));
    }
    // The last ones, because nobody chooses them one by one.
    components.extend(inside(&mut texts)?);
    Ok(List {
        components,
        texts: texts.all,
    })
}

fn libraries() -> anyhow::Result<Vec<Library>> {
    let list = fs::read_to_string(crate::root().join(LIBRARIES)).context(LIBRARIES)?;
    let list: Libraries = toml::from_str(&list).context(LIBRARIES)?;
    Ok(list.library)
}

/// The libraries whose licence is still to be resolved, each with the reason. Nothing is released while there are.
pub fn unresolved() -> anyhow::Result<Vec<String>> {
    Ok(unresolved_of(&libraries()?))
}

fn unresolved_of(libraries: &[Library]) -> Vec<String> {
    let told = |library: &Library| {
        let reason = library.unresolved.as_ref()?;
        Some(format!("{}: {reason}", library.title()))
    };
    libraries.iter().filter_map(told).collect()
}

/// The libraries inside the programs of others.
fn inside(texts: &mut Texts) -> anyhow::Result<Vec<Component>> {
    let library = libraries()?;
    let sources = fs::read_to_string(crate::root().join(SOURCES)).context(SOURCES)?;
    let mut sources = rows(&sources);
    let (mut components, mut wrong) = (Vec::new(), Vec::new());
    for library in library {
        wrong.extend(library.problem()?);
        let name = library.title();
        let version = short(&library.revision);
        let row = (library.program, library.name, library.revision);
        let Some(source) = library.source.or_else(|| sources.remove(&row)) else {
            wrong.push(format!("{name} {}: it is not in {SOURCES}", row.2));
            continue;
        };
        match texts.read(&library.texts) {
            Ok(texts) if texts.is_empty() => wrong.push(format!("{name}: it has no text")),
            Ok(texts) => components.push(Component {
                name,
                version,
                licence: library.licence,
                source: Some(source),
                texts,
            }),
            Err(error) => wrong.push(format!("{name}: {error:#}")),
        }
    }
    for (program, name, revision) in sources.into_keys() {
        wrong.push(format!(
            "{name} {revision}, inside {program}: it is not in {LIBRARIES}"
        ));
    }
    ensure!(wrong.is_empty(), "{}", wrong.join("\n"));
    components.sort_by_key(|component| component.name.to_lowercase());
    Ok(components)
}

/// The libraries that SOURCES.md says that are inside each program, with the address of their source code.
fn rows(sources: &str) -> BTreeMap<Row, String> {
    let mut rows = BTreeMap::new();
    let mut program = None;
    for line in sources.lines() {
        if let Some(title) = line.strip_prefix("## ") {
            program = title
                .strip_prefix("Libraries inside `")
                .and_then(|rest| rest.split('`').next());
        }
        let (Some(program), Some(row)) = (program, line.strip_prefix("| ")) else {
            continue;
        };
        let (name, rest) = row.split_once(" | ").unwrap_or_default();
        // The revision is the first thing that is written as code. The titles of the tables have none.
        let Some(revision) = rest.split('`').nth(1) else {
            continue;
        };
        let source = rest.split(' ').next().unwrap_or_default();
        let source = if source.starts_with("https://") {
            source
        } else {
            PACKAGES
        };
        let row = (program.to_owned(), name.to_owned(), revision.to_owned());
        rows.insert(row, source.to_owned());
    }
    rows
}

/// A revision as it is read in a list: a commit with its first digits, and a package without its name.
fn short(revision: &str) -> String {
    let is_commit = revision.len() == 40 && revision.chars().all(|c| c.is_ascii_hexdigit());
    if is_commit {
        return revision[..12].to_owned();
    }
    let mut parts = revision.rsplitn(3, '-');
    match (parts.next(), parts.next(), parts.next()) {
        (Some(release), Some(version), Some(name)) if name.starts_with("mingw-w64-") => {
            format!("{version}-{release}")
        }
        _ => revision.to_owned(),
    }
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

    /// Those of some files of [`TEXTS`].
    fn read(&mut self, files: &[String]) -> anyhow::Result<Vec<usize>> {
        let folder = crate::root().join(TEXTS);
        let read = |file: &String| fs::read_to_string(folder.join(file)).context(file.clone());
        files.iter().map(|file| Ok(self.add(read(file)?))).collect()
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

/// Whether the SPDX expression of a component can be met with the allowed licences.
fn is_allowed(expression: &str, component: &str) -> anyhow::Result<bool> {
    let spaced = expression.replace('(', " ( ").replace(')', " ) ");
    let mut words = spaced.split_whitespace().peekable();
    let allowed = either(&mut words, component)?;
    ensure!(words.next().is_none(), "{expression} is not understood");
    Ok(allowed)
}

type Words<'a> = std::iter::Peekable<std::str::SplitWhitespace<'a>>;

fn either(words: &mut Words, component: &str) -> anyhow::Result<bool> {
    let mut allowed = both(words, component)?;
    while words.next_if_eq(&"OR").is_some() {
        allowed |= both(words, component)?;
    }
    Ok(allowed)
}

fn both(words: &mut Words, component: &str) -> anyhow::Result<bool> {
    let mut allowed = one(words, component)?;
    while words.next_if_eq(&"AND").is_some() {
        allowed &= one(words, component)?;
    }
    Ok(allowed)
}

fn one(words: &mut Words, component: &str) -> anyhow::Result<bool> {
    let word = words.next().context("the licence ends too soon")?;
    if word == "(" {
        let allowed = either(words, component)?;
        ensure!(words.next() == Some(")"), "a parenthesis is not closed");
        return Ok(allowed);
    }
    if words.next_if_eq(&"WITH").is_some() {
        // An exception only gives more permission.
        words.next().context("the exception has no name")?;
    }
    Ok(ALLOWED.contains(&word) || ALLOWED_IN.contains(&(word, component)))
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
            assert_eq!(is_allowed(licence, "thing").unwrap(), allowed, "{licence}");
        }
        for wrong in ["", "MIT OR", "(MIT", "MIT Apache-2.0"] {
            assert!(is_allowed(wrong, "thing").is_err(), "{wrong}");
        }
    }

    #[test]
    fn some_licences_are_allowed_only_in_one_component() {
        for (licence, component) in ALLOWED_IN {
            assert!(is_allowed(licence, component).unwrap());
            assert!(is_allowed(&format!("MIT AND {licence}"), component).unwrap());
            for other in ["thing", "zlib (ffmpeg.exe)", "Inno Setup (ffmpeg.exe)"] {
                assert!(!is_allowed(licence, other).unwrap(), "{licence} in {other}");
            }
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

    /// P20/AC-6: a library that comes built inside another program is not in any list of Cargo.
    #[test]
    fn each_library_inside_a_program_is_found_in_the_sources() {
        let sources = "\
| Program | `none` |

## Libraries inside `libmpv-2.dll`

FFmpeg: commit `baa68e68b34e2de912eb7e94342cebd2545f05ed`.

| Library | Repository | Revision |
| --- | --- | --- |
| aom | https://aomedia.googlesource.com/aom | `9ace39e02a34992b83fc7f7f2bfbbd2e79348c74` |
| libarchive | https://github.com/libarchive/libarchive | `4dde`, 3.9.0dev |

## Libraries inside `ffmpeg.exe` and `ffprobe.exe`

| Library | Package | How it is known |
| --- | --- | --- |
| libiconv | `mingw-w64-libiconv-1.19-1` or `1.19.1-1` | By its date |

## Known security notices of FFmpeg

| Notice | Where |
| --- | --- |
| CVE | `x` |
";
        let rows: Vec<_> = rows(sources)
            .into_iter()
            .map(|((program, name, revision), source)| [program, name, revision, source])
            .collect();
        assert_eq!(
            rows,
            [
                [
                    "ffmpeg.exe",
                    "libiconv",
                    "mingw-w64-libiconv-1.19-1",
                    PACKAGES
                ],
                [
                    "libmpv-2.dll",
                    "aom",
                    "9ace39e02a34992b83fc7f7f2bfbbd2e79348c74",
                    "https://aomedia.googlesource.com/aom"
                ],
                [
                    "libmpv-2.dll",
                    "libarchive",
                    "4dde",
                    "https://github.com/libarchive/libarchive"
                ],
            ]
        );
    }

    #[test]
    fn a_revision_is_short_enough_to_be_read() {
        for (revision, expected) in [
            ("9ace39e02a34992b83fc7f7f2bfbbd2e79348c74", "9ace39e02a34"),
            ("mingw-w64-bzip2-1.0.8-4", "1.0.8-4"),
            ("v3.15.3-196-ge0425ecc02", "v3.15.3-196-ge0425ecc02"),
            ("1.3.8", "1.3.8"),
        ] {
            assert_eq!(short(revision), expected);
        }
    }

    /// P20/AC-6.
    #[test]
    fn the_libraries_inside_the_programs_have_their_licence() {
        let mut texts = Texts::default();
        let components = inside(&mut texts).unwrap();
        let sources = fs::read_to_string(crate::root().join(SOURCES)).unwrap();
        // One more: that of Inno Setup.
        assert_eq!(components.len(), rows(&sources).len() + 1);
        // The window of the licences knows them by both.
        let mut names: Vec<_> = components
            .iter()
            .map(|component| (&component.name, &component.version))
            .collect();
        names.sort();
        names.dedup();
        assert_eq!(names.len(), components.len());
        for name in ["libass", "freetype", "x264", "openssl", "LuaJIT", "zlib"] {
            let name = format!("{name} (libmpv-2.dll)");
            assert!(components.iter().any(|one| one.name == name), "{name}");
        }
    }

    #[test]
    fn a_licence_that_is_not_allowed_is_unresolved_until_it_has_a_decision() {
        let library = |licence: &str, more: &str| {
            let text = format!(
                "[[library]]\nprogram = \"one.dll\"\nname = \"thing\"\nrevision = \"1\"\nlicence = \"{licence}\"\n\
                 texts = []\n{more}"
            );
            let list: Libraries = toml::from_str(&text).unwrap();
            let problem = list.library[0].problem().unwrap();
            (unresolved_of(&list.library), problem)
        };
        let unresolved = "unresolved = \"it says so\"\n";
        // Any file that is there.
        let decision = "decision = \"AGENTS.md\"\n";
        let told = vec!["thing (one.dll): it says so".to_owned()];
        assert_eq!(library("GPL-2.0-only", unresolved), (told, None));
        assert_eq!(library("GPL-2.0-only", decision), (Vec::new(), None));
        assert_eq!(library("MIT", ""), (Vec::new(), None));
        let both = format!("{unresolved}{decision}");
        for (licence, more, expected) in [
            ("GPL-2.0-only", "", "is not allowed"),
            (
                "GPL-2.0-only",
                "decision = \"none.md\"",
                "there is no none.md",
            ),
            ("GPL-2.0-only", &both, "it is not unresolved"),
            ("MIT", unresolved, "it needs neither"),
            ("MIT", decision, "it needs neither"),
        ] {
            let problem = library(licence, more).1.unwrap();
            assert!(problem.contains(expected), "{problem}");
        }
    }

    /// A text that nobody uses is of a revision of before.
    #[test]
    fn every_text_of_a_library_is_used() {
        let root = crate::root();
        let used = [LIBRARIES, "native/manifest.toml"]
            .map(|file| fs::read_to_string(root.join(file)).unwrap())
            .concat();
        for entry in fs::read_dir(root.join(TEXTS).join("libraries")).unwrap() {
            let name = entry.unwrap().file_name().into_string().unwrap();
            assert!(used.contains(&format!("\"libraries/{name}\"")), "{name}");
        }
    }
}
