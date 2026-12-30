//! The part of libmpv that Leview uses. The library is loaded while the media worker runs, with its full
//! path, so no other process of Leview has it in memory.
#![allow(unsafe_code)]

use std::ffi::{CStr, CString, c_char, c_int, c_void};
use std::path::Path;
use std::ptr::NonNull;
use std::sync::{Mutex, PoisonError};
use std::thread::Thread;
use std::{fmt, io, mem, ptr, slice};

use leview_core::limits::check_image_size;
use leview_core::picture::{self, PIXEL_BYTES, Size};
use leview_core::{Error, ErrorKind};
use leview_win::library::Library;

/// The version of the interface that these bindings follow. The part before the point must be the same.
const API_VERSION: u32 = 2;

/// Formats of a value.
const FORMAT_NONE: c_int = 0;
const FORMAT_STRING: c_int = 1;
const FORMAT_FLAG: c_int = 3;
const FORMAT_INT64: c_int = 4;
const FORMAT_DOUBLE: c_int = 5;
const FORMAT_NODE_MAP: c_int = 8;
const FORMAT_BYTES: c_int = 9;

/// What says how a picture is drawn in memory: `mpv_render_param_type` of `render.h`.
const DRAW_END: c_int = 0;
const DRAW_API: c_int = 1;
const DRAW_WAITS: c_int = 12;
const DRAW_SIZE: c_int = 17;
const DRAW_FORMAT: c_int = 18;
const DRAW_STRIDE: c_int = 19;
const DRAW_POINTER: c_int = 20;
/// There is a new picture to draw.
const NEW_PICTURE: u64 = 1;
/// Blue, green, red and a byte that says nothing.
const PIXELS: &CStr = c"bgr0";
/// Where a row starts, so that it is drawn with the fastest instructions.
const ALIGNMENT: usize = 64;

type Handle = *mut c_void;
type Callback = Option<unsafe extern "C" fn(*mut c_void)>;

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

/// `mpv_node`. Each format uses the value in its own way.
#[repr(C)]
#[derive(Clone, Copy)]
struct RawNode {
    value: RawValue,
    format: c_int,
}

#[repr(C)]
#[derive(Clone, Copy)]
union RawValue {
    text: *const c_char,
    number: i64,
    map: *const RawMap,
    bytes: *const RawBytes,
}

/// `mpv_node_list`, when it is a map.
#[repr(C)]
struct RawMap {
    count: c_int,
    values: *const RawNode,
    names: *const *const c_char,
}

/// `mpv_byte_array`.
#[repr(C)]
struct RawBytes {
    data: *const u8,
    length: usize,
}

/// `mpv_render_param`.
#[repr(C)]
struct RawDraw {
    kind: c_int,
    value: *mut c_void,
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
    set_wakeup_callback: fn(Handle, Callback, *mut c_void),
    render_context_create: fn(*mut Handle, Handle, *mut RawDraw) -> c_int,
    render_context_set_update_callback: fn(Handle, Callback, *mut c_void),
    render_context_update: fn(Handle) -> u64,
    render_context_render: fn(Handle, *mut RawDraw) -> c_int,
    render_context_free: fn(Handle),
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
    /// It begins to move to another point.
    Seeking,
    /// The first picture after opening or moving is on screen.
    Restarted,
    /// The answer to a command, by the number it was sent with, with its error if it failed.
    Answer(u64, Option<Error>),
    /// The same for a command that gives the picture on screen.
    Shot(u64, Result<Shot, Error>),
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

/// A picture of a video, with its own size.
#[derive(Clone, PartialEq)]
pub struct Shot {
    pub size: Size,
    /// Blue, green, red and alpha, without space between rows. Nothing can be seen through it.
    pub bytes: Vec<u8>,
}

impl fmt::Debug for Shot {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "Shot({:?})", self.size)
    }
}

/// A player. Its functions can be called from several threads.
pub struct Mpv {
    handle: NonNull<c_void>,
    functions: Functions,
    /// Only one thread at a time can wait for events.
    waiting: Mutex<()>,
    /// Who is told that there are events, for as long as libmpv can do it.
    listener: Option<Box<Thread>>,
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
            listener: None,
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

    /// Wakes up a thread, which is parked, each time that there may be an event.
    pub fn tell(&mut self, thread: Thread) {
        let thread = self.listener.insert(Box::new(thread));
        let data = ptr::from_ref::<Thread>(thread).cast_mut().cast();
        // SAFETY: the handle is valid, and the thread lives until after the player ends.
        unsafe { (self.functions.set_wakeup_callback)(self.raw(), Some(unpark), data) };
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
                5 => {
                    let (number, error) = (event.reply_userdata, self.error(event.error));
                    // `mpv_event_command` has nothing else.
                    let result = event.data.cast::<RawNode>();
                    let is_map = !result.is_null() && (*result).format == FORMAT_NODE_MAP;
                    match error {
                        None if is_map => shot(&*result)
                            .map_or(Event::Answer(number, None), |shot| {
                                Event::Shot(number, shot)
                            }),
                        error => Event::Answer(number, error),
                    }
                }
                7 => {
                    let end = &*event.data.cast::<RawEndFile>();
                    if end.reason == 5 {
                        Event::Redirected
                    } else {
                        Event::Ended(self.error(end.error))
                    }
                }
                8 => Event::Loaded,
                20 => Event::Seeking,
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

/// Draws the pictures of a player in memory, without a window or the graphics card. The player must have been made with
/// `vo=libmpv`, and has no file yet.
pub struct Drawing<'a> {
    context: NonNull<c_void>,
    mpv: &'a Mpv,
    /// Who is told that there is something to draw.
    _listener: Box<Thread>,
    /// Where it is drawn, with room to start where it has to.
    room: Vec<u8>,
}

impl<'a> Drawing<'a> {
    /// `thread`, which is parked, is woken up each time that there may be something to draw.
    pub fn new(mpv: &'a Mpv, thread: Thread) -> Result<Self, Error> {
        let mut context = ptr::null_mut();
        let api = c"sw";
        let mut how = [
            RawDraw {
                kind: DRAW_API,
                value: api.as_ptr().cast_mut().cast(),
            },
            RawDraw::END,
        ];
        // SAFETY: the player is valid, and the list ends as it has to. libmpv only reads it during the call.
        let result = unsafe {
            (mpv.functions.render_context_create)(&mut context, mpv.raw(), how.as_mut_ptr())
        };
        mpv.check(result, "render context")?;
        let context = NonNull::new(context).ok_or_else(|| internal("nothing to draw with"))?;
        let listener = Box::new(thread);
        let data = ptr::from_ref::<Thread>(&listener).cast_mut().cast();
        // SAFETY: the context is valid, and the thread lives until after it is freed.
        unsafe {
            (mpv.functions.render_context_set_update_callback)(
                context.as_ptr(),
                Some(unpark),
                data,
            );
        }
        Ok(Self {
            context,
            mpv,
            _listener: listener,
            room: Vec::new(),
        })
    }

    /// Whether there is a picture that has not been drawn. The player waits until it is.
    pub fn is_needed(&self) -> bool {
        // SAFETY: the context is valid.
        let news = unsafe { (self.mpv.functions.render_context_update)(self.context.as_ptr()) };
        news & NEW_PICTURE != 0
    }

    /// Draws the last picture, stretched to this size. [`Drawing::row`] gives it.
    pub fn draw(&mut self, size: Size) -> Result<(), Error> {
        check_image_size(size[0], size[1])?;
        let mut stride = Self::stride(size);
        self.room.resize(stride * size[1] as usize + ALIGNMENT, 0);
        let start = self.room.as_ptr().align_offset(ALIGNMENT);
        let mut sides = size.map(|side| side as c_int);
        let mut waits: c_int = 0;
        let place = self.room[start..].as_mut_ptr();
        let of = |kind, value| RawDraw { kind, value };
        let mut how = [
            of(DRAW_SIZE, sides.as_mut_ptr().cast()),
            of(DRAW_FORMAT, PIXELS.as_ptr().cast_mut().cast()),
            of(DRAW_STRIDE, (&raw mut stride).cast()),
            of(DRAW_POINTER, place.cast()),
            of(DRAW_WAITS, (&raw mut waits).cast()),
            RawDraw::END,
        ];
        // SAFETY: the context is valid, each value has the type of its kind, and the room has all the rows after `start`,
        // which is less than the alignment.
        let result = unsafe {
            (self.mpv.functions.render_context_render)(self.context.as_ptr(), how.as_mut_ptr())
        };
        self.mpv.check(result, "render")
    }

    /// A row of what was drawn with this size. The last byte of each pixel says nothing.
    pub fn row(&self, size: Size, number: usize) -> &[u8] {
        let start = self.room.as_ptr().align_offset(ALIGNMENT) + number * Self::stride(size);
        &self.room[start..start + size[0] as usize * PIXEL_BYTES]
    }

    fn stride(size: Size) -> usize {
        (size[0] as usize * PIXEL_BYTES).next_multiple_of(ALIGNMENT)
    }
}

impl Drop for Drawing<'_> {
    fn drop(&mut self) {
        // SAFETY: the context is valid, nobody uses it after this, and its player still lives.
        unsafe { (self.mpv.functions.render_context_free)(self.context.as_ptr()) };
    }
}

impl RawDraw {
    const END: Self = Self {
        kind: DRAW_END,
        value: ptr::null_mut(),
    };
}

/// Wakes up the thread that `data` points to. libmpv does not let this do anything else.
unsafe extern "C" fn unpark(data: *mut c_void) {
    // SAFETY: whoever gave it to libmpv keeps it until libmpv does not call this any more.
    unsafe { &*data.cast::<Thread>() }.unpark();
}

/// Copies the picture that `screenshot-raw` gives. Other commands give a map too, without any picture.
///
/// # Safety
///
/// `node` must be a map of libmpv.
unsafe fn shot(node: &RawNode) -> Option<Result<Shot, Error>> {
    let (mut size, mut stride) = ([0_i64; 2], 0);
    let (mut is_known, mut content) = (false, None);
    // SAFETY: it is what the caller says, and each value is read as its format says.
    unsafe {
        let map = &*node.value.map;
        for index in 0..usize::try_from(map.count).unwrap_or_default() {
            let value = &*map.values.add(index);
            let name = CStr::from_ptr(*map.names.add(index));
            match (name.to_bytes(), value.format) {
                (b"w", FORMAT_INT64) => size[0] = value.value.number,
                (b"h", FORMAT_INT64) => size[1] = value.value.number,
                (b"stride", FORMAT_INT64) => stride = value.value.number,
                (b"format", FORMAT_STRING) => is_known = CStr::from_ptr(value.value.text) == PIXELS,
                (b"data", FORMAT_BYTES) => {
                    let bytes = &*value.value.bytes;
                    content = Some(slice::from_raw_parts(bytes.data, bytes.length));
                }
                _ => {}
            }
        }
    }
    let content = content?;
    let size = size.map(|side| u32::try_from(side).unwrap_or_default());
    Some(packed(size, stride, content).and_then(|shot| {
        // The bytes of another format would be other colours.
        is_known
            .then_some(shot)
            .ok_or_else(|| internal("the picture has another format"))
    }))
}

/// The rows of a picture, one after another. Each one has `stride` bytes, and nothing can be seen through the picture.
fn packed(size: Size, stride: i64, content: &[u8]) -> Result<Shot, Error> {
    check_image_size(size[0], size[1])?;
    let row = size[0] as usize * PIXEL_BYTES;
    let stride = usize::try_from(stride).unwrap_or_default();
    let needed = stride.checked_mul(size[1] as usize - 1);
    let needed = needed.and_then(|length| length.checked_add(row));
    if stride < row || needed.is_none_or(|needed| content.len() < needed) {
        return Err(internal("the picture makes no sense"));
    }
    let mut bytes = Vec::new();
    bytes
        .try_reserve_exact(picture::byte_length(size))
        .map_err(|error| Error::new(ErrorKind::TooLarge, error))?;
    for content in content.chunks(stride).take(size[1] as usize) {
        bytes.extend_from_slice(&content[..row]);
    }
    for pixel in bytes.as_chunks_mut::<PIXEL_BYTES>().0 {
        pixel[3] = u8::MAX;
    }
    Ok(Shot { size, bytes })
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

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_picture_loses_the_space_between_its_rows() {
        let content: Vec<u8> = (0..22).collect();
        let shot = packed([2, 2], 12, &content[..20]).unwrap();
        assert_eq!(
            shot.bytes,
            [0, 1, 2, 255, 4, 5, 6, 255, 12, 13, 14, 255, 16, 17, 18, 255]
        );
        for (size, stride, length) in [
            ([2, 2], 12, 19),
            ([2, 2], 7, 22),
            ([2, 2], -12, 22),
            ([2, 2], i64::MAX, 22),
            ([0, 2], 12, 22),
        ] {
            assert!(packed(size, stride, &content[..length]).is_err());
        }
    }
}
