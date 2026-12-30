//! Worker processes: this same program, started to do one kind of work (decision 0002).

use std::ffi::OsString;
use std::fs::{File, OpenOptions};
use std::io::{self, PipeReader, PipeWriter, Read};
use std::marker::PhantomData;
use std::os::windows::io::{AsHandle, AsRawHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::path::Path;
use std::sync::mpsc::{self, RecvTimeoutError};
use std::sync::{Mutex, PoisonError};
use std::time::{Duration, Instant};
use std::{ffi::c_void, mem, ptr, thread};

use leview_core::ipc::HandleValue;
use windows::Win32::Foundation::{
    DUPLICATE_HANDLE_OPTIONS, DuplicateHandle, FILETIME, GetHandleInformation, HANDLE,
    HANDLE_FLAG_INHERIT, INVALID_HANDLE_VALUE, NTSTATUS, SetHandleInformation, WAIT_TIMEOUT,
};
use windows::Win32::Storage::FileSystem::{
    FILE_GENERIC_READ, FILE_READ_ATTRIBUTES, FILE_WRITE_DATA, SYNCHRONIZE,
};
use windows::Win32::System::Diagnostics::Debug::{
    SEM_FAILCRITICALERRORS, SEM_NOGPFAULTERRORBOX, SetErrorMode,
};
use windows::Win32::System::Diagnostics::ToolHelp::{
    CreateToolhelp32Snapshot, PROCESSENTRY32W, Process32FirstW, Process32NextW, TH32CS_SNAPPROCESS,
};
use windows::Win32::System::LibraryLoader::{
    LOAD_LIBRARY_SEARCH_APPLICATION_DIR, LOAD_LIBRARY_SEARCH_SYSTEM32, SetDefaultDllDirectories,
};
use windows::Win32::System::ProcessStatus::{
    GetProcessMemoryInfo, PROCESS_MEMORY_COUNTERS, PROCESS_MEMORY_COUNTERS_EX,
};
use windows::Win32::System::Threading::{
    BELOW_NORMAL_PRIORITY_CLASS, CreateProcessW, DETACHED_PROCESS, DeleteProcThreadAttributeList,
    EXTENDED_STARTUPINFO_PRESENT, GetCurrentProcess, GetExitCodeProcess, GetProcessTimes,
    InitializeProcThreadAttributeList, LPPROC_THREAD_ATTRIBUTE_LIST, OpenProcess,
    PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY, PROC_THREAD_ATTRIBUTE_HANDLE_LIST,
    PROC_THREAD_ATTRIBUTE_JOB_LIST, PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY,
    PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, PROCESS_INFORMATION,
    PROCESS_QUERY_LIMITED_INFORMATION, PROCESS_SUSPEND_RESUME, PROCESS_SYNCHRONIZE,
    STARTF_FORCEOFFFEEDBACK, STARTF_USESTDHANDLES, STARTUPINFOEXW, STARTUPINFOW,
    UpdateProcThreadAttribute, WaitForSingleObject,
};
use windows::core::{PCWSTR, PWSTR};

use crate::job::Job;
use crate::sandbox::{self, Sandbox};
use crate::shm::Section;
use crate::{raw, wide};

/// The argument that makes the program a worker. The next one is the kind.
pub const WORKER_ARGUMENT: &str = "--worker";

/// A running worker. Windows ends the process when this value, or all of Leview, goes away.
pub struct Worker {
    process: OwnedHandle,
    id: u32,
    _job: Job,
}

/// The two ends that Leview keeps to talk to a worker.
pub struct Pipes {
    pub requests: PipeWriter,
    pub replies: PipeReader,
}

/// What Windows does not let a process in the sandbox do, even once a broken file has taken it over. They are the
/// `PROCESS_CREATION_MITIGATION_POLICY_*` of `winbase.h`, which the `windows` crate does not have.
const MITIGATIONS: u64 = {
    const STRICT_HANDLE_CHECKS_ALWAYS_ON: u64 = 1 << 24;
    const EXTENSION_POINT_DISABLE_ALWAYS_ON: u64 = 1 << 32;
    const PROHIBIT_DYNAMIC_CODE_ALWAYS_ON: u64 = 1 << 36;
    STRICT_HANDLE_CHECKS_ALWAYS_ON
        | EXTENSION_POINT_DISABLE_ALWAYS_ON
        | PROHIBIT_DYNAMIC_CODE_ALWAYS_ON
};

/// Without it, a process in the sandbox could read what Windows and other programs leave to every packaged application.
const ALL_APPLICATION_PACKAGES_OPT_OUT: u32 = 1;

/// What a process that Leview starts can have. None can start others.
pub struct Confinement<'a> {
    /// Bytes.
    pub memory: usize,
    /// Where it runs, if it must not reach anything.
    pub sandbox: Option<Sandbox>,
    /// The file of its events, which it could not open from a sandbox. It learns its number as its last argument.
    pub trace: Option<&'a File>,
    /// It works only when the others of the computer do not need the processor.
    pub is_behind: bool,
}

/// What a process gets of its parent. Without `errors`, it has nowhere to write them.
#[derive(Clone, Copy)]
struct Handles<'a> {
    input: BorrowedHandle<'a>,
    output: BorrowedHandle<'a>,
    errors: Option<BorrowedHandle<'a>>,
    other: Option<BorrowedHandle<'a>>,
}

impl Confinement<'_> {
    pub fn of_memory(memory: usize) -> Self {
        Self {
            memory,
            sandbox: None,
            trace: None,
            is_behind: false,
        }
    }
}

impl Worker {
    /// Starts `program` as a worker. It gets its two pipes, and no other handle than the one of its events.
    pub fn start(
        program: &Path,
        kind: &str,
        confinement: &Confinement,
    ) -> io::Result<(Self, Pipes)> {
        let (worker_input, requests) = io::pipe()?;
        let (replies, worker_output) = io::pipe()?;
        let pipes = [worker_input.as_handle(), worker_output.as_handle()];
        let number = confinement
            .trace
            .map(|file| (file.as_raw_handle() as HandleValue).to_string());
        let mut arguments = vec![WORKER_ARGUMENT, kind];
        arguments.extend(number.as_deref());
        let worker = Self::launch(program, &arguments, pipes, confinement)?;
        Ok((worker, Pipes { requests, replies }))
    }

    /// The same for a worker in which programs of others work, such as the driver of a printer. Its standard output and error go
    /// nowhere from its first moment, for Windows and for every C runtime that is loaded later, so nothing that they write gets
    /// among its messages. The worker learns the number of the handle for those as its last argument.
    pub fn start_apart(program: &Path, kind: &str, memory: usize) -> io::Result<(Self, Pipes)> {
        let (worker_input, requests) = io::pipe()?;
        let (replies, worker_output) = io::pipe()?;
        let nowhere = OpenOptions::new().write(true).open("NUL")?;
        let number = (worker_output.as_raw_handle() as HandleValue).to_string();
        let handles = Handles {
            input: worker_input.as_handle(),
            output: nowhere.as_handle(),
            errors: Some(nowhere.as_handle()),
            other: Some(worker_output.as_handle()),
        };
        let worker = Self::launch_with(
            program,
            &[WORKER_ARGUMENT, kind, &number],
            handles,
            &Confinement::of_memory(memory),
        )?;
        Ok((worker, Pipes { requests, replies }))
    }

    /// Starts a program that is not Leview, with no input. What it writes is the only thing that it can give.
    pub(crate) fn tool(
        program: &Path,
        arguments: &[&str],
        confinement: &Confinement,
    ) -> io::Result<(Self, PipeReader)> {
        // The end that would write closes here, so its input ends at once.
        let (input, _) = io::pipe()?;
        let (answer, output) = io::pipe()?;
        let pipes = [input.as_handle(), output.as_handle()];
        let tool = Self::launch(program, arguments, pipes, confinement)?;
        Ok((tool, answer))
    }

    /// Starts a program that is not Leview, with no input, whose output is a file. It can only write in it, and does not
    /// learn its name. The others of the computer go before it. It gives what the program writes as errors.
    pub fn writer(
        program: &Path,
        arguments: &[&str],
        given: Vec<u8>,
        file: &File,
        memory: usize,
    ) -> io::Result<(Self, PipeReader)> {
        let (input, mut giver) = io::pipe()?;
        let (answer, errors) = io::pipe()?;
        // C programs ask what kind of file it is before they write.
        let access = FILE_WRITE_DATA | FILE_READ_ATTRIBUTES | SYNCHRONIZE;
        let mut output = HANDLE::default();
        // SAFETY: the handles are open, and the copy is a new one that nobody else owns.
        let output = unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                raw(file.as_handle()),
                GetCurrentProcess(),
                &mut output,
                access.0,
                false,
                DUPLICATE_HANDLE_OPTIONS(0),
            )?;
            OwnedHandle::from_raw_handle(output.0)
        };
        let handles = Handles {
            input: input.as_handle(),
            output: output.as_handle(),
            errors: Some(errors.as_handle()),
            other: None,
        };
        let confinement = Confinement {
            is_behind: true,
            ..Confinement::of_memory(memory)
        };
        let tool = Self::launch_with(program, arguments, handles, &confinement)?;
        // It may not read it all, and it may not fit in the pipe. It ends when the program does, at the latest.
        if !given.is_empty() {
            thread::Builder::new()
                .name("input".to_owned())
                .spawn(move || io::Write::write_all(&mut giver, &given).ok())?;
        }
        Ok((tool, answer))
    }

    pub(crate) fn launch(
        program: &Path,
        arguments: &[&str],
        [input, output]: [BorrowedHandle; 2],
        confinement: &Confinement,
    ) -> io::Result<Self> {
        let handles = Handles {
            input,
            output,
            errors: None,
            other: None,
        };
        Self::launch_with(program, arguments, handles, confinement)
    }

    fn launch_with(
        program: &Path,
        arguments: &[&str],
        handles: Handles,
        confinement: &Confinement,
    ) -> io::Result<Self> {
        let launch = || Self::try_launch(program, arguments, handles, confinement);
        let result = launch();
        let Some(sandbox) = confinement.sandbox else {
            return result;
        };
        let is_missing = |result: &io::Result<Self>| {
            result.as_ref().is_err_and(sandbox::is_missing) && program.exists()
        };
        if !is_missing(&result) {
            return result;
        }
        // The first time, if this Windows asks for the permission of the sandbox on the program: some start it without, also
        // after an update. Windows fails if two prepare it at once, and one of them
        // is enough for both.
        static PREPARING: Mutex<()> = Mutex::new(());
        let _one = PREPARING.lock().unwrap_or_else(PoisonError::into_inner);
        let result = launch();
        if !is_missing(&result) {
            return result;
        }
        sandbox.prepare(program)?;
        // If it still cannot, it does not run outside.
        launch()
    }

    fn try_launch(
        program: &Path,
        arguments: &[&str],
        handles: Handles,
        confinement: &Confinement,
    ) -> io::Result<Self> {
        let job = Job::new(confinement.memory)?;
        if confinement.sandbox.is_some() {
            job.keep_from_the_desktop()?;
        }
        let [input, output] = [handles.input, handles.output].map(raw);
        let errors = handles.errors.map(raw);
        let mut inherited = vec![input, output];
        // Windows takes each one only once.
        inherited.extend(errors.filter(|errors| *errors != output));
        inherited.extend(confinement.trace.map(|file| raw(file.as_handle())));
        inherited.extend(handles.other.map(raw));
        for &handle in &inherited {
            // SAFETY: all of them are open while they are borrowed.
            unsafe { SetHandleInformation(handle, HANDLE_FLAG_INHERIT.0, HANDLE_FLAG_INHERIT)? };
        }

        // A list of handles, because without it a process inherits every one that is marked, also
        // those that another thread has just marked for its own worker.
        let jobs = [raw(job.as_handle())];
        let sid = confinement.sandbox.map(Sandbox::sid).transpose()?;
        let capabilities = sid.as_ref().map(|sid| [sid.capabilities()]);
        let mut attributes = Attributes::new(5)?;
        attributes.set(PROC_THREAD_ATTRIBUTE_HANDLE_LIST, &inherited)?;
        attributes.set(PROC_THREAD_ATTRIBUTE_JOB_LIST, &jobs)?;
        if let Some(capabilities) = &capabilities {
            attributes.set(PROC_THREAD_ATTRIBUTE_SECURITY_CAPABILITIES, capabilities)?;
            attributes.set(PROC_THREAD_ATTRIBUTE_MITIGATION_POLICY, &[MITIGATIONS])?;
            attributes.set(
                PROC_THREAD_ATTRIBUTE_ALL_APPLICATION_PACKAGES_POLICY,
                &[ALL_APPLICATION_PACKAGES_OPT_OUT],
            )?;
        }

        let startup = STARTUPINFOEXW {
            StartupInfo: STARTUPINFOW {
                cb: mem::size_of::<STARTUPINFOEXW>() as u32,
                // The pointer does not turn into the one of a program that is starting.
                dwFlags: STARTF_USESTDHANDLES | STARTF_FORCEOFFFEEDBACK,
                hStdInput: input,
                hStdOutput: output,
                hStdError: errors.unwrap_or(INVALID_HANDLE_VALUE),
                ..Default::default()
            },
            lpAttributeList: attributes.list(),
        };
        // A path cannot have quotes.
        let mut command = OsString::from("\"");
        command.push(program);
        command.push("\"");
        for argument in arguments {
            command.push(" ");
            command.push(quoted(argument));
        }
        let mut command = wide(command);
        let application = wide(program);
        // Not the folder of the user's files, which a worker would keep from being deleted.
        let folder = program.parent().map(wide);
        // Without a console, which would show a window for the programs that use one.
        let mut how = EXTENDED_STARTUPINFO_PRESENT | DETACHED_PROCESS;
        if confinement.is_behind {
            how |= BELOW_NORMAL_PRIORITY_CLASS;
        }
        let mut started = PROCESS_INFORMATION::default();
        // SAFETY: every pointer is to a value that lives until the end of this function.
        unsafe {
            CreateProcessW(
                PCWSTR(application.as_ptr()),
                Some(PWSTR(command.as_mut_ptr())),
                None,
                None,
                true,
                how,
                None,
                PCWSTR(
                    folder
                        .as_ref()
                        .map_or(ptr::null(), |folder| folder.as_ptr()),
                ),
                (&raw const startup).cast(),
                &mut started,
            )?;
        }
        // SAFETY: both are new handles that nobody else owns.
        let (process, _thread) = unsafe {
            (
                OwnedHandle::from_raw_handle(started.hProcess.0),
                OwnedHandle::from_raw_handle(started.hThread.0),
            )
        };
        Ok(Self {
            process,
            id: started.dwProcessId,
            _job: job,
        })
    }

    pub fn id(&self) -> u32 {
        self.id
    }

    /// Lets the worker read a file, by the number returned. It learns nothing else about it.
    pub fn give_file(&self, file: &File) -> io::Result<HandleValue> {
        self.give(file.as_handle(), FILE_GENERIC_READ.0)
    }

    /// Lets the worker write the contents of a file, by the number returned, and nothing else: it can neither rename it
    /// nor learn where it is.
    pub fn give_output(&self, file: &File) -> io::Result<HandleValue> {
        self.give(file.as_handle(), FILE_WRITE_DATA.0)
    }

    /// Lets the worker read shared memory, by the number returned.
    pub fn lend_section(&self, section: &Section) -> io::Result<HandleValue> {
        self.give(section.as_handle(), Section::READ_ACCESS)
    }

    /// Lets the worker write in shared memory, by the number returned.
    pub fn give_section(&self, section: &Section) -> io::Result<HandleValue> {
        self.give(section.as_handle(), Section::WRITE_ACCESS)
    }

    /// Ends the process, whatever it is doing, and waits until it has let go of what it had.
    pub fn end(self) {
        /// Windows ends a process at once, unless it is stuck in a driver.
        const LIMIT_MS: u32 = 5_000;
        let Self { process, _job, .. } = self;
        drop(_job);
        // SAFETY: the handle is open.
        unsafe { WaitForSingleObject(raw(process.as_handle()), LIMIT_MS) };
    }

    /// With which code the process ended. It waits for that, and it is an error if it takes longer than `time`.
    pub fn ending(&self, time: Duration) -> io::Result<u32> {
        let process = raw(self.process.as_handle());
        let mut code = 0;
        // SAFETY: the handle is open, and the number is ours.
        unsafe {
            if WaitForSingleObject(process, time.as_millis() as u32) == WAIT_TIMEOUT {
                return Err(io::Error::from(io::ErrorKind::TimedOut));
            }
            GetExitCodeProcess(process, &mut code)?;
        }
        Ok(code)
    }

    fn give(&self, handle: BorrowedHandle, access: u32) -> io::Result<HandleValue> {
        let mut given = HANDLE::default();
        // SAFETY: both processes and the handle are open. The copy belongs to the worker.
        unsafe {
            DuplicateHandle(
                GetCurrentProcess(),
                raw(handle),
                raw(self.process.as_handle()),
                &mut given,
                access,
                false,
                DUPLICATE_HANDLE_OPTIONS(0),
            )?;
        }
        Ok(given.0 as HandleValue)
    }

    /// Processor time used until now. One that waits for a slow disk uses none.
    pub fn processor_time(&self) -> io::Result<Duration> {
        let [mut created, mut exited, mut kernel, mut user] = [FILETIME::default(); 4];
        // SAFETY: the process handle is open and the four structures are ours.
        unsafe {
            GetProcessTimes(
                raw(self.process.as_handle()),
                &mut created,
                &mut exited,
                &mut kernel,
                &mut user,
            )?;
        }
        let ticks =
            |time: FILETIME| (u64::from(time.dwHighDateTime) << 32) | u64::from(time.dwLowDateTime);
        Ok(Duration::from_nanos((ticks(kernel) + ticks(user)) * 100))
    }
}

/// An argument as programs separate them: between quotes, with a bar before each quote inside, and twice the bars
/// that come before one.
fn quoted(argument: &str) -> String {
    let mut text = String::from("\"");
    let mut bars = 0;
    for letter in argument.chars() {
        match letter {
            '\\' => bars += 1,
            '"' => {
                text.extend(std::iter::repeat_n('\\', bars + 1));
                bars = 0;
            }
            _ => bars = 0,
        }
        text.push(letter);
    }
    text.extend(std::iter::repeat_n('\\', bars));
    text.push('"');
    text
}

/// Runs a program of others and gives what it writes, without a window. It ends if it takes longer than `time`, if
/// it writes more than `limit` bytes or if `is_needless` says that nobody waits for it any more.
pub fn output_of(
    program: &Path,
    arguments: &[&str],
    memory: usize,
    limit: usize,
    time: Duration,
    is_needless: impl Fn() -> bool,
) -> io::Result<Vec<u8>> {
    /// How long until it asks again.
    const STEP: Duration = Duration::from_millis(50);
    let start = Instant::now();
    let (tool, answer) = Worker::tool(program, arguments, &Confinement::of_memory(memory))?;
    let (sender, receiver) = mpsc::channel();
    // It ends when the program does, which is with `tool`.
    thread::Builder::new()
        .name("answer".to_owned())
        .spawn(move || {
            let mut bytes = Vec::new();
            let read = answer.take(limit as u64 + 1).read_to_end(&mut bytes);
            sender.send(read.map(|_| bytes)).ok();
        })?;
    loop {
        match receiver.recv_timeout(STEP) {
            Ok(bytes) => {
                let bytes = bytes?;
                drop(tool);
                return if bytes.len() > limit {
                    Err(io::Error::from(io::ErrorKind::FileTooLarge))
                } else {
                    Ok(bytes)
                };
            }
            Err(RecvTimeoutError::Timeout) if is_needless() => {
                return Err(io::Error::from(io::ErrorKind::Interrupted));
            }
            Err(RecvTimeoutError::Timeout) if start.elapsed() < time => {}
            Err(_) => return Err(io::Error::from(io::ErrorKind::TimedOut)),
        }
    }
}

/// The attributes of a new process that `STARTUPINFOW` has no room for.
struct Attributes<'a> {
    // Of a type with the alignment of a pointer. Windows keeps pointers in it.
    memory: Vec<usize>,
    /// To the values.
    _values: PhantomData<&'a ()>,
}

impl<'a> Attributes<'a> {
    fn new(count: u32) -> io::Result<Self> {
        let mut bytes = 0;
        // SAFETY: without a list, Windows only writes the size it needs, and says it as an error.
        let _ = unsafe { InitializeProcThreadAttributeList(None, count, None, &mut bytes) };
        let mut attributes = Self {
            memory: vec![0; bytes.div_ceil(mem::size_of::<usize>())],
            _values: PhantomData,
        };
        // SAFETY: the memory has the size that Windows has just asked for.
        unsafe {
            InitializeProcThreadAttributeList(Some(attributes.list()), count, None, &mut bytes)?;
        }
        Ok(attributes)
    }

    fn list(&mut self) -> LPPROC_THREAD_ATTRIBUTE_LIST {
        LPPROC_THREAD_ATTRIBUTE_LIST(self.memory.as_mut_ptr().cast::<c_void>())
    }

    /// `values` must be of the type that the attribute has. Windows reads them when the process starts.
    fn set<T>(&mut self, attribute: u32, values: &'a [T]) -> io::Result<()> {
        // SAFETY: the list was initialised in `new`, the size is that of the slice, and this lives no longer than it.
        unsafe {
            UpdateProcThreadAttribute(
                self.list(),
                0,
                attribute as usize,
                Some(values.as_ptr().cast()),
                mem::size_of_val(values),
                None,
                None,
            )?;
        }
        Ok(())
    }
}

impl Drop for Attributes<'_> {
    fn drop(&mut self) {
        // SAFETY: the list was initialised in `new`.
        unsafe { DeleteProcThreadAttributeList(self.list()) };
    }
}

/// What every process of Leview does before anything else: from here on, libraries are loaded only from
/// its own folder and from Windows, and never from the current folder, where a picture may have one beside
/// it, nor from `PATH`.
pub fn restrict_libraries() -> io::Result<()> {
    // SAFETY: it takes no memory of ours.
    unsafe {
        SetDefaultDllDirectories(
            LOAD_LIBRARY_SEARCH_APPLICATION_DIR | LOAD_LIBRARY_SEARCH_SYSTEM32,
        )?;
    }
    Ok(())
}

/// If a worker crashes, it ends without a window of Windows about it.
pub fn prepare_worker() {
    // SAFETY: it takes no memory of ours.
    unsafe { SetErrorMode(SEM_FAILCRITICALERRORS | SEM_NOGPFAULTERRORBOX) };
}

/// Writes in the standard output in all the ways in which a program of others may do it, for the tests.
#[cfg(any(debug_assertions, test))]
pub fn babble() -> io::Result<()> {
    type Write = unsafe extern "C" fn(i32, *const c_void, u32) -> i32;
    const NOISE: &[u8] = b"noise of a driver\n{\"id\":1,\"ok\":\"printed\"}\n";
    let folder = crate::system_folder()?;
    for runtime in ["ucrtbase.dll", "msvcrt.dll"] {
        let library = crate::library::Library::load(&folder.join(runtime))?;
        // SAFETY: `_write` of the C runtime has these parameters, and gets as many bytes as there are.
        unsafe {
            let write = mem::transmute::<*const c_void, Write>(library.function(c"_write")?);
            for output in [1, 2] {
                write(output, NOISE.as_ptr().cast(), NOISE.len() as u32);
            }
        }
    }
    io::Write::write_all(&mut io::stdout(), NOISE)?;
    io::Write::write_all(&mut io::stderr(), NOISE)
}

/// In a worker, the file that a request brings.
pub fn receive_file(value: HandleValue) -> io::Result<File> {
    Ok(receive(value)?.into())
}

pub(crate) fn receive(value: HandleValue) -> io::Result<OwnedHandle> {
    let handle = HANDLE(value as usize as *mut c_void);
    let mut flags = 0;
    // SAFETY: Windows checks the number. The process that wrote the request made this handle for us, says
    // its number only once and does not use it, so from here on it is ours.
    unsafe {
        GetHandleInformation(handle, &mut flags)?;
        Ok(OwnedHandle::from_raw_handle(handle.0))
    }
}

/// The processes that `parent` started and are still running, for the tests and `xtask bench`.
pub fn children(parent: u32) -> io::Result<Vec<u32>> {
    let mut entry = PROCESSENTRY32W {
        dwSize: mem::size_of::<PROCESSENTRY32W>() as u32,
        ..Default::default()
    };
    let mut children = Vec::new();
    // SAFETY: a new handle that nobody else owns, and a structure of ours with its size.
    unsafe {
        let all = CreateToolhelp32Snapshot(TH32CS_SNAPPROCESS, 0)?;
        let _all = OwnedHandle::from_raw_handle(all.0);
        let mut next = Process32FirstW(all, &mut entry);
        while next.is_ok() {
            if entry.th32ParentProcessID == parent {
                children.push(entry.th32ProcessID);
            }
            next = Process32NextW(all, &mut entry);
        }
    }
    Ok(children)
}

/// Stops all the threads of a process, for the tests: from then on it neither answers nor ends by itself.
pub fn freeze(process: u32) -> io::Result<()> {
    windows::core::link!("ntdll.dll" "system" fn NtSuspendProcess(process: HANDLE) -> i32);
    // SAFETY: a new handle that nobody else owns, with the right that the call needs.
    unsafe {
        let process = OpenProcess(PROCESS_SUSPEND_RESUME, false, process)?;
        let process = OwnedHandle::from_raw_handle(process.0);
        NTSTATUS(NtSuspendProcess(HANDLE(process.as_raw_handle()))).ok()?;
    }
    Ok(())
}

/// Memory of a process, in bytes, for the tests and `xtask bench`.
#[derive(Clone, Copy, Debug)]
pub struct Memory {
    /// What only this process uses, in memory or in the page file.
    pub private: usize,
    /// The largest that `private` has been.
    pub peak: usize,
    /// What it has in memory now, with what other processes use too, such as the program itself.
    pub resident: usize,
}

/// Whether a process goes on. One that has ended can still be opened while another program, such as the sound
/// service of Windows, keeps a handle to it.
pub fn is_running(process: u32) -> bool {
    // SAFETY: a new handle that nobody else owns, and it is only asked for its state.
    unsafe {
        let Ok(process) = OpenProcess(PROCESS_SYNCHRONIZE, false, process) else {
            return false;
        };
        let process = OwnedHandle::from_raw_handle(process.0);
        WaitForSingleObject(HANDLE(process.as_raw_handle()), 0) == WAIT_TIMEOUT
    }
}

pub fn memory(process: u32) -> io::Result<Memory> {
    // SAFETY: a new handle that nobody else owns, and a structure of ours with its size.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process)?;
        let process = OwnedHandle::from_raw_handle(process.0);
        let mut counters = PROCESS_MEMORY_COUNTERS_EX::default();
        GetProcessMemoryInfo(
            HANDLE(process.as_raw_handle()),
            (&raw mut counters).cast::<PROCESS_MEMORY_COUNTERS>(),
            mem::size_of_val(&counters) as u32,
        )?;
        Ok(Memory {
            private: counters.PrivateUsage,
            peak: counters.PeakPagefileUsage,
            resident: counters.WorkingSetSize,
        })
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Foundation::FreeLibrary;
    use windows::Win32::System::LibraryLoader::LoadLibraryW;
    use windows::Win32::System::Threading::GetPriorityClass;

    use super::*;

    #[test]
    fn a_handle_that_does_not_exist_is_refused() {
        assert!(receive_file(0).is_err());
        assert!(receive_file(0x00FF_FFF0).is_err());
    }

    #[test]
    fn the_memory_of_a_process_is_known() {
        let memory = memory(std::process::id()).unwrap();
        assert!(memory.private > 0 && memory.resident > 0 && memory.peak >= memory.private / 2);
    }

    #[test]
    fn a_process_that_has_ended_does_not_run_although_it_can_be_opened() {
        assert!(is_running(std::process::id()));
        // This value keeps a handle to it.
        let mut ended = std::process::Command::new("cmd")
            .args(["/c", "exit"])
            .spawn()
            .unwrap();
        ended.wait().unwrap();
        assert!(memory(ended.id()).is_ok());
        assert!(!is_running(ended.id()));
    }

    /// It runs again in a process of its own, because the restriction cannot be undone.
    #[test]
    fn libraries_of_the_current_folder_and_of_path_are_not_loaded() {
        const FOLDER: &str = "LEVIEW_TEST_PLANTED";
        const LIBRARY: &str = "leview-planted.dll";
        if std::env::var_os(FOLDER).is_some() {
            let name = wide(LIBRARY);
            // SAFETY: the name ends with zero, and the library is a copy of one of Windows.
            let load = || unsafe { LoadLibraryW(PCWSTR(name.as_ptr())) };
            let library = load().unwrap();
            // SAFETY: nothing of the library is in use.
            unsafe { FreeLibrary(library).unwrap() };
            restrict_libraries().unwrap();
            assert!(load().is_err());
            return;
        }
        let folder = std::env::temp_dir().join(format!("leview-dll-{}", std::process::id()));
        std::fs::create_dir_all(&folder).unwrap();
        let windows = std::env::var_os("SystemRoot").unwrap();
        std::fs::copy(
            Path::new(&windows).join(r"System32\version.dll"),
            folder.join(LIBRARY),
        )
        .unwrap();
        let name = "process::tests::libraries_of_the_current_folder_and_of_path_are_not_loaded";
        // Once with the library in the current folder, and once in `PATH`.
        for (current, path) in [(folder.as_path(), Path::new("")), (Path::new("."), &folder)] {
            let output = std::process::Command::new(std::env::current_exe().unwrap())
                .args(["--exact", name])
                .env(FOLDER, "1")
                .env("PATH", path)
                .current_dir(current)
                .output()
                .unwrap();
            let text = String::from_utf8_lossy(&output.stdout);
            assert!(
                output.status.success() && text.contains("1 passed"),
                "{text}"
            );
        }
        std::fs::remove_dir_all(folder).unwrap();
    }

    #[test]
    fn a_process_that_was_started_is_a_child() {
        let mut child = std::process::Command::new("cmd")
            .args(["/c", "pause"])
            .stdin(std::process::Stdio::piped())
            .stdout(std::process::Stdio::null())
            .spawn()
            .unwrap();
        assert!(children(std::process::id()).unwrap().contains(&child.id()));
        // Its input closes, so it ends.
        child.wait().unwrap();
        assert!(!children(std::process::id()).unwrap().contains(&child.id()));
    }

    /// It runs again as the other program, which prints the arguments that it gets.
    #[test]
    fn the_arguments_of_another_program_arrive_as_they_are() {
        const MARK: &str = "leview arguments";
        let name = "process::tests::the_arguments_of_another_program_arrive_as_they_are";
        let given = [
            r"C:\folder with spaces\\",
            r#"a "quoted" \" text"#,
            "ñ 日本 & | > %PATH% ^ '",
            r"ends \\",
        ];
        let arguments: Vec<_> = std::env::args().collect();
        if let Some(mark) = arguments.iter().position(|text| text == MARK) {
            assert_eq!(arguments[mark + 1..], given);
            println!("they are the same");
            return;
        }
        let program = std::env::current_exe().unwrap();
        let mut all = vec!["--exact", name, "--nocapture", "--", MARK];
        all.extend(given);
        let run = |limit| {
            output_of(
                &program,
                &all,
                1 << 30,
                limit,
                Duration::from_secs(30),
                || false,
            )
        };
        let text = String::from_utf8(run(1 << 16).unwrap()).unwrap();
        assert!(text.contains("they are the same"), "{text}");
        assert_eq!(
            run(10).unwrap_err().kind(),
            io::ErrorKind::FileTooLarge,
            "it writes more than ten bytes"
        );
    }

    #[test]
    fn a_program_that_takes_too_long_ends() {
        let system = std::env::var_os("SystemRoot").unwrap();
        let program = Path::new(&system).join(r"System32\ping.exe");
        let start = Instant::now();
        let run = |time, is_needless: bool| {
            let arguments = ["-n", "60", "127.0.0.1"];
            output_of(&program, &arguments, 1 << 28, 1 << 20, time, || is_needless)
                .unwrap_err()
                .kind()
        };
        assert_eq!(
            run(Duration::from_millis(300), false),
            io::ErrorKind::TimedOut
        );
        assert_eq!(
            run(Duration::from_secs(30), true),
            io::ErrorKind::Interrupted
        );
        assert!(start.elapsed() < Duration::from_secs(20));
    }

    /// It runs again as the worker. The program of the tests also writes by itself in its output.
    #[test]
    fn what_others_write_does_not_get_among_the_messages() {
        const MARK: &str = "leview messages";
        let name = "process::tests::what_others_write_does_not_get_among_the_messages";
        let arguments: Vec<_> = std::env::args().collect();
        if let Some(mark) = arguments.iter().position(|text| text == MARK) {
            let number = arguments[mark + 1].parse().unwrap();
            let mut messages = receive_file(number).unwrap();
            babble().unwrap();
            io::Write::write_all(&mut messages, b"one\n").unwrap();
            babble().unwrap();
            io::Write::write_all(&mut messages, b"two\n").unwrap();
            return;
        }
        let (input, _) = io::pipe().unwrap();
        let (mut answer, output) = io::pipe().unwrap();
        let nowhere = OpenOptions::new().write(true).open("NUL").unwrap();
        let number = (output.as_raw_handle() as HandleValue).to_string();
        let worker = Worker::launch_with(
            &std::env::current_exe().unwrap(),
            &["--exact", name, "--nocapture", "--", MARK, &number],
            Handles {
                input: input.as_handle(),
                output: nowhere.as_handle(),
                errors: Some(nowhere.as_handle()),
                other: Some(output.as_handle()),
            },
            &Confinement::of_memory(1 << 30),
        )
        .unwrap();
        drop(output);
        let mut text = String::new();
        answer.read_to_string(&mut text).unwrap();
        assert_eq!(text, "one\ntwo\n");
        worker.end();
    }

    /// It runs again as the program that writes, behind the others.
    #[test]
    fn a_program_writes_in_a_file_that_it_does_not_know() {
        const MARK: &str = "leview writer";
        let name = "process::tests::a_program_writes_in_a_file_that_it_does_not_know";
        if std::env::args().any(|text| text == MARK) {
            // SAFETY: it only asks about this process.
            let class = unsafe { GetPriorityClass(GetCurrentProcess()) };
            assert_eq!(class, BELOW_NORMAL_PRIORITY_CLASS.0);
            // More than what fits in a pipe, and then nothing else.
            let mut given = Vec::new();
            io::stdin().read_to_end(&mut given).unwrap();
            assert_eq!(given, [7; 300_000]);
            io::Write::write_all(&mut io::stderr(), b"an error\n").unwrap();
            // SAFETY: the handle is that of the output, which stays open.
            let mut file = std::mem::ManuallyDrop::new(unsafe {
                File::from_raw_handle(io::stdout().as_raw_handle())
            });
            io::Write::write_all(&mut *file, b"the content").unwrap();
            assert!(file.read(&mut [0; 8]).is_err(), "it only writes");
            std::process::exit(7);
        }
        let path = std::env::temp_dir().join(format!("leview-writer-{}", std::process::id()));
        let file = File::create_new(&path).unwrap();
        let arguments = ["--exact", name, "--nocapture", "--", MARK];
        let program = std::env::current_exe().unwrap();
        let given = vec![7; 300_000];
        let (tool, mut errors) =
            Worker::writer(&program, &arguments, given, &file, 1 << 30).unwrap();
        let mut text = String::new();
        errors.read_to_string(&mut text).unwrap();
        let ending = tool.ending(Duration::from_secs(10)).unwrap();
        drop(file);
        let written = std::fs::read_to_string(&path).unwrap();
        std::fs::remove_file(path).unwrap();
        assert_eq!((ending, &text[..]), (7, "an error\n"));
        assert!(written.ends_with("the content"), "{written}");
    }

    #[test]
    fn a_program_that_does_not_exist_gives_an_error() {
        let missing = std::env::temp_dir().join("leview no such program.exe");
        assert!(Worker::start(&missing, "image", &Confinement::of_memory(1 << 30)).is_err());
    }
}
