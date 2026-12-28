//! The part of Windows that knows the printers. Its library is loaded the first time that somebody prints: the program starts
//! sooner without it, and it can only come from the folder of Windows.

use std::ffi::c_void;
use std::io;
use std::mem::{size_of, transmute};
use std::ptr;

use windows::Win32::Foundation::{ERROR_INSUFFICIENT_BUFFER, ERROR_INVALID_PARAMETER, HWND};
use windows::Win32::Graphics::Gdi::{DEVMODEW, DM_IN_BUFFER, DM_OUT_BUFFER};
use windows::Win32::Graphics::Printing::{
    JOB_CONTROL_DELETE, JOB_INFO_1W, PRINTER_ATTRIBUTE_WORK_OFFLINE, PRINTER_ENUM_CONNECTIONS,
    PRINTER_ENUM_LOCAL, PRINTER_HANDLE, PRINTER_INFO_2W, PRINTER_INFO_4W, PRINTER_STATUS_DOOR_OPEN,
    PRINTER_STATUS_ERROR, PRINTER_STATUS_NO_TONER, PRINTER_STATUS_NOT_AVAILABLE,
    PRINTER_STATUS_OFFLINE, PRINTER_STATUS_OUTPUT_BIN_FULL, PRINTER_STATUS_PAPER_JAM,
    PRINTER_STATUS_PAPER_OUT, PRINTER_STATUS_PAPER_PROBLEM, PRINTER_STATUS_PAUSED,
    PRINTER_STATUS_SERVER_OFFLINE, PRINTER_STATUS_SERVER_UNKNOWN, PRINTER_STATUS_USER_INTERVENTION,
};
use windows::Win32::Storage::Xps::DC_COPIES;
use windows::core::{BOOL, PWSTR};

use super::{LEAST_MODE, Trouble};
use crate::library::Library;
use crate::{system_folder, wide};

/// How many times a list is asked for again because it has grown meanwhile.
const ATTEMPTS: usize = 5;

type Enumerate =
    unsafe extern "system" fn(u32, *const u16, u32, *mut u8, u32, *mut u32, *mut u32) -> BOOL;
type Preferred = unsafe extern "system" fn(*mut u16, *mut u32) -> BOOL;
type Open = unsafe extern "system" fn(*const u16, *mut PRINTER_HANDLE, *const u8) -> BOOL;
type Close = unsafe extern "system" fn(PRINTER_HANDLE) -> BOOL;
type EnumerateJobs = unsafe extern "system" fn(
    PRINTER_HANDLE,
    u32,
    u32,
    u32,
    *mut u8,
    u32,
    *mut u32,
    *mut u32,
) -> BOOL;
type GetJob = unsafe extern "system" fn(PRINTER_HANDLE, u32, u32, *mut u8, u32, *mut u32) -> BOOL;
type SetJob = unsafe extern "system" fn(PRINTER_HANDLE, u32, u32, *const u8, u32) -> BOOL;
type Get = unsafe extern "system" fn(PRINTER_HANDLE, u32, *mut u8, u32, *mut u32) -> BOOL;
type Properties = unsafe extern "system" fn(
    HWND,
    PRINTER_HANDLE,
    *const u16,
    *mut DEVMODEW,
    *const DEVMODEW,
    u32,
) -> i32;
type Capabilities =
    unsafe extern "system" fn(*const u16, *const u16, u16, *mut u16, *const DEVMODEW) -> i32;

pub struct Spooler {
    enumerate: Enumerate,
    default: Preferred,
    open: Open,
    close: Close,
    get: Get,
    enumerate_jobs: EnumerateJobs,
    get_job: GetJob,
    set_job: SetJob,
    properties: Properties,
    capabilities: Capabilities,
}

/// An open printer.
pub struct Handle(PRINTER_HANDLE, Close);

impl Drop for Handle {
    fn drop(&mut self) {
        // SAFETY: it is ours, and nobody uses it after this.
        unsafe {
            let _ = (self.1)(self.0);
        }
    }
}

impl Spooler {
    pub fn load() -> io::Result<Self> {
        let library = Library::load(&system_folder()?.join("winspool.drv"))?;
        // SAFETY: each function has the parameters that `winspool.h` gives it, and the library stays loaded.
        unsafe {
            Ok(Self {
                enumerate: transmute::<*const c_void, Enumerate>(
                    library.function(c"EnumPrintersW")?,
                ),
                default: transmute::<*const c_void, Preferred>(
                    library.function(c"GetDefaultPrinterW")?,
                ),
                open: transmute::<*const c_void, Open>(library.function(c"OpenPrinterW")?),
                close: transmute::<*const c_void, Close>(library.function(c"ClosePrinter")?),
                get: transmute::<*const c_void, Get>(library.function(c"GetPrinterW")?),
                enumerate_jobs: transmute::<*const c_void, EnumerateJobs>(
                    library.function(c"EnumJobsW")?,
                ),
                get_job: transmute::<*const c_void, GetJob>(library.function(c"GetJobW")?),
                set_job: transmute::<*const c_void, SetJob>(library.function(c"SetJobW")?),
                properties: transmute::<*const c_void, Properties>(
                    library.function(c"DocumentPropertiesW")?,
                ),
                capabilities: transmute::<*const c_void, Capabilities>(
                    library.function(c"DeviceCapabilitiesW")?,
                ),
            })
        }
    }

    /// The names of all the printers, without asking anything to any of them.
    pub fn names(&self) -> io::Result<Vec<String>> {
        let mut count = 0;
        let list = sized(|bytes, length, needed| {
            // SAFETY: there are `length` bytes, aligned to 8, and the two numbers are ours.
            unsafe {
                (self.enumerate)(
                    PRINTER_ENUM_LOCAL | PRINTER_ENUM_CONNECTIONS,
                    ptr::null(),
                    4,
                    bytes,
                    length,
                    needed,
                    &mut count,
                )
            }
        })?;
        let list: *const PRINTER_INFO_4W = list.as_ptr().cast();
        let names = (0..count as usize).map(|place| {
            // SAFETY: Windows has written so many of them there, and each name ends with a zero in the same memory.
            unsafe { (*list.add(place)).pPrinterName.to_string() }
        });
        // One whose name is not Unicode could not be asked for by it.
        Ok(names.filter_map(Result::ok).collect())
    }

    pub fn default(&self) -> Option<String> {
        let mut length = 0;
        // SAFETY: without memory it only says how many letters it needs, and then it gets them.
        unsafe {
            let _ = (self.default)(ptr::null_mut(), &mut length);
            let mut name = vec![0; length as usize];
            (self.default)(name.as_mut_ptr(), &mut length).ok().ok()?;
            let end = name.iter().position(|unit| *unit == 0)?;
            String::from_utf16(&name[..end]).ok()
        }
    }

    pub fn open(&self, name: &str) -> io::Result<Handle> {
        let name = wide(name);
        let mut printer = PRINTER_HANDLE::default();
        // SAFETY: the name ends with a zero, and the handle is ours.
        unsafe {
            if !(self.open)(name.as_ptr(), &mut printer, ptr::null()).as_bool() {
                return Err(io::Error::last_os_error());
            }
        }
        Ok(Handle(printer, self.close))
    }

    /// What the user has to look at before it prints.
    pub fn trouble(&self, printer: &Handle) -> io::Result<Option<Trouble>> {
        let info = sized(|bytes, length, needed| {
            // SAFETY: there are `length` bytes, aligned to 8, and the number is ours.
            unsafe { (self.get)(printer.0, 2, bytes, length, needed) }
        })?;
        // SAFETY: Windows has written one there.
        let info: &PRINTER_INFO_2W = unsafe { &*info.as_ptr().cast() };
        Ok(trouble(info.Status, info.Attributes))
    }

    /// Whether Windows asks for the name of a file before it prints there.
    pub fn asks(&self, printer: &Handle) -> io::Result<bool> {
        const ASKING: [&str; 2] = ["PORTPROMPT:", "FILE:"];
        let info = sized(|bytes, length, needed| {
            // SAFETY: there are `length` bytes, aligned to 8, and the number is ours.
            unsafe { (self.get)(printer.0, 2, bytes, length, needed) }
        })?;
        // SAFETY: Windows has written one there.
        let info: &PRINTER_INFO_2W = unsafe { &*info.as_ptr().cast() };
        let ports = text_of(info.pPortName).to_uppercase();
        Ok(ports.split(',').any(|port| ASKING.contains(&port.trim())))
    }

    /// The printer and the document of a job that is still in the queue. Nothing if there is none with that number.
    pub fn job(&self, printer: &Handle, number: u32) -> io::Result<Option<[String; 2]>> {
        let info = sized(|bytes, length, needed| {
            // SAFETY: there are `length` bytes, aligned to 8, and the number is ours.
            unsafe { (self.get_job)(printer.0, number, 1, bytes, length, needed) }
        });
        let info = match info {
            Err(error) if error.raw_os_error() == Some(ERROR_INVALID_PARAMETER.0 as i32) => {
                return Ok(None);
            }
            info => info?,
        };
        // SAFETY: Windows has written one there.
        let info: &JOB_INFO_1W = unsafe { &*info.as_ptr().cast() };
        let texts = [info.pPrinterName, info.pDocument].map(text_of);
        Ok(Some(texts))
    }

    /// The numbers and the documents of all the jobs of a printer.
    pub fn jobs(&self, printer: &Handle) -> io::Result<Vec<(u32, String)>> {
        let mut count = 0;
        let list = sized(|bytes, length, needed| {
            // SAFETY: there are `length` bytes, aligned to 8, and the two numbers are ours.
            unsafe {
                (self.enumerate_jobs)(printer.0, 0, 1000, 1, bytes, length, needed, &mut count)
            }
        })?;
        let list: *const JOB_INFO_1W = list.as_ptr().cast();
        let jobs = (0..count as usize).map(|place| {
            // SAFETY: Windows has written so many of them there.
            let job = unsafe { &*list.add(place) };
            (job.JobId, text_of(job.pDocument))
        });
        Ok(jobs.collect())
    }

    /// Takes a job out of the queue.
    pub fn delete_job(&self, printer: &Handle, number: u32) -> io::Result<()> {
        // SAFETY: the printer is open, and this order brings no memory.
        let is_done =
            unsafe { (self.set_job)(printer.0, number, 0, ptr::null(), JOB_CONTROL_DELETE) };
        if is_done.as_bool() {
            Ok(())
        } else {
            Err(io::Error::last_os_error())
        }
    }

    /// The settings of a printer, in as many bytes as its driver wants: those that the user has chosen in Windows or, from
    /// `changed`, those that it can really do.
    pub fn settings(
        &self,
        printer: &Handle,
        name: &str,
        changed: Option<&[u64]>,
    ) -> io::Result<Vec<u64>> {
        let name = wide(name);
        let no_window = HWND::default();
        // SAFETY: with no memory and no order, it says how many bytes it needs.
        let length = unsafe {
            (self.properties)(
                no_window,
                printer.0,
                name.as_ptr(),
                ptr::null_mut(),
                ptr::null(),
                0,
            )
        };
        let length = usize::try_from(length).map_err(|_| io::Error::last_os_error())?;
        // No driver keeps this much, and a broken one could ask for anything.
        const MOST: usize = 16 << 20;
        if !(LEAST_MODE..=MOST).contains(&length) {
            return Err(io::Error::other("its settings make no sense"));
        }
        let mut settings = vec![0_u64; length.max(size_of::<DEVMODEW>()).div_ceil(8)];
        let order = DM_OUT_BUFFER.0 | changed.map_or(0, |_| DM_IN_BUFFER.0);
        // SAFETY: there are as many bytes as it has asked for. `changed` is what it gave before, with its own length in it.
        let done = unsafe {
            (self.properties)(
                no_window,
                printer.0,
                name.as_ptr(),
                settings.as_mut_ptr().cast(),
                changed.map_or(ptr::null(), |changed| changed.as_ptr().cast()),
                order,
            )
        };
        // `IDOK`.
        if done != 1 {
            return Err(io::Error::last_os_error());
        }
        Ok(settings)
    }

    /// How many copies of a sheet it makes itself.
    pub fn most_copies(&self, name: &str, settings: *const DEVMODEW) -> u32 {
        let name = wide(name);
        // SAFETY: the name ends with a zero, and the settings are whole. For this question it writes nothing.
        let copies = unsafe {
            (self.capabilities)(
                name.as_ptr(),
                ptr::null(),
                DC_COPIES.0,
                ptr::null_mut(),
                settings,
            )
        };
        copies.clamp(1, i16::MAX.into()) as u32
    }
}

/// A text of something that Windows has written, which may not have it.
fn text_of(text: PWSTR) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: it ends with a zero, in the memory of what it is of, which is still here.
    String::from_utf16_lossy(unsafe { text.as_wide() })
}

fn trouble(status: u32, attributes: u32) -> Option<Trouble> {
    const AWAY: u32 = PRINTER_STATUS_OFFLINE
        | PRINTER_STATUS_NOT_AVAILABLE
        | PRINTER_STATUS_SERVER_OFFLINE
        | PRINTER_STATUS_SERVER_UNKNOWN;
    const STUCK: u32 = PRINTER_STATUS_ERROR
        | PRINTER_STATUS_DOOR_OPEN
        | PRINTER_STATUS_NO_TONER
        | PRINTER_STATUS_OUTPUT_BIN_FULL
        | PRINTER_STATUS_PAPER_JAM
        | PRINTER_STATUS_PAPER_PROBLEM
        | PRINTER_STATUS_USER_INTERVENTION;
    if status & AWAY != 0 || attributes & PRINTER_ATTRIBUTE_WORK_OFFLINE != 0 {
        Some(Trouble::Offline)
    } else if status & PRINTER_STATUS_PAUSED != 0 {
        Some(Trouble::Paused)
    } else if status & PRINTER_STATUS_PAPER_OUT != 0 {
        Some(Trouble::NoPaper)
    } else {
        (status & STUCK != 0).then_some(Trouble::Other)
    }
}

/// Memory with what a function writes, once it has said how many bytes it needs.
fn sized(mut ask: impl FnMut(*mut u8, u32, &mut u32) -> BOOL) -> io::Result<Vec<u64>> {
    let mut memory: Vec<u64> = Vec::new();
    for _ in 0..ATTEMPTS {
        let mut needed = 0;
        let length = size_of::<u64>() * memory.len();
        if ask(memory.as_mut_ptr().cast(), length as u32, &mut needed).as_bool() {
            // Nobody has to read what is not there.
            if memory.is_empty() {
                memory.push(0);
            }
            return Ok(memory);
        }
        let error = io::Error::last_os_error();
        if error.raw_os_error() != Some(ERROR_INSUFFICIENT_BUFFER.0 as i32) {
            return Err(error);
        }
        memory = vec![0_u64; (needed as usize).div_ceil(8)];
    }
    Err(io::Error::other("the list does not stop growing"))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn what_a_printer_says_is_understood() {
        assert_eq!(trouble(0, 0), None);
        // It is only working.
        assert_eq!(trouble(0x400 | 0x200, 0), None);
        assert_eq!(trouble(0, 0x400), Some(Trouble::Offline));
        assert_eq!(trouble(0x80 | 0x10, 0), Some(Trouble::Offline));
        assert_eq!(trouble(0x1, 0), Some(Trouble::Paused));
        assert_eq!(trouble(0x10, 0), Some(Trouble::NoPaper));
        assert_eq!(trouble(0x8, 0), Some(Trouble::Other));
    }

    #[test]
    fn a_list_may_grow_while_it_is_asked_for() {
        let mut asked = 0;
        let memory = sized(|_, length, needed| {
            asked += 1;
            *needed = 24 * asked;
            if length < *needed {
                // SAFETY: it only leaves a number for this thread.
                unsafe {
                    windows::Win32::Foundation::SetLastError(ERROR_INSUFFICIENT_BUFFER);
                }
                return BOOL(i32::from(asked == 3));
            }
            BOOL(1)
        });
        assert_eq!(memory.unwrap().len(), 6);
    }
}
