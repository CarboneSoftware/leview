//! Where the updates come from: the releases of Leview in GitHub (architecture, section 5.9). These are the only connections
//! that Leview makes, and all that they say of the user is that somebody has this version of Leview.

use std::fs;
use std::io::{self, Read, Write};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Duration;

use futures_channel::mpsc::UnboundedSender;
use leview_core::reopen::{self, Reopened};
use leview_core::trace;
use leview_core::update::{PUBLIC_KEY, REPOSITORY, Version};
use leview_win::installer;
use ureq::http::{Response, Uri, header};
use ureq::tls::{RootCerts, TlsConfig, TlsProvider};
use ureq::{Agent, Body};

use super::verify::Expected;
use super::{News, Package, Trouble};

/// What the installer is told: to ask nothing, and to open Leview when it ends.
const ARGUMENTS: [&str; 4] = [
    "/SILENT",
    "/SUPPRESSMSGBOXES",
    "/NORESTART",
    "/AFTERUPDATE=1",
];

/// More than what GitHub says of a release with the longest text.
const ANSWER_BYTES: u64 = 2 << 20;
const SIGNATURE_BYTES: u64 = 64 << 10;
/// Twice what an installer can have today, because the versions to come have to fit too.
const INSTALLER_BYTES: u64 = 300_000_000;
/// GitHub sends each file from another address, once.
const HOPS: usize = 4;

const CONNECT_TIME: Duration = Duration::from_secs(15);
/// The longest silence in the middle of an answer.
const READ_TIME: Duration = Duration::from_secs(30);
const ANSWER_TIME: Duration = Duration::from_secs(30);
const INSTALLER_TIME: Duration = Duration::from_secs(60 * 60);

/// What is asked for, which decides who can answer.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
enum Wanted {
    Release,
    File,
}

/// Who gives the updates, and the key that they are checked with.
pub struct GitHub {
    api: String,
    site: String,
    key: Option<String>,
    /// The only place where everything has to come from, for the tests.
    only: Option<Uri>,
    agent: Agent,
}

impl GitHub {
    /// The one of the program. In what is released there is no other, whatever the environment says (P19/AC-4).
    #[cfg(not(feature = "e2e"))]
    pub fn of_program() -> Option<Self> {
        Some(Self::real())
    }

    /// The one of the end-to-end tests: a server of this computer, with the key of the test. Without them there is none, so that
    /// this Leview never asks GitHub.
    #[cfg(feature = "e2e")]
    pub fn of_program() -> Option<Self> {
        let [server, key] = ["LEVIEW_UPDATE_URL", "LEVIEW_UPDATE_KEY"].map(std::env::var);
        Self::local(&server.ok()?, key.ok())
    }

    #[cfg_attr(feature = "e2e", allow(dead_code))]
    fn real() -> Self {
        Self {
            api: "https://api.github.com".to_owned(),
            site: "https://github.com".to_owned(),
            key: PUBLIC_KEY.map(str::to_owned),
            only: None,
            agent: agent(true),
        }
    }

    /// A server such as `http://127.0.0.1:8000`. It can only be in this computer.
    #[cfg(any(test, feature = "e2e"))]
    pub fn local(server: &str, key: Option<String>) -> Option<Self> {
        let server = server.trim_end_matches('/');
        let only: Uri = server.parse().ok()?;
        let is_here = only.scheme_str() == Some("http") && only.host() == Some("127.0.0.1");
        is_here.then(|| Self {
            api: server.to_owned(),
            site: server.to_owned(),
            key,
            only: Some(only),
            agent: agent(false),
        })
    }

    /// The version of the newest release.
    pub fn latest(&self) -> Result<Version, Trouble> {
        let address = format!("{}/repos/{REPOSITORY}/releases/latest", self.api);
        let answer = self.read(&address, Wanted::Release, ANSWER_BYTES)?;
        Version::of_release(&answer).ok_or_else(|| Trouble::unreachable("it names no version"))
    }

    /// Leaves in `folder` the installer of a version, and says how it goes. What it returns has been checked, and nobody can
    /// change it any more.
    pub fn fetch(
        &self,
        version: Version,
        current: Version,
        folder: &Path,
        news: &UnboundedSender<News>,
    ) -> Result<Package, Trouble> {
        if self.key.is_none() {
            return Err(Trouble::discarded("there is no key to check it with"));
        }
        let release = format!(
            "{}/{REPOSITORY}/releases/download/{}",
            self.site,
            version.tag()
        );
        let address = format!("{release}/{}", version.signature());
        let signature = self.read(&address, Wanted::File, SIGNATURE_BYTES)?;
        let signature = String::from_utf8(signature).map_err(Trouble::discarded)?;
        let expected = Expected::new(self.key.as_deref(), &signature, version, current)
            .map_err(Trouble::discarded)?;

        fs::create_dir_all(folder).map_err(Trouble::unreachable)?;
        // Its name is made here, of three numbers.
        let path = folder.join(version.installer());
        let address = format!("{release}/{}", version.installer());
        let fetched = self.save(&address, &path, news).and_then(|()| {
            let file = installer::lock(&path).map_err(Trouble::discarded)?;
            expected.check(&file).map_err(Trouble::discarded)?;
            Ok(Package {
                version,
                path: path.clone(),
                _file: Some(file),
            })
        });
        if fetched.is_err() {
            let _ = fs::remove_file(&path);
        }
        fetched
    }

    /// Writes a file with what there is in an address.
    fn save(
        &self,
        address: &str,
        path: &Path,
        news: &UnboundedSender<News>,
    ) -> Result<(), Trouble> {
        let mut answer = self.ask(address, Wanted::File, INSTALLER_TIME)?;
        let length = answer.body().content_length();
        let length = length.ok_or_else(|| Trouble::unreachable("it does not say its length"))?;
        if !(1..=INSTALLER_BYTES).contains(&length) {
            return Err(Trouble::discarded(format!("it has {length} bytes")));
        }
        let mut body = answer
            .body_mut()
            .with_config()
            .limit(INSTALLER_BYTES)
            .reader();
        let mut file = installer::create(path).map_err(Trouble::unreachable)?;
        let mut block = vec![0; 1 << 18];
        let (mut written, mut said) = (0, 0);
        loop {
            let read = match body.read(&mut block) {
                Ok(0) => break,
                Ok(read) => read,
                Err(error) if error.kind() == io::ErrorKind::Interrupted => continue,
                Err(error) => return Err(Trouble::unreachable(error)),
            };
            file.write_all(&block[..read])
                .map_err(Trouble::unreachable)?;
            written += read as u64;
            let percent = (written.min(length) * 100 / length) as u8;
            // Nobody waits for it if Leview is ending.
            if percent != said && news.unbounded_send(News::Percent(percent)).is_err() {
                return Err(Trouble::unreachable("nobody waits for it"));
            }
            said = percent;
        }
        if written != length {
            return Err(Trouble::unreachable(format!(
                "{written} of {length} bytes have arrived"
            )));
        }
        file.sync_all().map_err(Trouble::unreachable)
    }

    /// All that there is in an address, if it is not more than that.
    fn read(&self, address: &str, wanted: Wanted, limit: u64) -> Result<Vec<u8>, Trouble> {
        let mut answer = self.ask(address, wanted, ANSWER_TIME)?;
        let body = answer.body_mut().with_config().limit(limit);
        body.read_to_vec().map_err(Trouble::unreachable)
    }

    /// Asks for an address, and for those that it leads to, only if they are of who can answer.
    fn ask(
        &self,
        address: &str,
        wanted: Wanted,
        time: Duration,
    ) -> Result<Response<Body>, Trouble> {
        let mut address = address.to_owned();
        for _ in 0..HOPS {
            let uri: Uri = address.parse().map_err(Trouble::unreachable)?;
            if !self.is_allowed(&uri, wanted) {
                let host = uri.host().unwrap_or_default();
                return Err(Trouble::unreachable(format!("it leads to {host:?}")));
            }
            let request = self.agent.get(uri).config();
            let request = request.timeout_global(Some(time)).build();
            let answer = request.call().map_err(Trouble::unreachable)?;
            let status = answer.status();
            if status.is_success() {
                return Ok(answer);
            }
            let next = answer.headers().get(header::LOCATION);
            let next = next.filter(|_| status.is_redirection());
            let Some(next) = next.and_then(|next| next.to_str().ok()) else {
                return Err(Trouble::unreachable(format!("it answers {status}")));
            };
            address = next.to_owned();
        }
        Err(Trouble::unreachable("it leads to too many places"))
    }

    fn is_allowed(&self, uri: &Uri, wanted: Wanted) -> bool {
        if let Some(only) = &self.only {
            return uri.scheme() == only.scheme() && uri.authority() == only.authority();
        }
        let is_plain = uri
            .authority()
            .is_some_and(|authority| !authority.as_str().contains('@'));
        let is_secure =
            uri.scheme_str() == Some("https") && matches!(uri.port_u16(), None | Some(443));
        let host = uri.host().unwrap_or_default();
        let is_known = match wanted {
            Wanted::Release => host == "api.github.com",
            // GitHub keeps the files under names of this domain, which have changed already.
            Wanted::File => host == "github.com" || host.ends_with(".githubusercontent.com"),
        };
        is_plain && is_secure && is_known
    }
}

/// What asks. It follows nothing by itself.
fn agent(https_only: bool) -> Agent {
    // Certificates are checked against those that Windows trusts.
    let tls = TlsConfig::builder()
        .provider(TlsProvider::NativeTls)
        .root_certs(RootCerts::PlatformVerifier)
        .build();
    let config = Agent::config_builder();
    // The one of the tests is in this computer, where a proxy does not look.
    let config = if https_only {
        config
    } else {
        config.proxy(None)
    };
    config
        .https_only(https_only)
        .tls_config(tls)
        .user_agent(concat!("Leview/", env!("LEVIEW_VERSION")))
        .max_redirects(0)
        .http_status_as_error(false)
        .timeout_connect(Some(CONNECT_TIME))
        .timeout_per_read(Some(READ_TIME))
        .build()
        .new_agent()
}

fn remember(windows: &[Reopened], data: &Path) -> Result<(), Trouble> {
    reopen::write(windows, &data.join(reopen::FILE)).map_err(Trouble::not_installed)
}

/// Writes which windows have to come back, and starts the installer.
pub fn install(package: &Package, windows: &[Reopened], data: &Path) -> Result<(), Trouble> {
    let list = data.join(reopen::FILE);
    let started =
        reopen::write(windows, &list).and_then(|()| installer::start(&package.path, &ARGUMENTS));
    started.map_err(|error| {
        let _ = fs::remove_file(&list);
        Trouble::not_installed(error)
    })
}

/// The updates for the program: GitHub, the folder of the data of Leview and a thread for each thing.
pub struct Program {
    github: Arc<GitHub>,
    data: PathBuf,
    is_automatic: bool,
}

impl Program {
    /// `is_automatic` if it can ask without the user.
    pub fn new(github: GitHub, data: PathBuf, is_automatic: bool) -> Self {
        Self {
            github: Arc::new(github),
            data,
            is_automatic,
        }
    }
}

impl super::Source for Program {
    fn is_automatic(&self) -> bool {
        self.is_automatic
    }

    fn latest(&self) -> super::Answer<Version> {
        let github = self.github.clone();
        super::in_thread(move || github.latest())
    }

    fn fetch(&self, version: Version) -> futures_channel::mpsc::UnboundedReceiver<News> {
        let (news, receiver) = futures_channel::mpsc::unbounded();
        let (github, folder) = (self.github.clone(), self.data.join(super::FOLDER));
        let _ = std::thread::Builder::new()
            .name("update".to_owned())
            .spawn(move || {
                let fetched = github.fetch(version, super::current(), &folder, &news);
                trace::event("update_fetched");
                let _ = news.unbounded_send(News::Done(fetched.map(Arc::new)));
            });
        receiver
    }

    fn install(&self, package: Arc<Package>, windows: Vec<Reopened>) -> super::Answer<()> {
        let data = self.data.clone();
        super::in_thread(move || install(&package, &windows, &data))
    }

    fn remember(&self, windows: Vec<Reopened>) -> super::Answer<()> {
        let data = self.data.clone();
        super::in_thread(move || remember(&windows, &data))
    }
}

#[cfg(test)]
mod tests;
