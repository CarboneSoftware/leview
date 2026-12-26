//! The files that File Explorer opens arrive through COM: the whole selection at once, in the process that is
//! already running if there is one (decision 0009).
//!
//! COM counts what the program still has to do: each object that File Explorer holds, each request that is not
//! open yet, and the windows. When the count reaches zero, COM stops sending requests to this process and
//! starts another one for the next, so none is lost while Leview ends.

use std::ffi::{OsString, c_void};
use std::os::windows::ffi::OsStringExt;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::mpsc::{self, Sender};
use std::sync::{Arc, Mutex, PoisonError};
use std::thread::{self, JoinHandle};
use std::time::{Duration, Instant};
use std::{io, ptr};

use leview_core::trace;
use windows::Win32::Foundation::{CLASS_E_NOAGGREGATION, E_FAIL, E_POINTER, HWND, POINT, WPARAM};
use windows::Win32::System::Com::StructuredStorage::IPropertyBag;
use windows::Win32::System::Com::{
    CLSCTX_LOCAL_SERVER, COINIT_MULTITHREADED, CoAddRefServerProcess, CoInitializeEx,
    CoRegisterClassObject, CoReleaseServerProcess, CoResumeClassObjects, CoRevokeClassObject,
    CoTaskMemFree, CoUninitialize, IClassFactory, IClassFactory_Impl, REGCLS_MULTIPLEUSE,
};
use windows::Win32::UI::Shell::{
    IExecuteCommand, IExecuteCommand_Impl, IInitializeCommand, IInitializeCommand_Impl,
    IObjectWithSelection, IObjectWithSelection_Impl, IShellItemArray, SIGDN_FILESYSPATH,
};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, DispatchMessageW, GetForegroundWindow, MSG, PM_REMOVE,
    PeekMessageW, SetForegroundWindow, WINDOW_EX_STYLE, WM_QUIT, WS_EX_TOOLWINDOW, WS_POPUP,
};
use windows::core::{BOOL, GUID, IUnknown, Interface, PCWSTR, Ref, implement, w};

/// The COM object of Leview. It is written in the registry of every user, so it never changes.
pub const CLASS: GUID = GUID::from_u128(0x4d36b025_791f_46fb_a7ff_09eaaece303f);

/// The argument with which COM starts the program.
pub const EMBEDDING_ARGUMENT: &str = "-Embedding";

/// How long the hidden window waits for one that the user can see.
const FRONT: Duration = Duration::from_secs(5);
const STEP: Duration = Duration::from_millis(15);

type Receive = dyn Fn(Request) + Send + Sync;

/// COM has nothing to do here any more, and starts another process for the next request.
static IS_FREE: AtomicBool = AtomicBool::new(false);

/// One more reason for this process to go on.
struct Reference;

impl Reference {
    fn new() -> Self {
        // SAFETY: it only counts.
        unsafe { CoAddRefServerProcess() };
        Self
    }
}

impl Drop for Reference {
    fn drop(&mut self) {
        // SAFETY: each one was counted when it was made.
        if unsafe { CoReleaseServerProcess() } == 0 {
            IS_FREE.store(true, Ordering::SeqCst);
        }
    }
}

/// Files that the user opens in File Explorer. While it lives, the process has something to do.
pub struct Request {
    pub paths: Vec<PathBuf>,
    _alive: Reference,
}

/// The class object, which COM knows while this value lives.
pub struct Server {
    windows: Mutex<Option<Reference>>,
    stop: Option<Sender<()>>,
    thread: Option<JoinHandle<()>>,
}

impl Server {
    /// Calls `receive` with each request, in a thread of COM. It must not wait for anything.
    pub fn start(receive: impl Fn(Request) + Send + Sync + 'static) -> io::Result<Self> {
        Self::with(CLASS, Arc::new(receive), take_front)
    }

    fn with(class: GUID, receive: Arc<Receive>, front: fn()) -> io::Result<Self> {
        IS_FREE.store(false, Ordering::SeqCst);
        // Before there is anyone who could ask, so that the count does not reach zero at once.
        let windows = Mutex::new(Some(Reference::new()));
        let (stop, wait) = mpsc::channel::<()>();
        let thread = thread::Builder::new()
            .name("activation".to_owned())
            .spawn(move || {
                let serve = || {
                    let factory: IUnknown = Factory { receive, front }.into();
                    // SAFETY: COM is ready in this thread, and the object is taken back before it ends.
                    unsafe {
                        CoInitializeEx(None, COINIT_MULTITHREADED).ok()?;
                        let registered = CoRegisterClassObject(
                            &class,
                            &factory,
                            CLSCTX_LOCAL_SERVER,
                            REGCLS_MULTIPLEUSE,
                        );
                        if registered.is_ok() {
                            // Until its other end goes away.
                            let _ = wait.recv();
                        }
                        let revoked =
                            registered.and_then(|registered| CoRevokeClassObject(registered));
                        drop(factory);
                        CoUninitialize();
                        revoked
                    }
                };
                // Without it, File Explorer starts another process, which hands its files to this one.
                if let Err(error) = serve() {
                    trace::failure("activation_failed", &error);
                }
            })?;
        Ok(Self {
            windows,
            stop: Some(stop),
            thread: Some(thread),
        })
    }

    /// There are windows, or there will be.
    pub fn hold(&self) {
        let mut windows = self.windows.lock().unwrap_or_else(PoisonError::into_inner);
        if windows.is_none() {
            *windows = Some(Reference::new());
            if IS_FREE.swap(false, Ordering::SeqCst) {
                // SAFETY: it takes no memory of ours.
                let resumed = unsafe { CoResumeClassObjects() };
                if let Err(error) = resumed {
                    trace::failure("activation_failed", &error);
                }
            }
        }
    }

    /// There are no windows left. Returns whether nobody else needs this process: then no more requests come,
    /// and it can end.
    pub fn release(&self) -> bool {
        let mut windows = self.windows.lock().unwrap_or_else(PoisonError::into_inner);
        *windows = None;
        IS_FREE.load(Ordering::SeqCst)
    }
}

impl Drop for Server {
    fn drop(&mut self) {
        self.stop = None;
        if let Some(thread) = self.thread.take() {
            let _ = thread.join();
        }
    }
}

#[implement(IClassFactory)]
struct Factory {
    receive: Arc<Receive>,
    front: fn(),
}

impl IClassFactory_Impl for Factory_Impl {
    fn CreateInstance(
        &self,
        outer: Ref<IUnknown>,
        interface: *const GUID,
        object: *mut *mut c_void,
    ) -> windows::core::Result<()> {
        if object.is_null() || interface.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: COM gives the place for the answer, which must be empty if there is none.
        unsafe { *object = ptr::null_mut() };
        if !outer.is_null() {
            return Err(CLASS_E_NOAGGREGATION.into());
        }
        let command: IUnknown = Command {
            selection: Mutex::new(None),
            receive: self.receive.clone(),
            front: self.front,
            _alive: Reference::new(),
        }
        .into();
        // SAFETY: both pointers were checked above, and COM says what it wants in them.
        unsafe { command.query(interface, object).ok() }
    }

    fn LockServer(&self, lock: BOOL) -> windows::core::Result<()> {
        if lock.as_bool() {
            std::mem::forget(Reference::new());
        } else {
            drop(Reference);
        }
        Ok(())
    }
}

/// The verb "open" of File Explorer, for one selection.
#[implement(IExecuteCommand, IObjectWithSelection, IInitializeCommand)]
struct Command {
    selection: Mutex<Option<IShellItemArray>>,
    receive: Arc<Receive>,
    front: fn(),
    _alive: Reference,
}

impl IObjectWithSelection_Impl for Command_Impl {
    fn SetSelection(&self, items: Ref<IShellItemArray>) -> windows::core::Result<()> {
        *self
            .selection
            .lock()
            .unwrap_or_else(PoisonError::into_inner) = items.cloned();
        Ok(())
    }

    fn GetSelection(
        &self,
        interface: *const GUID,
        object: *mut *mut c_void,
    ) -> windows::core::Result<()> {
        if object.is_null() || interface.is_null() {
            return Err(E_POINTER.into());
        }
        // SAFETY: COM gives the place for the answer, which must be empty if there is none.
        unsafe { *object = ptr::null_mut() };
        match self.selection() {
            // SAFETY: both pointers were checked above, and COM says what it wants in them.
            Some(items) => unsafe { items.query(interface, object).ok() },
            None => Err(E_FAIL.into()),
        }
    }
}

impl IInitializeCommand_Impl for Command_Impl {
    /// There is only one verb.
    fn Initialize(&self, _: &PCWSTR, _: Ref<IPropertyBag>) -> windows::core::Result<()> {
        Ok(())
    }
}

impl IExecuteCommand_Impl for Command_Impl {
    fn SetKeyState(&self, _: u32) -> windows::core::Result<()> {
        Ok(())
    }

    fn SetParameters(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn SetPosition(&self, _: &POINT) -> windows::core::Result<()> {
        Ok(())
    }

    fn SetShowWindow(&self, _: i32) -> windows::core::Result<()> {
        Ok(())
    }

    fn SetNoShowUI(&self, _: BOOL) -> windows::core::Result<()> {
        Ok(())
    }

    fn SetDirectory(&self, _: &PCWSTR) -> windows::core::Result<()> {
        Ok(())
    }

    fn Execute(&self) -> windows::core::Result<()> {
        trace::event("activated");
        // File Explorer lets this process go to the front only now, and the window comes later.
        (self.front)();
        let items = self.selection().ok_or(E_FAIL)?;
        let paths = paths_of(&items)?;
        // Such as those inside a phone, which are not files of a disk.
        if paths.is_empty() {
            return Err(E_FAIL.into());
        }
        (self.receive)(Request {
            paths,
            _alive: Reference::new(),
        });
        Ok(())
    }
}

impl Command {
    fn selection(&self) -> Option<IShellItemArray> {
        self.selection
            .lock()
            .unwrap_or_else(PoisonError::into_inner)
            .clone()
    }
}

/// The files of a selection, without what has no path.
fn paths_of(items: &IShellItemArray) -> windows::core::Result<Vec<PathBuf>> {
    let mut paths = Vec::new();
    // SAFETY: Windows reserves each name, which ends with zero and is released after its only use.
    unsafe {
        for place in 0..items.GetCount()? {
            let Ok(name) = items.GetItemAt(place)?.GetDisplayName(SIGDN_FILESYSPATH) else {
                continue;
            };
            paths.push(OsString::from_wide(name.as_wide()).into());
            CoTaskMemFree(Some(name.0.cast()));
        }
    }
    Ok(paths)
}

/// Makes this process the one that the user has in front, with a window that nobody sees. Any window of Leview
/// can then take its place, and when one does, or another program, the hidden one goes away.
fn take_front() {
    let (taken, wait) = mpsc::channel();
    let started = thread::Builder::new()
        .name("front".to_owned())
        .spawn(move || {
            // SAFETY: the class is one of Windows, and the window is used and destroyed only in this thread.
            unsafe {
                let window = CreateWindowExW(
                    WINDOW_EX_STYLE(WS_EX_TOOLWINDOW.0),
                    w!("Static"),
                    PCWSTR::null(),
                    WS_POPUP,
                    0,
                    0,
                    0,
                    0,
                    None,
                    None,
                    None,
                    None,
                );
                let Ok(window) = window else {
                    return;
                };
                let is_front = SetForegroundWindow(window).as_bool();
                let _ = taken.send(());
                if is_front {
                    stay_in_front(window);
                }
                let _ = DestroyWindow(window);
            }
        });
    if started.is_ok() {
        let _ = wait.recv();
    }
}

fn stay_in_front(window: HWND) {
    let start = Instant::now();
    while start.elapsed() < FRONT {
        let mut message = MSG::default();
        // SAFETY: the window belongs to this thread, and the message is ours.
        unsafe {
            while PeekMessageW(&mut message, None, 0, 0, PM_REMOVE).as_bool() {
                if message.message == WM_QUIT && message.wParam == WPARAM(0) {
                    return;
                }
                DispatchMessageW(&message);
            }
            let front = GetForegroundWindow();
            // There is none for a moment while it passes from one to another.
            if !front.is_invalid() && front != window {
                return;
            }
        }
        thread::sleep(STEP);
    }
}

#[cfg(test)]
mod tests {
    use std::fs;
    use std::path::Path;
    use std::sync::mpsc::Receiver;

    use windows::Win32::System::Com::{CLSCTX_INPROC_SERVER, CoCreateInstance};
    use windows::Win32::UI::Shell::Common::ITEMIDLIST;
    use windows::Win32::UI::Shell::{
        ILFree, SHCreateShellItemArrayFromIDLists, SHParseDisplayName,
    };

    use super::*;
    use crate::wide;

    /// Not the one of Leview, which may be running.
    const TEST_CLASS: GUID = GUID::from_u128(0x6b1f6f0b_0a4e_4d0f_9c55_5d1f6a3f7e21);

    /// Asks for it inside this process: from another one, COM looks for it in the registry first.
    fn command() -> windows::core::Result<IExecuteCommand> {
        let start = Instant::now();
        loop {
            // SAFETY: COM is ready in this thread.
            let command = unsafe { CoCreateInstance(&TEST_CLASS, None, CLSCTX_INPROC_SERVER) };
            if command.is_ok() || start.elapsed() > Duration::from_secs(2) {
                return command;
            }
            thread::sleep(STEP);
        }
    }

    fn selection(paths: &[PathBuf]) -> IShellItemArray {
        // SAFETY: COM is ready in this thread, and each list is released after its last use.
        unsafe {
            let lists: Vec<*const ITEMIDLIST> = paths
                .iter()
                .map(|path| {
                    let mut list = ptr::null_mut();
                    let path = wide(path);
                    SHParseDisplayName(PCWSTR(path.as_ptr()), None, &mut list, 0, None).unwrap();
                    list.cast_const()
                })
                .collect();
            let items = SHCreateShellItemArrayFromIDLists(&lists).unwrap();
            for list in lists {
                ILFree(Some(list));
            }
            items
        }
    }

    fn open(paths: &[PathBuf], requests: &Receiver<Request>) -> (IExecuteCommand, Request) {
        let command = command().unwrap();
        // SAFETY: COM is ready in this thread.
        unsafe {
            command
                .cast::<IInitializeCommand>()
                .unwrap()
                .Initialize(w!("open"), None)
                .unwrap();
            assert!(command.Execute().is_err(), "nothing is selected yet");
            let selected: IObjectWithSelection = command.cast().unwrap();
            selected.SetSelection(&selection(paths)).unwrap();
            let same: IShellItemArray = selected.GetSelection().unwrap();
            assert_eq!(same.GetCount().unwrap() as usize, paths.len());
            command.Execute().unwrap();
        }
        let request = requests.recv_timeout(Duration::from_secs(5)).unwrap();
        (command, request)
    }

    /// One test, because COM counts for the whole process.
    #[test]
    fn a_whole_selection_arrives_at_once_and_the_process_ends_only_when_nobody_needs_it() {
        // SAFETY: it is undone at the end.
        unsafe { CoInitializeEx(None, COINIT_MULTITHREADED).unwrap() };
        let folder = std::env::temp_dir().join(format!("leview-activation-{}", std::process::id()));
        fs::create_dir_all(&folder).unwrap();
        // File Explorer does not call a classic command with more than fifteen.
        let paths: Vec<_> = (1..=20)
            .map(|number| folder.join(format!("Año nuevo {number:02}, «ñ» & 100%.jpg")))
            .collect();
        for path in &paths {
            fs::write(path, "").unwrap();
        }

        let (sender, requests) = mpsc::channel();
        let receive = move |request| sender.send(request).unwrap();
        let server = Server::with(TEST_CLASS, Arc::new(receive), || {}).unwrap();
        let (first, request) = open(&paths, &requests);
        assert_eq!(request.paths, paths);
        let (second, one) = open(&paths[..1], &requests);
        assert_eq!(one.paths, paths[..1]);
        drop((second, one));

        assert!(!server.release(), "File Explorer still has an object");
        drop(first);
        assert!(!server.release(), "a request is not open yet");
        // It is open now, so there are windows again.
        server.hold();
        drop(request);
        drop(open(&paths[..1], &requests));

        assert!(server.release());
        // SAFETY: COM is ready in this thread.
        let late: windows::core::Result<IExecuteCommand> =
            unsafe { CoCreateInstance(&TEST_CLASS, None, CLSCTX_INPROC_SERVER) };
        assert!(late.is_err(), "it would be lost");
        // Somebody else, such as another process of Leview, brings a file at the last moment.
        server.hold();
        drop(open(&paths[..1], &requests));
        assert!(server.release());
        drop(server);

        // What is not a file of a disk is left out.
        let library = Path::new("shell:MyComputerFolder").to_owned();
        assert!(paths_of(&selection(&[library])).unwrap().is_empty());
        fs::remove_dir_all(folder).unwrap();
        // SAFETY: nothing of COM is left in this thread.
        unsafe { CoUninitialize() };
    }
}
