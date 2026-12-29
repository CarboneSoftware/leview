//! The updates that come from a server of this computer. Nothing here asks GitHub.

use std::cell::RefCell;
use std::io::{BufRead, BufReader};
use std::net::{Shutdown, TcpListener, TcpStream};
use std::sync::Mutex;
use std::sync::mpsc;
use std::{env, thread};

use futures_channel::mpsc::{UnboundedReceiver, unbounded};
use leview_core::queue::Repeat;
use leview_core::reopen::Kind;
use minisign::KeyAlgorithm;

use super::super::verify::testing::Signer;
use super::*;

const RELEASE: &str = "/repos/CarboneSoftware/leview/releases/latest";
const INSTALLER: &str = "/CarboneSoftware/leview/releases/download/v0.1.1/Leview-0.1.1-setup.exe";

type Reply = dyn Fn(&str) -> Vec<u8> + Send;

/// Answers what a test says to each path, and remembers what it was asked.
struct Server {
    address: String,
    asked: Arc<Mutex<Vec<String>>>,
}

impl Server {
    fn start(reply: impl Fn(&str) -> Vec<u8> + Send + 'static) -> Self {
        let (listener, address) = listen();
        Self::at(listener, address, reply)
    }

    fn at(
        listener: TcpListener,
        address: String,
        reply: impl Fn(&str) -> Vec<u8> + Send + 'static,
    ) -> Self {
        let asked = Arc::new(Mutex::new(Vec::new()));
        let (reply, remembered): (Box<Reply>, _) = (Box::new(reply), asked.clone());
        thread::spawn(move || {
            for stream in listener.incoming() {
                serve(stream.unwrap(), &reply, &remembered);
            }
        });
        Self { address, asked }
    }

    fn asked(&self) -> Vec<String> {
        self.asked.lock().unwrap().clone()
    }

    fn github(&self, key: &str) -> GitHub {
        GitHub::local(&self.address, Some(key.to_owned())).unwrap()
    }
}

fn listen() -> (TcpListener, String) {
    let listener = TcpListener::bind("127.0.0.1:0").unwrap();
    let address = format!("http://{}", listener.local_addr().unwrap());
    (listener, address)
}

fn serve(stream: TcpStream, reply: &Reply, asked: &Mutex<Vec<String>>) {
    let mut lines = BufReader::new(&stream).lines();
    let mut request = Vec::new();
    while let Some(Ok(line)) = lines
        .next()
        .filter(|line| line.as_ref().is_ok_and(|l| !l.is_empty()))
    {
        request.push(line);
    }
    let Some(path) = request.first().and_then(|line| line.split(' ').nth(1)) else {
        return;
    };
    let answer = reply(path);
    asked.lock().unwrap().push(request.join("\n"));
    // Who has read enough goes away.
    let _ = (&stream).write_all(&answer);
    let _ = stream.shutdown(Shutdown::Write);
}

fn answer(status: &str, headers: &str, body: &[u8]) -> Vec<u8> {
    let head = format!("HTTP/1.1 {status}\r\nConnection: close\r\n{headers}\r\n");
    [head.as_bytes(), body].concat()
}

fn whole(body: &[u8]) -> Vec<u8> {
    answer(
        "200 OK",
        &format!("Content-Length: {}\r\n", body.len()),
        body,
    )
}

fn redirect(to: &str) -> Vec<u8> {
    answer(
        "302 Found",
        &format!("Location: {to}\r\nContent-Length: 0\r\n"),
        b"",
    )
}

fn version(text: &str) -> Version {
    Version::parse(text).unwrap()
}

thread_local! {
    static FOLDERS: RefCell<usize> = const { RefCell::new(0) };
}

/// A folder for one download.
struct Folder(PathBuf);

impl Folder {
    fn new() -> Self {
        let number = FOLDERS.with_borrow_mut(|number| {
            *number += 1;
            *number
        });
        let name = format!(
            "leview-update-{}-{:?}-{number}",
            std::process::id(),
            thread::current().id()
        );
        Self(env::temp_dir().join(name))
    }

    fn files(&self) -> Vec<String> {
        let files = fs::read_dir(&self.0).into_iter().flatten();
        files
            .map(|file| file.unwrap().file_name().into_string().unwrap())
            .collect()
    }
}

impl Drop for Folder {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

fn fetch(github: &GitHub, folder: &Folder) -> (Result<Package, Trouble>, Vec<u8>) {
    let (news, mut said): (_, UnboundedReceiver<News>) = unbounded();
    let fetched = github.fetch(version("0.1.1"), version("0.1.0"), &folder.0, &news);
    drop(news);
    let mut percents = Vec::new();
    while let Ok(News::Percent(percent)) = said.try_recv() {
        percents.push(percent);
    }
    (fetched, percents)
}

/// A release of 0.1.1 with this installer and this signature.
fn release(installer: Vec<u8>, signature: String) -> Server {
    Server::start(move |path| match path {
        RELEASE => whole(br#"{"tag_name":"v0.1.1"}"#),
        INSTALLER => whole(&installer),
        _ if path == format!("{INSTALLER}.minisig") => whole(signature.as_bytes()),
        _ => answer("404 Not Found", "Content-Length: 0\r\n", b""),
    })
}

fn installer() -> Vec<u8> {
    (0..900_000_u32).map(|place| (place % 251) as u8).collect()
}

/// P19/AC-3.
#[test]
fn a_signed_installer_arrives_whole_and_the_request_says_only_the_version() {
    let signer = Signer::new(KeyAlgorithm::Ed25519);
    let installer = installer();
    let signature = signer.sign(&installer, "leview 0.1.1 x64");
    let server = release(installer.clone(), signature);
    let github = server.github(&signer.public());
    assert_eq!(github.latest().unwrap(), version("0.1.1"));
    let folder = Folder::new();
    let (package, percents) = fetch(&github, &folder);
    let package = package.unwrap();
    assert_eq!(package.path, folder.0.join("Leview-0.1.1-setup.exe"));
    assert_eq!(fs::read(&package.path).unwrap(), installer);
    assert!(percents.is_sorted() && percents.last() == Some(&100));
    assert!(
        fs::write(&package.path, "another").is_err(),
        "nobody can change it any more"
    );

    let host = server.address.trim_start_matches("http://");
    let agent = format!("leview/{}", env!("LEVIEW_VERSION"));
    for request in server.asked() {
        let request = request.to_lowercase();
        let mut lines = request.lines();
        assert!(lines.next().unwrap().starts_with("get /"));
        for line in lines {
            let (name, value) = line.split_once(": ").unwrap();
            let expected = match name {
                "host" => host,
                "user-agent" => &agent,
                "accept" => "*/*",
                _ => panic!("it also says {line}"),
            };
            assert_eq!(value, expected, "{name}");
        }
    }
}

/// P19/AC-2.
#[test]
fn what_is_not_the_signed_installer_of_that_version_is_discarded() {
    let signer = Signer::new(KeyAlgorithm::Ed25519);
    let stranger = Signer::new(KeyAlgorithm::Ed25519);
    let good = installer();
    let mut changed = good.clone();
    changed[500_000] ^= 1;
    let comment = "leview 0.1.1 x64";
    for (what, installer, signature) in [
        ("a changed byte", changed, signer.sign(&good, comment)),
        (
            "the signature of another version",
            good.clone(),
            signer.sign(&good, "leview 0.1.2 x64"),
        ),
        (
            "that of an older one",
            good.clone(),
            signer.sign(&good, "leview 0.1.0 x64"),
        ),
        ("another key", good.clone(), stranger.sign(&good, comment)),
        ("no signature", good.clone(), String::new()),
    ] {
        let server = release(installer, signature);
        let folder = Folder::new();
        let (fetched, _) = fetch(&server.github(&signer.public()), &folder);
        assert_eq!(fetched.err(), Some(Trouble::Discarded), "{what}");
        assert!(folder.files().is_empty(), "{what}");
    }
}

/// Without the key of the maintainer nothing is asked for.
#[test]
fn without_a_key_nothing_is_downloaded() {
    let server = release(installer(), String::new());
    let github = GitHub::local(&server.address, None).unwrap();
    let (fetched, _) = fetch(&github, &Folder::new());
    assert_eq!(fetched.err(), Some(Trouble::Discarded));
    assert!(server.asked().is_empty());
}

/// An older version, or the same one, is not asked for even if it is signed.
#[test]
fn an_older_version_is_not_installed() {
    let signer = Signer::new(KeyAlgorithm::Ed25519);
    let signature = signer.sign(b"old", "leview 0.1.1 x64");
    let server = release(b"old".to_vec(), signature);
    let github = server.github(&signer.public());
    for current in ["0.1.1", "0.2.0"] {
        let (news, folder) = (unbounded().0, Folder::new());
        let fetched = github.fetch(version("0.1.1"), version(current), &folder.0, &news);
        assert_eq!(fetched.err(), Some(Trouble::Discarded));
        assert!(folder.files().is_empty());
    }
    assert!(
        server
            .asked()
            .iter()
            .all(|asked| asked.contains(".minisig "))
    );
}

#[test]
fn an_installer_that_does_not_arrive_as_it_should_is_deleted() {
    let signer = Signer::new(KeyAlgorithm::Ed25519);
    let good = installer();
    let signature = signer.sign(&good, "leview 0.1.1 x64");
    let long = format!("Content-Length: {}\r\n", good.len());
    let cut = answer("200 OK", &long, &good[..good.len() / 2]);
    let huge = format!("Content-Length: {}\r\n", INSTALLER_BYTES + 1);
    let huge = answer("200 OK", &huge, &good);
    let endless = answer("200 OK", "", &good);
    let empty = whole(b"");
    for (what, reply, trouble) in [
        ("it is cut", cut, Trouble::Unreachable),
        ("it is too large", huge, Trouble::Discarded),
        ("it does not say its length", endless, Trouble::Unreachable),
        ("it is empty", empty, Trouble::Unreachable),
    ] {
        let signature = signature.clone();
        let server = Server::start(move |path| {
            if path == INSTALLER {
                reply.clone()
            } else {
                whole(signature.as_bytes())
            }
        });
        let folder = Folder::new();
        let (fetched, _) = fetch(&server.github(&signer.public()), &folder);
        assert_eq!(fetched.err(), Some(trouble), "{what}");
        assert!(folder.files().is_empty(), "{what}");
    }
}

#[test]
fn an_answer_that_is_not_of_use_is_as_no_connection() {
    let long = vec![b' '; ANSWER_BYTES as usize + 1];
    for (what, reply) in [
        (
            "too many requests",
            answer(
                "403 rate limit exceeded",
                "Content-Length: 39\r\n",
                br#"{"message":"API rate limit exceeded"}  "#,
            ),
        ),
        (
            "the same, with another code",
            answer("429 Too Many Requests", "Content-Length: 0\r\n", b""),
        ),
        ("a failure", answer("500 Oh", "Content-Length: 0\r\n", b"")),
        ("too long", whole(&long)),
        (
            "another thing",
            whole(b"<html>Sign in to this network</html>"),
        ),
        ("a strange version", whole(br#"{"tag_name":"v0.1.1/../x"}"#)),
        ("nothing", Vec::new()),
    ] {
        let server = Server::start(move |_| reply.clone());
        let asked = server.github("").latest();
        assert_eq!(asked, Err(Trouble::Unreachable), "{what}");
    }

    // Nobody listens there any more.
    let (gone, address) = listen();
    drop(gone);
    let github = GitHub::local(&address, None).unwrap();
    assert_eq!(github.latest(), Err(Trouble::Unreachable));
}

#[test]
fn it_follows_only_to_who_can_answer() {
    let (tell, other) = mpsc::channel();
    let stranger = Server::start(move |path| {
        tell.send(path.to_owned()).unwrap();
        whole(br#"{"tag_name":"v9.9.9"}"#)
    });
    let same_port = stranger.address.replace("127.0.0.1", "localhost");
    for to in [
        stranger.address.clone(),
        same_port,
        "https://github.com.example.com/x".to_owned(),
        "file:///C:/Windows/notepad.exe".to_owned(),
        "/somewhere/else".to_owned(),
        String::new(),
    ] {
        let there = to.clone();
        let server = Server::start(move |_| redirect(&there));
        let asked = server.github("").latest();
        assert_eq!(asked, Err(Trouble::Unreachable), "{to}");
        assert_eq!(server.asked().len(), 1, "{to}");
    }
    assert!(other.try_recv().is_err(), "it has asked another host");

    // Within the same one it does, but not for ever.
    let (listener, address) = listen();
    let there = address.clone();
    let server = Server::at(listener, address.clone(), move |path| match path {
        "/new" => whole(br#"{"tag_name":"v0.1.1"}"#),
        RELEASE => redirect(&format!("{there}/new")),
        _ => redirect(&format!("{there}/again")),
    });
    let github = server.github("");
    assert_eq!(github.latest(), Ok(version("0.1.1")));
    let asked = github.read(&format!("{address}/again"), Wanted::File, 10);
    assert_eq!(asked, Err(Trouble::Unreachable));
    assert_eq!(server.asked().len(), 2 + HOPS);
}

/// The hosts of the program, without asking any.
#[test]
fn only_github_can_answer_the_program() {
    let github = GitHub::real();
    let is_allowed = |address: &str, wanted| github.is_allowed(&address.parse().unwrap(), wanted);
    let api = format!("{}/repos/{REPOSITORY}/releases/latest", github.api);
    assert_eq!(
        api,
        "https://api.github.com/repos/CarboneSoftware/leview/releases/latest"
    );
    assert!(is_allowed(&api, Wanted::Release));
    assert!(!is_allowed(&api, Wanted::File));
    for address in [
        "https://github.com/CarboneSoftware/leview/releases/download/v1/x",
        "https://github.com:443/x",
        "https://objects.githubusercontent.com/x?signature=1",
        "https://release-assets.githubusercontent.com/x",
    ] {
        assert!(is_allowed(address, Wanted::File), "{address}");
        assert!(!is_allowed(address, Wanted::Release), "{address}");
    }
    for address in [
        "http://github.com/x",
        "https://github.com:8443/x",
        "https://user@github.com/x",
        "https://github.com@example.com/x",
        "https://github.com.example.com/x",
        "https://example.com/github.com",
        "https://gist.github.com/x",
        "https://notgithub.com/x",
        "https://evilgithubusercontent.com/x",
        "https://githubusercontent.com/x",
        "https://127.0.0.1/x",
        "/x",
    ] {
        for wanted in [Wanted::File, Wanted::Release] {
            assert!(!is_allowed(address, wanted), "{address}");
        }
    }
    // It asks for nothing without a certificate, even if an address of its own were wrong.
    let server = Server::start(|_| whole(b"x"));
    assert!(github.agent.get(&server.address).call().is_err());
    assert!(server.asked().is_empty());
}

#[test]
fn a_server_for_the_tests_is_in_this_computer() {
    assert!(GitHub::local("http://127.0.0.1:8000/", None).is_some());
    for address in [
        "http://example.com",
        "https://127.0.0.1",
        "http://127.0.0.1.example.com",
        "http://localhost:1",
        "",
    ] {
        assert!(GitHub::local(address, None).is_none(), "{address}");
    }
}

/// P19/AC-4: this is the program without the feature of the tests, with the variables that would change it.
#[cfg(not(feature = "e2e"))]
#[test]
fn the_environment_changes_nothing_of_what_is_released() {
    const NAME: &str = "update::github::tests::the_environment_changes_nothing_of_what_is_released";
    let test = env::current_exe().unwrap();
    if env::var_os("LEVIEW_UPDATE_URL").is_none() {
        let key = Signer::new(KeyAlgorithm::Ed25519).public();
        let mut again = std::process::Command::new(test);
        let again = again.args(["--exact", NAME]);
        let again = again.env("LEVIEW_UPDATE_URL", "http://127.0.0.1:1");
        let output = again.env("LEVIEW_UPDATE_KEY", key).output().unwrap();
        let said = String::from_utf8_lossy(&output.stdout);
        assert!(
            output.status.success() && said.contains("1 passed"),
            "{said}"
        );
        return;
    }
    let github = GitHub::of_program().unwrap();
    assert_eq!(github.api, "https://api.github.com");
    assert_eq!(github.site, "https://github.com");
    assert!(github.only.is_none() && github.agent.config().https_only());
    assert_eq!(github.key.as_deref(), PUBLIC_KEY);
}

#[test]
fn the_installer_starts_after_the_list_of_windows_is_written() {
    let folder = Folder::new();
    fs::create_dir_all(&folder.0).unwrap();
    let package = |name: &str| Package {
        version: version("0.1.1"),
        path: folder.0.join(name),
        _file: None,
    };
    let window = Reopened {
        kind: Kind::Media,
        files: vec![r"C:\1.png".into()],
        current: 0,
        position_ms: 0,
        bounds: None,
        is_maximised: false,
        order: None,
        repeat: Repeat::Off,
    };
    let windows = [window];
    let list = folder.0.join(reopen::FILE);
    let failed = install(&package("nothing.exe"), &windows, &folder.0);
    assert_eq!(failed, Err(Trouble::NotInstalled));
    assert!(!list.exists());

    // A program of Windows that does nothing with these arguments and shows no window.
    let windir = PathBuf::from(env::var_os("SystemRoot").unwrap());
    fs::copy(
        windir.join(r"System32\where.exe"),
        folder.0.join("setup.exe"),
    )
    .unwrap();
    install(&package("setup.exe"), &windows, &folder.0).unwrap();
    assert_eq!(reopen::take(&list).unwrap(), windows);
    // It has to end before its file can be deleted.
    for _ in 0..100 {
        if fs::remove_file(folder.0.join("setup.exe")).is_ok() {
            break;
        }
        thread::sleep(Duration::from_millis(50));
    }
}
