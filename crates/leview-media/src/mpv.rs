//! The part of libmpv that Leview uses. The library is loaded while the media worker runs, with its full
//! path, so no other process of Leview has it in memory.
#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr::NonNull;
use std::sync::{Mutex, PoisonError};
use std::{io, mem, ptr};

use leview_core::{Error, ErrorKind};
use leview_win::library::Library;

/// The version of the interface that these bindings follow. The part before the point must be the same.
const API_VERSION: u32 = 2;

/// Formats of a value.
const FORMAT_NONE: c_int = 0;
const FORMAT_FLAG: c_int = 3;
const FORMAT_INT64: c_int = 4;
const FORMAT_DOUBLE: c_int = 5;

type Handle = *mut c_void;

/// `mpv_event`.
#[repr(C)]
struct RawEvent {
    id: c_int,
    error: c_int,
    reply_userdata: u64,
    data: *mut c_void,
}

/// `mpv_event_property`.
#[repr(C)]
struct RawProperty {
    name: *const c_char,
    format: c_int,
    data: *mut c_void,
}

/// `mpv_event_end_file`, without the fields that Leview does not read.
#[repr(C)]
struct RawEndFile {
    reason: c_int,
    error: c_int,
}

/// `mpv_event_log_message`, without the fields that Leview does not read.
#[repr(C)]
struct RawLog {
    prefix: *const c_char,
    level: *const c_char,
    text: *const c_char,
}

/// Declares the functions of the library and how to find them.
macro_rules! functions {
    ($($name:ident: fn($($argument:ty),*) $(-> $result:ty)?,)*) => {
        #[derive(Clone, Copy)]
        struct Functions {
            $($name: unsafe extern "C" fn($($argument),*) $(-> $result)?,)*
        }

        impl Functions {
            fn find(library: Library) -> io::Result<Self> {
                $(
                    let name = concat!("mpv_", stringify!($name), "\0");
                    let name = CStr::from_bytes_until_nul(name.as_bytes()).unwrap_or_default();
                    let address = library.function(name)?;
                    // SAFETY: the types are those of the header `client.h` of this version, and the
                    // address is not null.
                    let $name = unsafe {
                        mem::transmute::<
                            *const c_void,
                            unsafe extern "C" fn($($argument),*) $(-> $result)?,
                        >(address)
                    };
                )*
                Ok(Self { $($name,)* })
            }
        }
    };
}

functions! {
    client_api_version: fn() -> u32,
    create: fn() -> Handle,
    initialize: fn(Handle) -> c_int,
    terminate_destroy: fn(Handle),
    error_string: fn(c_int) -> *const c_char,
    free: fn(*mut c_void),
    set_option_string: fn(Handle, *const c_char, *const c_char) -> c_int,
    command_async: fn(Handle, u64, *const *const c_char) -> c_int,
    get_property: fn(Handle, *const c_char, c_int, *mut c_void) -> c_int,
    get_property_string: fn(Handle, *const c_char) -> *mut c_char,
    observe_property: fn(Handle, u64, *const c_char, c_int) -> c_int,
    request_log_messages: fn(Handle, *const c_char) -> c_int,
    wait_event: fn(Handle, f64) -> *mut RawEvent,
    wakeup: fn(Handle),
}

/// What a property has now.
#[derive(Clone, Debug, PartialEq)]
pub enum Value {
    /// It has nothing at the moment.
    None,
    Flag(bool),
    Number(f64),
}

/// How a property is asked for.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Format {
    Flag,
    Number,
    /// Only that it has changed: the event brings [`Value::None`].
    Nothing,
}

/// What happened in the player.
#[derive(Clone, Debug, PartialEq)]
pub enum Event {
    /// The time to wait is over.
    Nothing,
    Shutdown,
    /// The file is open and its tracks are known.
    Loaded,
    /// The file is no longer open, because of this error if there is one.
    Ended(Option<Error>),
    /// The file is a list of other files, which mpv would open now.
    Redirected,
    /// The first picture after opening or moving is on screen.
    Restarted,
    /// The answer to a command, by the number it was sent with, with its error if it failed.
    Answer(u64, Option<Error>),
    /// The property that was observed with this number has changed.
    Changed(u64, Value),
    /// A technical text about a problem: who says it, how serious it is, and the text.
    Log {
        prefix: String,
        level: String,
        text: String,
    },
    /// Nothing that Leview uses.
    Other,
}

/// A player. Its functions can be called from several threads.
pub struct Mpv {
    handle: NonNull<c_void>,
    functions: Functions,
    /// Only one thread at a time can wait for events.
    waiting: Mutex<()>,
}

// SAFETY: libmpv allows its functions to be called from any thread at the same time. The exception is
// `mpv_wait_event`, which is only called with `waiting` locked.
unsafe impl Send for Mpv {}
// SAFETY: the same as above.
unsafe impl Sync for Mpv {}

impl Mpv {
    /// Loads the library of this file and makes a player with these options.
    pub fn new(library: &Path, options: &[(&str, &str)]) -> Result<Self, Error> {
        let functions = Functions::find(Library::load(library)?)?;
        // SAFETY: it takes nothing.
        let version = unsafe { (functions.client_api_version)() };
        if version >> 16 != API_VERSION {
            return Err(internal(format!("libmpv has the interface {version:#x}")));
        }
        // SAFETY: it takes nothing. A null handle is refused below.
        let handle = NonNull::new(unsafe { (functions.create)() })
            .ok_or_else(|| internal("libmpv could not start"))?;
        let mpv = Self {
            handle,
            functions,
            waiting: Mutex::new(()),
        };
        for (name, value) in options {
            let (c_name, c_value) = (text(name)?, text(value)?);
            // SAFETY: the handle is valid and both texts end with zero.
            let result = unsafe {
                (functions.set_option_string)(mpv.raw(), c_name.as_ptr(), c_value.as_ptr())
            };
            mpv.check(result, name)?;
        }
        // SAFETY: the handle is valid.
        let result = unsafe { (functions.initialize)(mpv.raw()) };
        mpv.check(result, "initialize")?;
        Ok(mpv)
    }

    fn raw(&self) -> Handle {
        self.handle.as_ptr()
    }

    /// Sends a command, which is done later. [`Event::Answer`] brings `number` when it is.
    pub fn command(&self, number: u64, arguments: &[&str]) -> Result<(), Error> {
        let texts = arguments
            .iter()
            .map(|argument| text(argument))
            .collect::<Result<Vec<_>, _>>()?;
        let mut pointers: Vec<_> = texts.iter().map(|text| text.as_ptr()).collect();
        pointers.push(ptr::null());
        // SAFETY: the list ends with null and its texts with zero. libmpv copies them.
        let result =
            unsafe { (self.functions.command_async)(self.raw(), number, pointers.as_ptr()) };
        self.check(result, arguments.first().copied().unwrap_or_default())
    }

    /// Asks for [`Event::Changed`] with `number`, now and each time that the property changes.
    pub fn observe(&self, number: u64, name: &str, format: Format) -> Result<(), Error> {
        let c_name = text(name)?;
        let format = match format {
            Format::Flag => FORMAT_FLAG,
            Format::Number => FORMAT_DOUBLE,
            Format::Nothing => FORMAT_NONE,
        };
        // SAFETY: the handle is valid and the name ends with zero.
        let result = unsafe {
            (self.functions.observe_property)(self.raw(), number, c_name.as_ptr(), format)
        };
        self.check(result, name)
    }

    /// Asks for [`Event::Log`] of this level and the more serious ones.
    pub fn observe_log(&self, level: &str) -> Result<(), Error> {
        let c_level = text(level)?;
        // SAFETY: the handle is valid and the level ends with zero.
        let result = unsafe { (self.functions.request_log_messages)(self.raw(), c_level.as_ptr()) };
        self.check(result, level)
    }

    pub fn text(&self, name: &str) -> Option<String> {
        let name = text(name).ok()?;
        // SAFETY: the handle is valid and the name ends with zero. The text is ours until it is freed.
        unsafe {
            let value = (self.functions.get_property_string)(self.raw(), name.as_ptr());
            if value.is_null() {
                return None;
            }
            let text = read(value);
            (self.functions.free)(value.cast());
            Some(text)
        }
    }

    pub fn number(&self, name: &str) -> Option<f64> {
        let mut value = 0.0_f64;
        self.get(name, FORMAT_DOUBLE, &mut value).then_some(value)
    }

    pub fn integer(&self, name: &str) -> Option<i64> {
        let mut value = 0_i64;
        self.get(name, FORMAT_INT64, &mut value).then_some(value)
    }

    pub fn flag(&self, name: &str) -> Option<bool> {
        let mut value: c_int = 0;
        self.get(name, FORMAT_FLAG, &mut value)
            .then_some(value != 0)
    }

    /// Reads a property. `T` must be the type that libmpv gives to `format`.
    fn get<T: Copy>(&self, name: &str, format: c_int, value: &mut T) -> bool {
        let Ok(name) = text(name) else {
            return false;
        };
        // SAFETY: the handle is valid, the name ends with zero and `value` has the type of `format`.
        let result = unsafe {
            (self.functions.get_property)(
                self.raw(),
                name.as_ptr(),
                format,
                ptr::from_mut(value).cast(),
            )
        };
        result >= 0
    }

    /// Waits for the next event, for as many seconds at most.
    pub fn wait(&self, seconds: f64) -> Event {
        let _alone = self.waiting.lock().unwrap_or_else(PoisonError::into_inner);
        // SAFETY: the handle is valid, and nobody else is waiting because of the lock. The event and what
        // it points to are valid until the next call, and all is copied here. The type of `data`
        // is the one that `client.h` gives for each kind of event.
        unsafe {
            let event = &*(self.functions.wait_event)(self.raw(), seconds);
            match event.id {
                0 => Event::Nothing,
                1 => Event::Shutdown,
                2 => {
                    let log = &*event.data.cast::<RawLog>();
                    Event::Log {
                        prefix: read(log.prefix),
                        level: read(log.level),
                        text: read(log.text).trim_end().to_owned(),
                    }
                }
                5 => Event::Answer(event.reply_userdata, self.error(event.error)),
                7 => {
                    let end = &*event.data.cast::<RawEndFile>();
                    if end.reason == 5 {
                        Event::Redirected
                    } else {
                        Event::Ended(self.error(end.error))
                    }
                }
                8 => Event::Loaded,
                21 => Event::Restarted,
                22 => Event::Changed(
                    event.reply_userdata,
                    property(&*event.data.cast::<RawProperty>()),
                ),
                _ => Event::Other,
            }
        }
    }

    /// Ends the current or the next [`Mpv::wait`].
    pub fn wake(&self) {
        // SAFETY: the handle is valid.
        unsafe { (self.functions.wakeup)(self.raw()) };
    }

    fn check(&self, result: c_int, what: &str) -> Result<(), Error> {
        match self.error(result) {
            None => Ok(()),
            Some(error) => Err(Error::new(error.kind, format!("{what}: {}", error.detail))),
        }
    }

    /// The error that a negative number means.
    fn error(&self, result: c_int) -> Option<Error> {
        let kind = match result {
            0.. => return None,
            // There is nothing to play.
            -16 => ErrorKind::Unsupported,
            // The UI process has recognised its format already, so if mpv does not, it is damaged.
            -13 | -17 => ErrorKind::Damaged,
            _ => ErrorKind::Internal,
        };
        // SAFETY: it gives a constant text for any number.
        let detail = unsafe { read((self.functions.error_string)(result)) };
        Some(Error::new(kind, detail))
    }
}

impl Drop for Mpv {
    fn drop(&mut self) {
        // SAFETY: the handle is valid and nobody can use it after this.
        unsafe { (self.functions.terminate_destroy)(self.raw()) };
    }
}

/// # Safety
///
/// `data` must point to a value of the type that libmpv gives to `format`.
unsafe fn property(property: &RawProperty) -> Value {
    // SAFETY: what the caller says.
    unsafe {
        match property.format {
            FORMAT_NONE => Value::None,
            FORMAT_FLAG => Value::Flag(*property.data.cast::<c_int>() != 0),
            FORMAT_DOUBLE => Value::Number(*property.data.cast::<f64>()),
            _ => Value::None,
        }
    }
}

/// Copies a text of libmpv.
///
/// # Safety
///
/// `text` must be null or end with zero.
unsafe fn read(text: *const c_char) -> String {
    if text.is_null() {
        return String::new();
    }
    // SAFETY: what the caller says.
    unsafe { CStr::from_ptr(text) }
        .to_string_lossy()
        .into_owned()
}

fn text(text: &str) -> Result<CString, Error> {
    CString::new(text).map_err(|_| internal("a text with a zero in it"))
}

fn internal(detail: impl std::fmt::Display) -> Error {
    Error::new(ErrorKind::Internal, detail)
}
