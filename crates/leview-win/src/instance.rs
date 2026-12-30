//! One UI process per user: a later one hands its files to the first (architecture, section 5.2).

use std::fs::{File, OpenOptions};
use std::io::{self, BufReader};
use std::os::windows::fs::OpenOptionsExt;
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::path::{Path, PathBuf};
use std::sync::{Arc, mpsc};
use std::time::{Duration, Instant};
use std::{mem, ptr, thread};

use leview_core::ipc::{Accepted, OpenRequest, read_message, write_message};
use windows::Win32::Foundation::{
    ERROR_PIPE_BUSY, ERROR_PIPE_CONNECTED, HANDLE, HLOCAL, LocalFree, WAIT_ABANDONED, WAIT_OBJECT_0,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
};
use windows::Win32::Security::{
    GetTokenInformation, PSECURITY_DESCRIPTOR, SECURITY_ATTRIBUTES, TOKEN_QUERY, TOKEN_USER,
    TokenUser,
};
use windows::Win32::Storage::FileSystem::{
    FILE_FLAG_FIRST_PIPE_INSTANCE, FILE_FLAGS_AND_ATTRIBUTES, FlushFileBuffers, PIPE_ACCESS_DUPLEX,
    SECURITY_IDENTIFICATION,
};
use windows::Win32::System::Pipes::{
    ConnectNamedPipe, CreateNamedPipeW, GetNamedPipeServerProcessId, PIPE_READMODE_BYTE,
    PIPE_REJECT_REMOTE_CLIENTS, PIPE_TYPE_BYTE, PIPE_UNLIMITED_INSTANCES, PIPE_WAIT,
};
use windows::Win32::System::Threading::{
    CreateMutexW, GetCurrentProcess, OpenProcess, OpenProcessToken,
    PROCESS_QUERY_LIMITED_INFORMATION, WaitForSingleObject,
};
use windows::Win32::UI::WindowsAndMessaging::AllowSetForegroundWindow;
use windows::core::{PCWSTR, PWSTR};

use crate::{raw, wide};

/// How long a later process waits for the first one before it goes on by itself.
const PATIENCE: Duration = Duration::from_secs(2);
/// Time between two attempts, while the first process starts or ends.
const RETRY: Duration = Duration::from_millis(20);
/// How long the first process may take to open the files of a later one. It is less than `PATIENCE`, because
/// the later one began to wait before it was heard.
const ANSWER: Duration = Duration::from_millis(1500);
/// Room for a request in each pipe. A longer one also passes, in parts.
const PIPE_BYTES: u32 = 64 * 1024;

/// What this process turned out to be.
pub enum Instance {
    /// The one that shows the windows.
    First(First),
    /// The files are already open in the first process, so this one can end.
    HandedOver,
}

/// The place of the first process, which it keeps while this value lives.
pub struct First {
    _mutex: Option<OwnedHandle>,
    /// Nothing if another process could not be reached: then later ones will not reach this one either.
    pub listener: Option<Listener>,
}

/// The name of the instance of this user. `data_folder` is that of `LEVIEW_DATA_DIR`: with another folder
/// it is another instance.
pub fn name(data_folder: Option<&Path>) -> io::Result<String> {
    // SAFETY: the pseudo-handle of this process is always valid.
    let user = user_of(unsafe { GetCurrentProcess() })?;
    Ok(match data_folder {
        None => format!("Leview-{user}"),
        Some(folder) => format!("Leview-{user}-{:016x}", hash(folder)),
    })
}

/// FNV-1a of the path, without distinguishing capitals. It does not change between versions of Leview.
fn hash(folder: &Path) -> u64 {
    let folder = std::path::absolute(folder).unwrap_or_else(|_| folder.to_owned());
    folder
        .to_string_lossy()
        .to_lowercase()
        .bytes()
        .fold(0xCBF2_9CE4_8422_2325, |hash, byte| {
            (hash ^ u64::from(byte)).wrapping_mul(0x0100_0000_01B3)
        })
}

/// Takes the place of the first process, or hands `request` to the one that has it.
pub fn claim(name: &str, request: &OpenRequest) -> io::Result<Instance> {
    let mutex = mutex_of(name)?;
    let deadline = Instant::now() + PATIENCE;
    let mut wait = Duration::ZERO;
    loop {
        if take(&mutex, wait) {
            return Ok(Instance::First(First {
                _mutex: Some(mutex),
                listener: listener_before(deadline, name),
            }));
        }
        let left = deadline.saturating_duration_since(Instant::now());
        if hand_over_within(left, name, request) {
            return Ok(Instance::HandedOver);
        }
        if Instant::now() >= deadline {
            return Ok(Instance::First(First {
                _mutex: None,
                listener: None,
            }));
        }
        // The first process is starting and has no pipe yet, or it is ending. Then the mutex is ours.
        wait = RETRY;
    }
}

/// Takes the place of the first process, without a word to the one that has it. It waits a moment, because that one may be
/// ending. Nothing if it goes on.
pub fn claim_quietly(name: &str) -> io::Result<Option<First>> {
    let mutex = mutex_of(name)?;
    Ok(take(&mutex, PATIENCE).then(|| First {
        _mutex: Some(mutex),
        listener: listener_before(Instant::now() + PATIENCE, name),
    }))
}

fn mutex_of(name: &str) -> io::Result<OwnedHandle> {
    let name = wide(format!(r"Local\{name}"));
    // SAFETY: a new handle that nobody else owns, and a name that ends with zero.
    unsafe {
        let mutex = CreateMutexW(None, false, PCWSTR(name.as_ptr()))?;
        Ok(OwnedHandle::from_raw_handle(mutex.0))
    }
}

/// The previous process may still have its pipe a moment after its mutex. If it is another program that has
/// the name, Leview works without a listener.
fn listener_before(deadline: Instant, name: &str) -> Option<Listener> {
    loop {
        if let Ok(listener) = Listener::new(name) {
            return Some(listener);
        }
        if Instant::now() >= deadline {
            return None;
        }
        thread::sleep(RETRY);
    }
}

fn take(mutex: &OwnedHandle, wait: Duration) -> bool {
    // SAFETY: the handle is open.
    let result = unsafe { WaitForSingleObject(raw(mutex.as_handle()), wait.as_millis() as u32) };
    // Abandoned: the first process ended without releasing it, as every one does.
    result == WAIT_OBJECT_0 || result == WAIT_ABANDONED
}

/// A pipe cannot be read with a limit of time, so another thread does it.
fn hand_over_within(limit: Duration, name: &str, request: &OpenRequest) -> bool {
    let (done, wait) = mpsc::channel();
    let (name, request) = (name.to_owned(), request.clone());
    thread::spawn(move || {
        let _ = done.send(hand_over(&name, &request));
    });
    matches!(wait.recv_timeout(limit), Ok(Ok(true)))
}

fn hand_over(name: &str, request: &OpenRequest) -> io::Result<bool> {
    let mut pipe = OpenOptions::new()
        .read(true)
        .write(true)
        // Whoever has the pipe may know who we are, but not act as us.
        .security_qos_flags(SECURITY_IDENTIFICATION.0)
        .open(pipe_path(name))
        .inspect_err(|error| {
            if error.raw_os_error() == Some(ERROR_PIPE_BUSY.0 as i32) {
                thread::sleep(RETRY);
            }
        })?;
    let first = server_of(&pipe)?;
    // SAFETY: Windows checks the number. If it fails, the window opens behind the others.
    let _ = unsafe { AllowSetForegroundWindow(first) };
    write_message(&mut pipe, request)?;
    let reply: Option<Accepted> = read_message(&mut BufReader::new(&pipe))?;
    Ok(reply.is_some_and(|reply| reply.ok))
}

/// The process at the other end of the pipe, which must belong to the same user: the names of the files
/// are nobody else's business.
fn server_of(pipe: &File) -> io::Result<u32> {
    let mut id = 0;
    // SAFETY: the pipe is open, and the handle of the process is new and nobody else owns it.
    let (server, ours) = unsafe {
        GetNamedPipeServerProcessId(raw(pipe.as_handle()), &mut id)?;
        let server = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, id)?;
        let server = OwnedHandle::from_raw_handle(server.0);
        (
            user_of(HANDLE(server.as_raw_handle()))?,
            user_of(GetCurrentProcess())?,
        )
    };
    if server != ours {
        return Err(io::ErrorKind::PermissionDenied.into());
    }
    Ok(id)
}

fn pipe_path(name: &str) -> PathBuf {
    format!(r"\\.\pipe\{name}").into()
}

/// The end of the pipe where the first process receives the files of later ones.
pub struct Listener {
    name: String,
    /// Made before anyone can ask for it, so that no other program can take the name.
    first: File,
}

impl Listener {
    fn new(name: &str) -> io::Result<Self> {
        Ok(Self {
            name: name.to_owned(),
            first: new_pipe(name, FILE_FLAG_FIRST_PIPE_INSTANCE)?,
        })
    }

    /// Calls `open` with the files of each later process, in a thread of its own. It answers whether they
    /// were opened. After the moment it receives it must not open them, because the later process stops
    /// waiting and does it by itself.
    pub fn listen(self, open: impl Fn(Vec<PathBuf>, Instant) -> bool + Send + Sync + 'static) {
        let open = Arc::new(open);
        thread::spawn(move || {
            let mut next = Ok(self.first);
            // Without a pipe nobody can be heard, and later processes go on by themselves.
            while let Ok(pipe) = next {
                let connected = wait_for_client(pipe.as_handle()).is_ok();
                let until = Instant::now() + ANSWER;
                next = new_pipe(&self.name, FILE_FLAGS_AND_ATTRIBUTES(0));
                if connected {
                    let open = open.clone();
                    thread::spawn(move || answer(pipe, until, &*open));
                }
            }
        });
    }
}

fn answer(
    mut pipe: File,
    until: Instant,
    open: &dyn Fn(Vec<PathBuf>, Instant) -> bool,
) -> io::Result<()> {
    let request: Option<OpenRequest> = read_message(&mut BufReader::new(&pipe))?;
    let Some(request) = request else {
        return Ok(());
    };
    let paths = request.open.into_iter().map(PathBuf::from).collect();
    let ok = open(paths, until);
    write_message(&mut pipe, &Accepted { ok })?;
    // SAFETY: the pipe is open. It waits until the other process has read the answer or has gone.
    unsafe { FlushFileBuffers(raw(pipe.as_handle()))? };
    Ok(())
}

fn wait_for_client(pipe: BorrowedHandle) -> io::Result<()> {
    // SAFETY: the pipe is open and is not used with overlapped calls.
    match unsafe { ConnectNamedPipe(raw(pipe), None) } {
        // It connected between the creation of the pipe and this call.
        Err(error) if error.code() == ERROR_PIPE_CONNECTED.to_hresult() => Ok(()),
        result => Ok(result?),
    }
}

/// A pipe that only this user can open, and only from this computer.
fn new_pipe(name: &str, flags: FILE_FLAGS_AND_ATTRIBUTES) -> io::Result<File> {
    // SAFETY: the pseudo-handle of this process is always valid.
    let user = user_of(unsafe { GetCurrentProcess() })?;
    let access = wide(format!("D:P(A;;GA;;;{user})"));
    let path = wide(pipe_path(name));
    let mut descriptor = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the texts end with zero. Windows reserves the descriptor, which is released after its only
    // use. The pipe is a new handle that nobody else owns, and an invalid one is never kept.
    unsafe {
        ConvertStringSecurityDescriptorToSecurityDescriptorW(
            PCWSTR(access.as_ptr()),
            SDDL_REVISION_1,
            &mut descriptor,
            None,
        )?;
        let security = SECURITY_ATTRIBUTES {
            nLength: mem::size_of::<SECURITY_ATTRIBUTES>() as u32,
            lpSecurityDescriptor: descriptor.0,
            bInheritHandle: false.into(),
        };
        let pipe = CreateNamedPipeW(
            PCWSTR(path.as_ptr()),
            PIPE_ACCESS_DUPLEX | flags,
            PIPE_TYPE_BYTE | PIPE_READMODE_BYTE | PIPE_WAIT | PIPE_REJECT_REMOTE_CLIENTS,
            PIPE_UNLIMITED_INSTANCES,
            PIPE_BYTES,
            PIPE_BYTES,
            0,
            Some(&security),
        );
        let error = io::Error::last_os_error();
        LocalFree(Some(HLOCAL(descriptor.0)));
        if pipe.is_invalid() {
            return Err(error);
        }
        Ok(File::from_raw_handle(pipe.0))
    }
}

/// The user that runs a process, as a text such as `S-1-5-21-…`.
pub(crate) fn user_of(process: HANDLE) -> io::Result<String> {
    let mut token = HANDLE::default();
    // SAFETY: Windows checks the process. The token is a new handle that nobody else owns.
    let token = unsafe {
        OpenProcessToken(process, TOKEN_QUERY, &mut token)?;
        OwnedHandle::from_raw_handle(token.0)
    };
    // Of a type with the alignment of `TOKEN_USER`. A user never needs more than 84 bytes.
    let mut user = [0u64; 32];
    let mut length = 0;
    let mut text = PWSTR(ptr::null_mut());
    // SAFETY: Windows is told the size of the buffer. The text it reserves is released after its only use.
    unsafe {
        GetTokenInformation(
            raw(token.as_handle()),
            TokenUser,
            Some(user.as_mut_ptr().cast()),
            mem::size_of_val(&user) as u32,
            &mut length,
        )?;
        let user = &*user.as_ptr().cast::<TOKEN_USER>();
        ConvertSidToStringSidW(user.User.Sid, &mut text)?;
        let copy = text.to_string();
        LocalFree(Some(HLOCAL(text.0.cast())));
        copy.map_err(|error| io::Error::new(io::ErrorKind::InvalidData, error))
    }
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;

    use leview_core::ipc::WidePath;

    use super::*;

    fn unique(test: &str) -> String {
        format!("Leview-test-{}-{test}", std::process::id())
    }

    fn request(paths: &[&str]) -> OpenRequest {
        OpenRequest {
            open: paths
                .iter()
                .map(|path| WidePath::from(Path::new(path)))
                .collect(),
        }
    }

    /// Claims from another thread, because a thread can take its own mutex twice.
    fn claim_elsewhere(name: &str, request: OpenRequest) -> Instance {
        let name = name.to_owned();
        thread::spawn(move || claim(&name, &request))
            .join()
            .unwrap()
            .unwrap()
    }

    #[test]
    fn a_later_process_hands_its_files_to_the_first() {
        let name = unique("hand-over");
        let Instance::First(mut first) = claim(&name, &request(&[])).unwrap() else {
            panic!("nobody else has this name");
        };
        let opened = Arc::new(Mutex::new(Vec::new()));
        let log = opened.clone();
        first.listener.take().unwrap().listen(move |paths, _| {
            log.lock().unwrap().push(paths);
            true
        });
        for paths in [&[r"C:\Año nuevo.jpg", r"D:\b.png"][..], &[]] {
            assert!(matches!(
                claim_elsewhere(&name, request(paths)),
                Instance::HandedOver
            ));
        }
        assert_eq!(
            *opened.lock().unwrap(),
            [
                vec![PathBuf::from(r"C:\Año nuevo.jpg"), r"D:\b.png".into()],
                vec![]
            ]
        );
    }

    #[test]
    fn one_that_is_quiet_takes_the_place_only_if_it_is_free() {
        let name = unique("quiet");
        let claim_quietly_elsewhere = || {
            let name = name.clone();
            let claimed = thread::spawn(move || claim_quietly(&name).map(|first| first.is_some()));
            claimed.join().unwrap().unwrap()
        };
        let mut first = claim_quietly(&name).unwrap().unwrap();
        let (heard, requests) = mpsc::channel();
        first.listener.take().unwrap().listen(move |paths, _| {
            heard.send(paths).unwrap();
            true
        });
        assert!(!claim_quietly_elsewhere());
        assert!(requests.try_recv().is_err(), "it was told something");
        // Later ones find it as any other.
        let later = claim_elsewhere(&name, request(&["a.jpg"]));
        assert!(matches!(later, Instance::HandedOver));
        assert_eq!(requests.recv().unwrap(), [PathBuf::from("a.jpg")]);
    }

    #[test]
    fn if_the_first_is_ending_the_next_one_takes_its_place() {
        let name = unique("ending");
        let holder = name.clone();
        let (ready, wait) = mpsc::channel();
        // Its thread ends without an answer to anyone, as a process that is closing.
        let ending = thread::spawn(move || {
            let first = claim(&holder, &request(&[])).unwrap();
            ready.send(()).unwrap();
            thread::sleep(Duration::from_millis(200));
            drop(first);
        });
        wait.recv().unwrap();
        let Instance::First(next) = claim_elsewhere(&name, request(&["a.jpg"])) else {
            panic!("nobody answered");
        };
        assert!(next.listener.is_some());
        ending.join().unwrap();
    }

    #[test]
    fn a_pipe_that_closes_after_the_mutex_is_waited_for() {
        let name = unique("late-pipe");
        // Its thread ends, and with it the mutex, but the pipe is still open.
        let Instance::First(first) = claim_elsewhere(&name, request(&[])) else {
            panic!("nobody else has this name");
        };
        let First { _mutex, listener } = first;
        drop(_mutex);
        assert!(Listener::new(&name).is_err());
        let late = thread::spawn(move || {
            thread::sleep(Duration::from_millis(200));
            drop(listener);
        });
        let Instance::First(next) = claim(&name, &request(&["a.jpg"])).unwrap() else {
            panic!("nobody answered");
        };
        assert!(next.listener.is_some());
        late.join().unwrap();
    }

    #[test]
    fn if_the_first_does_not_answer_the_file_opens_anyway() {
        let name = unique("silent");
        let Instance::First(mut first) = claim(&name, &request(&[])).unwrap() else {
            panic!("nobody else has this name");
        };
        let (heard, moment) = mpsc::channel();
        first.listener.take().unwrap().listen(move |_, until| {
            heard.send(until).unwrap();
            thread::sleep(Duration::from_secs(60));
            true
        });
        let start = Instant::now();
        let later = claim_elsewhere(&name, request(&["a.jpg"]));
        assert!(matches!(
            later,
            Instance::First(First { listener: None, .. })
        ));
        assert!((PATIENCE..PATIENCE * 2).contains(&start.elapsed()));
        // The first process knew that by then it had to leave the file.
        assert!(moment.recv().unwrap() < start + PATIENCE);
    }

    #[test]
    fn each_data_folder_is_another_instance() {
        let usual = name(None).unwrap();
        assert!(usual.starts_with("Leview-S-1-5-"));
        let one = name(Some(Path::new(r"C:\Leview tests\one"))).unwrap();
        assert!(one.starts_with(&usual) && one != usual);
        assert_eq!(one, name(Some(Path::new(r"c:\leview TESTS\one"))).unwrap());
        assert_ne!(one, name(Some(Path::new(r"C:\Leview tests\two"))).unwrap());
    }
}
