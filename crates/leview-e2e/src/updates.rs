//! Updates that come from this computer, for the tests of a Leview built with the feature `e2e`. The one that users have
//! does not know how to come here.
//!
//! The key is made each time that the server starts and is never written: it signs nothing real, and nobody can take it for
//! the one of the maintainer.

use std::io::{self, BufRead, BufReader, Write};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::path::{Path, PathBuf};
use std::process::{Child, Command};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{sleep, spawn};
use std::time::Duration;
use std::{env, fs, str};

use anyhow::{Context, bail};
use leview_core::update::{REPOSITORY, Version};
use leview_win::process::{children, is_running};
use leview_win::sandbox::Sandbox;
use minisign::{KeyAlgorithm, KeyPair, PublicKey, SecretKey};
use uiautomation::patterns::UIInvokePattern;
use uiautomation::types::{ControlType, TreeScope, UIProperty};
use uiautomation::variants::Variant;
use uiautomation::{UIAutomation, UIElement};

use crate::poll;

/// The variables that this Leview reads.
pub const ADDRESS: &str = "LEVIEW_UPDATE_URL";
pub const KEY: &str = "LEVIEW_UPDATE_KEY";

/// More than what Leview accepts.
const TOO_MUCH: usize = 300_000_001;

/// What the server does wrong, if anything.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Case {
    Good,
    /// It arrives in some seconds, to see how it goes.
    Slow,
    ChangedByte,
    /// The signature is of the version after it.
    AnotherVersion,
    /// The signature is of a version before it.
    OlderVersion,
    AnotherKey,
    /// The connection ends in the middle.
    Cut,
    TooLarge,
    /// It leads to another host.
    Redirect,
    /// As GitHub does with who asks too much.
    Limit,
    /// The release is older than any Leview.
    NothingNew,
}

impl Case {
    pub const ALL: [(&str, Self); 11] = [
        ("good", Self::Good),
        ("slow", Self::Slow),
        ("changed-byte", Self::ChangedByte),
        ("another-version", Self::AnotherVersion),
        ("older-version", Self::OlderVersion),
        ("another-key", Self::AnotherKey),
        ("cut", Self::Cut),
        ("too-large", Self::TooLarge),
        ("redirect", Self::Redirect),
        ("limit", Self::Limit),
        ("nothing-new", Self::NothingNew),
    ];

    pub fn named(name: &str) -> Option<Self> {
        let found = Self::ALL.into_iter().find(|(known, _)| *known == name);
        found.map(|(_, case)| case)
    }
}

/// What one version offers.
struct Release {
    case: Case,
    version: Version,
    installer: Vec<u8>,
    signature: String,
}

/// It answers until the process ends.
pub struct UpdateServer {
    /// Such as `http://127.0.0.1:50000`, for [`ADDRESS`].
    pub address: String,
    /// The public half of the key, for [`KEY`].
    pub key: String,
    asked: Arc<Mutex<Vec<String>>>,
}

impl UpdateServer {
    /// Offers an installer, whose name says its version, as GitHub does.
    pub fn start(installer: &Path, case: Case) -> anyhow::Result<Self> {
        let version = version_of(installer)
            .with_context(|| format!("{} is not the installer of a trial", installer.display()))?;
        let mut bytes = fs::read(installer).with_context(|| installer.display().to_string())?;
        let KeyPair { pk, sk } = test_key()?;
        let comment = match case {
            Case::AnotherVersion => "leview 99.0.0 x64".to_owned(),
            Case::OlderVersion => "leview 0.0.1 x64".to_owned(),
            _ => version.trusted_comment(),
        };
        let signature = match case {
            Case::AnotherKey => sign(&test_key()?.sk, &bytes, &comment)?,
            _ => sign(&sk, &bytes, &comment)?,
        };
        if case == Case::ChangedByte {
            let middle = bytes.len() / 2;
            bytes[middle] ^= 1;
        }
        let release = Release {
            case,
            version,
            installer: bytes,
            signature,
        };
        let listener = TcpListener::bind("127.0.0.1:0")?;
        let address = format!("http://{}", listener.local_addr()?);
        let asked = Arc::new(Mutex::new(Vec::new()));
        let remembered = asked.clone();
        spawn(move || {
            for stream in listener.incoming().flatten() {
                // Who has read enough goes away, and that is not a failure.
                let _ = release.serve(&stream, &remembered);
                let _ = stream.shutdown(Shutdown::Write);
            }
        });
        Ok(Self {
            address,
            key: PublicKey::to_base64(&pk),
            asked,
        })
    }

    /// Everything that was asked until now, as it came.
    pub fn asked(&self) -> Vec<String> {
        let asked = self.asked.lock().unwrap_or_else(PoisonError::into_inner);
        asked.clone()
    }
}

fn test_key() -> anyhow::Result<KeyPair> {
    Ok(KeyPair::generate_unencrypted_keypair(
        KeyAlgorithm::Ed25519,
    )?)
}

fn sign(key: &SecretKey, installer: &[u8], comment: &str) -> anyhow::Result<String> {
    let untrusted = "signature of a test key, which signs nothing real";
    let signature = minisign::sign(None, key, installer, Some(comment), Some(untrusted))?;
    Ok(signature.into_string())
}

/// `Leview-update-trial-1.2.3-setup.exe` is of 1.2.3. The server gives it the name of one for the users, which is the one that
/// Leview asks for.
fn version_of(installer: &Path) -> Option<Version> {
    let name = installer.file_name()?.to_str()?;
    let version = name.strip_prefix("Leview-update-trial-")?;
    Version::parse(version.strip_suffix("-setup.exe")?)
}

/// Where `cargo xtask update-trial` leaves everything.
pub fn trials() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../../target/update-trial")
}

/// The installers of the trials, from the oldest version to the newest one.
pub fn trial_installers() -> anyhow::Result<Vec<PathBuf>> {
    let files = fs::read_dir(trials()).context("run cargo xtask update-trial first")?;
    let files = files.flatten().map(|file| file.path());
    let mut installers: Vec<_> = files
        .filter_map(|path| Some((version_of(&path)?, path)))
        .collect();
    installers.sort();
    Ok(installers.into_iter().map(|(_, path)| path).collect())
}

/// The trial of the updates, installed as a user does. It is another program than Leview, in another folder, and it is
/// uninstalled when this value goes away.
pub struct InstalledTrial {
    folder: PathBuf,
}

impl InstalledTrial {
    /// Installs the oldest one. If there is one already, it is of somebody who is testing by hand, and it is left alone.
    pub fn oldest() -> anyhow::Result<Self> {
        let installers = trial_installers()?;
        let [first, _, ..] = &installers[..] else {
            bail!("two versions are needed: run cargo xtask update-trial");
        };
        let programs = env::var_os("LOCALAPPDATA").context("there is no LOCALAPPDATA")?;
        let folder = Path::new(&programs).join(r"Programs\Leview update trial");
        if folder.exists() {
            bail!(
                "{} is there: uninstall that trial in the settings of Windows",
                folder.display()
            );
        }
        let installed = Self { folder };
        run_quietly(first)?;
        if !installed.program().is_file() {
            bail!("the installer left no program");
        }
        Ok(installed)
    }

    /// Installs the newest one over it, as who installs without questions.
    pub fn install_newest(&self) -> anyhow::Result<()> {
        let newest = trial_installers()?.pop();
        run_quietly(&newest.context("run cargo xtask update-trial first")?)
    }

    /// Opens the newest installer as a user does, with its windows, in English.
    pub fn open_newest_installer(&self) -> anyhow::Result<Wizard> {
        let newest = trial_installers()?.pop();
        let newest = newest.context("run cargo xtask update-trial first")?;
        // Without it, it asks for the language first.
        Wizard::open(Command::new(newest).args(["/LANG=en", "/NORESTART"]))
    }

    /// The same with the uninstaller, which has the language of the last installation.
    pub fn open_uninstaller(&self) -> anyhow::Result<Wizard> {
        Wizard::open(&mut Command::new(self.folder.join("unins000.exe")))
    }

    /// Uninstalls it in the same way, and waits until nothing is left.
    pub fn uninstall(&self) -> anyhow::Result<()> {
        run_quietly(&self.folder.join("unins000.exe"))?;
        self.wait_until_uninstalled()
    }

    /// Waits until nothing is left of what was installed.
    pub fn wait_until_uninstalled(&self) -> anyhow::Result<()> {
        // It goes on in a copy of itself for a moment.
        for _ in 0..300 {
            if !self.folder.exists() {
                return Ok(());
            }
            sleep(Duration::from_millis(100));
        }
        bail!("something is left in {}", self.folder.display());
    }

    pub fn program(&self) -> PathBuf {
        self.folder.join("leview.exe")
    }

    pub fn folder(&self) -> &Path {
        &self.folder
    }

    /// The version that a file which is replaced before the program says that it is of. Nothing if it cannot be read now.
    pub fn marked_version(&self) -> Option<Version> {
        let text = fs::read_to_string(self.folder.join("SOURCES.md")).ok()?;
        let version = text.trim_end().rsplit_once("\nUpdate trial ")?.1;
        Version::parse(version)
    }

    /// What each file of the program has. The ones of the uninstaller change with each installation.
    pub fn contents(&self) -> anyhow::Result<Vec<(String, Vec<u8>)>> {
        let mut contents = Vec::new();
        for file in fs::read_dir(&self.folder)? {
            let file = file?;
            let name = file.file_name().to_string_lossy().into_owned();
            if !name.starts_with("unins") {
                let is_file = file.file_type()?.is_file();
                let bytes = is_file.then(|| fs::read(file.path())).transpose()?;
                contents.push((name, bytes.unwrap_or_default()));
            }
        }
        contents.sort();
        Ok(contents)
    }
}

impl Drop for InstalledTrial {
    fn drop(&mut self) {
        // A test may have uninstalled it.
        if self.folder.exists()
            && let Err(error) = self.uninstall()
        {
            eprintln!("the trial is still installed: {error:#}");
            return;
        }
        // The first image made it.
        let _ = Sandbox::new(false).remove();
    }
}

/// The windows of an installer or an uninstaller of the trial. Nothing of it goes on after this value.
pub struct Wizard {
    first: Child,
    /// The first one and those that it has started, which are the ones with the windows.
    processes: Vec<u32>,
    automation: UIAutomation,
}

impl Wizard {
    fn open(command: &mut Command) -> anyhow::Result<Self> {
        let automation = UIAutomation::new()?;
        let first = command.spawn()?;
        Ok(Self {
            processes: vec![first.id()],
            first,
            automation,
        })
    }

    /// Waits for a window that says `text`, and presses its button with one of these names. If the wizard asks something
    /// else instead, this fails and says what.
    pub fn answer(&mut self, text: &str, buttons: &[&str]) -> anyhow::Result<()> {
        let pressed = poll(|| {
            self.windows().iter().find_map(|window| {
                let parts = self.parts_of(window)?;
                let says = |part: &UIElement| part.get_name().is_ok_and(|name| name.contains(text));
                parts.iter().find(|part| says(part))?;
                let button = parts.iter().find(|part| {
                    let is_button = part.get_control_type().ok() == Some(ControlType::Button);
                    let is_named = |name: String| buttons.contains(&name.as_str());
                    is_button
                        && part.is_enabled().unwrap_or_default()
                        && part.get_name().is_ok_and(is_named)
                })?;
                let button = button.get_pattern::<UIInvokePattern>().ok()?;
                button.invoke().ok()
            })
        });
        if pressed.is_none() {
            bail!("{text:?} was not asked, but {:?}", self.said());
        }
        Ok(())
    }

    /// Waits until all of it ends.
    pub fn wait_for_end(&mut self) -> anyhow::Result<()> {
        let ended = poll(|| {
            self.follow();
            let _ = self.first.try_wait();
            let is_over = !self.processes.iter().any(|process| is_running(*process));
            is_over.then_some(())
        });
        if ended.is_none() {
            bail!("the wizard goes on: {:?}", self.said());
        }
        Ok(())
    }

    /// Everything that its windows say now.
    fn said(&mut self) -> Vec<String> {
        let windows = self.windows();
        let parts = windows.iter().filter_map(|window| self.parts_of(window));
        let names = parts.flatten().filter_map(|part| part.get_name().ok());
        names.filter(|name| !name.is_empty()).collect()
    }

    fn windows(&mut self) -> Vec<UIElement> {
        self.follow();
        let mut windows = Vec::new();
        for process in &self.processes {
            let found = (|| {
                let process = Variant::from(i32::try_from(*process).ok()?);
                let is_of_it = self
                    .automation
                    .create_property_condition(UIProperty::ProcessId, process, None)
                    .ok()?;
                let desktop = self.automation.get_root_element().ok()?;
                desktop.find_all(TreeScope::Children, &is_of_it).ok()
            })();
            windows.extend(found.unwrap_or_default());
        }
        windows
    }

    fn parts_of(&self, window: &UIElement) -> Option<Vec<UIElement>> {
        let all = self.automation.create_true_condition().ok()?;
        window.find_all(TreeScope::Subtree, &all).ok()
    }

    /// The one that was started first may end before the others.
    fn follow(&mut self) {
        let mut place = 0;
        while let Some(process) = self.processes.get(place).copied() {
            for child in children(process).unwrap_or_default() {
                if !self.processes.contains(&child) {
                    self.processes.push(child);
                }
            }
            place += 1;
        }
    }
}

impl Drop for Wizard {
    fn drop(&mut self) {
        self.follow();
        for process in self
            .processes
            .iter()
            .filter(|process| is_running(**process))
        {
            let _ = Command::new("taskkill")
                .args(["/F", "/PID", &process.to_string()])
                .output();
        }
        let _ = self.first.wait();
    }
}

fn run_quietly(program: &Path) -> anyhow::Result<()> {
    let status = Command::new(program)
        .args(["/VERYSILENT", "/SUPPRESSMSGBOXES", "/NORESTART"])
        .status()
        .with_context(|| program.display().to_string())?;
    if !status.success() {
        bail!("{} ended with {status}", program.display());
    }
    Ok(())
}

impl Release {
    fn serve(&self, stream: &TcpStream, asked: &Mutex<Vec<String>>) -> anyhow::Result<()> {
        let mut request = Vec::new();
        for line in BufReader::new(stream).lines() {
            let line = line?;
            if line.is_empty() {
                break;
            }
            request.push(line);
        }
        let path = request.first().and_then(|line| line.split(' ').nth(1));
        let Some(path) = path.map(str::to_owned) else {
            bail!("it is not a request");
        };
        let mut remembered = asked.lock().unwrap_or_else(PoisonError::into_inner);
        remembered.push(request.join("\n"));
        drop(remembered);
        Ok(self.answer(&path, stream)?)
    }

    fn answer(&self, path: &str, mut stream: &TcpStream) -> io::Result<()> {
        let latest = format!("/repos/{REPOSITORY}/releases/latest");
        let folder = format!("/{REPOSITORY}/releases/download/{}", self.version.tag());
        let mut send = |status: &str, headers: &str, body: &[u8]| {
            let head = format!("HTTP/1.1 {status}\r\nConnection: close\r\n{headers}\r\n");
            stream.write_all(head.as_bytes())?;
            stream.write_all(body)
        };
        let length = |bytes: usize| format!("Content-Length: {bytes}\r\n");
        if path == latest {
            return match self.case {
                Case::Limit => send("403 rate limit exceeded", &length(0), b""),
                Case::NothingNew => send("200 OK", &length(21), br#"{"tag_name":"v0.0.1"}"#),
                _ => {
                    let release = format!(r#"{{"tag_name":"{}"}}"#, self.version.tag());
                    send("200 OK", &length(release.len()), release.as_bytes())
                }
            };
        }
        if path == format!("{folder}/{}", self.version.signature()) {
            let signature = self.signature.as_bytes();
            return send("200 OK", &length(signature.len()), signature);
        }
        if path != format!("{folder}/{}", self.version.installer()) {
            return send("404 Not Found", &length(0), b"");
        }
        let whole = self.installer.len();
        match self.case {
            Case::Cut => send("200 OK", &length(whole), &self.installer[..whole / 2]),
            Case::TooLarge => send("200 OK", &length(TOO_MUCH), b"MZ"),
            Case::Redirect => {
                // This name cannot be of anyone.
                let there = "Location: http://other-host.invalid/setup.exe\r\n";
                send("302 Found", &format!("{there}{}", length(0)), b"")
            }
            Case::Slow => {
                send("200 OK", &length(whole), b"")?;
                for block in self.installer.chunks(whole.div_ceil(100).max(1)) {
                    stream.write_all(block)?;
                    sleep(Duration::from_millis(100));
                }
                Ok(())
            }
            _ => send("200 OK", &length(whole), &self.installer),
        }
    }
}

#[cfg(test)]
mod tests {
    use std::io::Read;

    use super::*;

    fn ask(server: &UpdateServer, path: &str) -> Vec<u8> {
        let address = server.address.trim_start_matches("http://");
        let mut stream = TcpStream::connect(address).unwrap();
        write!(stream, "GET {path} HTTP/1.1\r\nHost: {address}\r\n\r\n").unwrap();
        let mut answer = Vec::new();
        stream.read_to_end(&mut answer).unwrap();
        answer
    }

    fn body(answer: &[u8]) -> &[u8] {
        let end = answer.windows(4).position(|bytes| bytes == b"\r\n\r\n");
        &answer[end.unwrap() + 4..]
    }

    /// Without windows. Whether Leview accepts it is tested where it does.
    #[test]
    fn it_offers_what_each_case_says() {
        let folder = std::env::temp_dir().join(format!("leview-server-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let installer = folder.join("Leview-update-trial-1.0.1-setup.exe");
        let bytes: Vec<u8> = (0..1000_u32).map(|place| place as u8).collect();
        fs::write(&installer, &bytes).unwrap();
        let latest = "/repos/CarboneSoftware/leview/releases/latest";
        let file = "/CarboneSoftware/leview/releases/download/v1.0.1/Leview-1.0.1-setup.exe";
        for (name, case) in Case::ALL {
            assert_eq!(Case::named(name), Some(case));
            let server = UpdateServer::start(&installer, case).unwrap();
            let release = ask(&server, latest);
            let expected: &[u8] = match case {
                Case::Limit => b"",
                Case::NothingNew => br#"{"tag_name":"v0.0.1"}"#,
                _ => br#"{"tag_name":"v1.0.1"}"#,
            };
            assert_eq!(body(&release), expected, "{name}");
            let signature = ask(&server, &format!("{file}.minisig"));
            let signature =
                minisign::SignatureBox::from_string(str::from_utf8(body(&signature)).unwrap());
            let key = PublicKey::from_base64(&server.key).unwrap();
            let got = ask(&server, file);
            let is_valid = minisign::verify(
                &key,
                &signature.unwrap(),
                io::Cursor::new(body(&got)),
                true,
                false,
                false,
            );
            let is_whole = matches!(
                case,
                Case::Good
                    | Case::Slow
                    | Case::AnotherVersion
                    | Case::OlderVersion
                    | Case::Limit
                    | Case::NothingNew
            );
            assert_eq!(is_valid.is_ok(), is_whole, "{name}");
            assert_eq!(server.asked().len(), 3);
        }
        // Nor does it offer one of the users.
        for name in ["other.exe", "Leview-1.0.1-setup.exe"] {
            fs::write(folder.join(name), &bytes).unwrap();
            assert!(UpdateServer::start(&folder.join(name), Case::Good).is_err());
        }
        fs::remove_dir_all(folder).unwrap();
    }
}
