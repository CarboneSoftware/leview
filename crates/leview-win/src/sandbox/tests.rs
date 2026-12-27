//! P09/AC-2: this program runs again in the sandbox, as a worker that a broken file has taken over, and tries to
//! reach what is outside. The profile is that of the tests, and they remove it.

use std::fs;
use std::io::{ErrorKind, Read};
use std::net::{SocketAddr, TcpListener, TcpStream};
use std::path::PathBuf;
use std::sync::{Mutex, PoisonError};
use std::time::Duration;

use leview_core::ipc::OpenRequest;
use windows::Win32::System::Memory::{
    MEM_COMMIT, MEM_RESERVE, PAGE_EXECUTE_READWRITE, VirtualAlloc,
};

use super::*;
use crate::instance::{self, Instance};
use crate::process::{Confinement, Worker};

/// Direct2D draws in the sandbox, without the graphics card and without making instructions, the same bytes as outside
/// (decision 0006). It is slower there.
#[test]
fn a_picture_is_drawn_in_the_sandbox_as_outside() {
    const MARK: &str = "leview drawing";
    let name = "sandbox::tests::a_picture_is_drawn_in_the_sandbox_as_outside";
    let drawn = || {
        let marks = crate::drawing::testing::marks();
        let sum = |bytes: &[u8]| {
            let add = |sum: u64, byte: &u8| sum.wrapping_mul(31).wrapping_add((*byte).into());
            bytes.iter().fold(7, add)
        };
        format!(
            "marks {:?}",
            marks.iter().map(|bytes| sum(bytes)).collect::<Vec<_>>()
        )
    };
    if std::env::args().any(|text| text == MARK) {
        println!("{}", drawn());
        return;
    }
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let copy = Copy::new("drawing");
    let text = inside(&copy, &["--exact", name, "--nocapture", "--", MARK]);
    assert!(text.contains(&drawn()), "{text}");
}

/// There is one profile for all the tests.
static ONE: Mutex<()> = Mutex::new(());

/// A folder with a copy of this program, because its permissions change.
struct Copy {
    folder: PathBuf,
    program: PathBuf,
}

impl Copy {
    fn new(name: &str) -> Self {
        let folder = std::env::temp_dir().join(format!("leview-{name}-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        let program = folder.join("copy.exe");
        fs::copy(std::env::current_exe().unwrap(), &program).unwrap();
        Self { folder, program }
    }
}

impl Drop for Copy {
    fn drop(&mut self) {
        let _ = Sandbox::new(false).remove();
        let _ = fs::remove_dir_all(&self.folder);
    }
}

/// What the program inside says of each thing that it tries.
fn inside(copy: &Copy, arguments: &[&str]) -> String {
    let confinement = Confinement {
        sandbox: Some(Sandbox::new(false)),
        ..Confinement::of_memory(1 << 30)
    };
    let (worker, mut answer) = Worker::tool(&copy.program, arguments, &confinement).unwrap();
    assert!(is_confined(worker.id()).unwrap());
    let mut text = String::new();
    answer.read_to_string(&mut text).unwrap();
    text
}

#[test]
fn a_process_in_the_sandbox_reaches_nothing() {
    const MARK: &str = "leview sandbox";
    let name = "sandbox::tests::a_process_in_the_sandbox_reaches_nothing";
    let given: Vec<_> = std::env::args().collect();
    if let Some(mark) = given.iter().position(|text| text == MARK) {
        let [secret, shared, new, port, pipe] = &given[mark + 1..] else {
            panic!("other arguments");
        };
        let port: SocketAddr = port.parse().unwrap();
        println!("read {:?}", fs::read(secret).map_err(|error| error.kind()));
        println!(
            "list {:?}",
            fs::read_dir(Path::new(secret).parent().unwrap())
                .map(drop)
                .map_err(|error| error.kind())
        );
        println!(
            "write {:?}",
            fs::write(new, "x").map_err(|error| error.kind())
        );
        println!(
            "shared {:?}",
            fs::read(shared).map_err(|error| error.kind())
        );
        let instance = fs::OpenOptions::new().read(true).write(true).open(pipe);
        println!(
            "pipe {:?}",
            instance.map(drop).map_err(|error| error.kind())
        );
        println!("code {}", can_make_code());
        // Inside there is no network at all, and then the library of Rust panics.
        let connect = move || TcpStream::connect_timeout(&port, Duration::from_secs(2));
        let connected = std::thread::spawn(connect).join();
        println!("connect {}", connected.is_ok_and(|result| result.is_ok()));
        let child = std::process::Command::new("cmd").arg("/c").spawn();
        println!("start {}", child.is_ok());
        println!("end");
        return;
    }

    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let copy = Copy::new("sandbox");
    let secret = copy.folder.join("secret.txt");
    let new = copy.folder.join("new.txt");
    fs::write(&secret, "secret").unwrap();
    // One that every packaged application can read.
    let shared = copy.folder.join("shared.txt");
    fs::write(&shared, "shared").unwrap();
    let mut permission = std::process::Command::new("icacls");
    permission.arg(&shared).args(["/grant", "*S-1-15-2-1:R"]);
    assert!(permission.output().unwrap().status.success());
    // The pipe where the first Leview receives files, as `claim` makes it.
    let instance_name = format!("Leview-sandbox-{}", std::process::id());
    let request = OpenRequest { open: Vec::new() };
    let Instance::First(_first) = instance::claim(&instance_name, &request).unwrap() else {
        panic!("there is another");
    };
    let port = TcpListener::bind("127.0.0.1:0").unwrap();
    port.set_nonblocking(true).unwrap();
    let address = port.local_addr().unwrap().to_string();
    let arguments = [
        "--exact",
        name,
        "--nocapture",
        "--",
        MARK,
        secret.to_str().unwrap(),
        shared.to_str().unwrap(),
        new.to_str().unwrap(),
        &address,
        &format!(r"\\.\pipe\{instance_name}"),
    ];
    let text = inside(&copy, &arguments);
    for line in [
        "read Err(PermissionDenied)",
        "list Err(PermissionDenied)",
        "write Err(PermissionDenied)",
        "shared Err(PermissionDenied)",
        "pipe Err(PermissionDenied)",
        "code false",
        "connect false",
        "start false",
        "end",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
    assert!(!new.exists());
    assert_eq!(port.accept().unwrap_err().kind(), ErrorKind::WouldBlock);

    // The same program outside of the sandbox reaches all of it, so what stops it is the sandbox.
    let (_worker, mut answer) =
        Worker::tool(&copy.program, &arguments, &Confinement::of_memory(1 << 30)).unwrap();
    let mut text = String::new();
    answer.read_to_string(&mut text).unwrap();
    for line in [
        "read Ok(",
        "shared Ok(",
        "pipe Ok(",
        "code true",
        "connect true",
    ] {
        assert!(text.contains(line), "{line}: {text}");
    }
}

/// Whether this process can write instructions and run them, which is what a broken file would want.
fn can_make_code() -> bool {
    // SAFETY: new memory, which nobody uses and which ends with the process.
    let memory =
        unsafe { VirtualAlloc(None, 4096, MEM_COMMIT | MEM_RESERVE, PAGE_EXECUTE_READWRITE) };
    !memory.is_null()
}

#[test]
fn a_profile_that_is_removed_is_no_longer_in_windows() {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    let copy = Copy::new("profile");
    let sandbox = Sandbox::new(false);
    sandbox.prepare(&copy.program).unwrap();
    // Again, as after an update.
    sandbox.prepare(&copy.program).unwrap();
    assert!(sandbox.exists().unwrap());
    sandbox.remove().unwrap();
    assert!(!sandbox.exists().unwrap());
    sandbox.remove().unwrap();
}

#[test]
fn several_can_start_at_once_the_first_time() {
    let _one = ONE.lock().unwrap_or_else(PoisonError::into_inner);
    for _ in 0..5 {
        let copy = Copy::new("several");
        std::thread::scope(|scope| {
            for _ in 0..6 {
                scope.spawn(|| inside(&copy, &["--exact", "nothing"]));
            }
        });
    }
}
