//! Puts files and pictures in the clipboard of Windows, for any program to paste them.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::time::Duration;
use std::{io, mem, ptr, thread};

use leview_core::picture::{self, PIXEL_BYTES, Size};
use windows::Win32::Foundation::{ERROR_BUSY, ERROR_NOT_ENOUGH_MEMORY, HANDLE, HGLOBAL, HWND};
use windows::Win32::Graphics::Gdi::{BI_RGB, BITMAPINFOHEADER};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EmptyClipboard, OpenClipboard, RegisterClipboardFormatW, SetClipboardData,
};
use windows::Win32::System::Memory::{GMEM_MOVEABLE, GlobalAlloc, GlobalLock, GlobalUnlock};
use windows::Win32::System::Ole::{CF_DIB, CF_HDROP, DROPEFFECT_COPY};
use windows::Win32::UI::Shell::{CFSTR_PREFERREDDROPEFFECT, DROPFILES};
use windows::Win32::UI::WindowsAndMessaging::{
    CreateWindowExW, DestroyWindow, HWND_MESSAGE, WINDOW_EX_STYLE, WINDOW_STYLE,
};
use windows::core::{Owned, w};

/// How many times it tries while another program has the clipboard, and how long it waits after each one.
const TRIES: u32 = 20;
const WAIT: Duration = Duration::from_millis(50);

/// Bytes of a pixel of a bitmap, and to what its rows are made even.
const DIB_PIXEL: usize = 3;
const DIB_ROW: usize = 4;

/// A picture for programs that do not take files.
pub struct Picture {
    pub size: Size,
    /// Red, green, blue and alpha, by rows from the top, without space between them.
    pub rgba: Vec<u8>,
    /// The same picture as a file.
    pub png: Vec<u8>,
}

/// Replaces what the clipboard has with a file and, if there is one, its picture. Never call it from the UI thread. An
/// error [`io::ErrorKind::ResourceBusy`] says that another program does not let go of the clipboard.
pub fn copy(path: PathBuf, picture: Option<Picture>) -> io::Result<()> {
    let thread = thread::Builder::new()
        .name("clipboard".to_owned())
        .spawn(move || {
            // Everything is ready before the clipboard is empty. The first one is what most programs prefer.
            let mut contents = Vec::new();
            if let Some(Picture { size, rgba, png }) = picture {
                contents.push((registered(Registered::Png)?, Memory::copied(&png)?));
                drop(png);
                let mut bitmap = Memory::new(dib_length(size))?;
                bitmap.fill(|bytes| write_dib(size, &rgba, bytes))?;
                contents.push((CF_DIB.0.into(), bitmap));
            }
            contents.push((CF_HDROP.0.into(), Memory::copied(&file_list(&path))?));
            // Without this, some programs would ask whether to move it.
            let effect = Memory::copied(&DROPEFFECT_COPY.0.to_le_bytes())?;
            contents.push((registered(Registered::Effect)?, effect));
            replace(contents)
        })?;
    thread
        .join()
        .unwrap_or_else(|_| Err(io::Error::other("the thread has ended")))
}

/// Formats that have a name instead of a number.
enum Registered {
    Png,
    Effect,
}

fn registered(format: Registered) -> io::Result<u32> {
    let name = match format {
        Registered::Png => w!("PNG"),
        Registered::Effect => CFSTR_PREFERREDDROPEFFECT,
    };
    // SAFETY: the name ends with a zero and lives for ever.
    let number = unsafe { RegisterClipboardFormatW(name) };
    if number == 0 {
        return Err(io::Error::last_os_error());
    }
    Ok(number)
}

fn replace(contents: Vec<(u32, Memory)>) -> io::Result<()> {
    let owner = Owner::new()?;
    let _open = Open::new(&owner)?;
    // SAFETY: this thread has the clipboard open. What it takes is its own from then on, and the rest is freed.
    unsafe {
        EmptyClipboard()?;
        for (format, memory) in contents {
            SetClipboardData(format, Some(HANDLE(memory.0.0)))?;
            mem::forget(memory.0);
        }
    }
    Ok(())
}

/// A window that nobody sees. The clipboard needs one that has emptied it, and it does not have to go on after that.
struct Owner(HWND);

impl Owner {
    fn new() -> io::Result<Self> {
        // SAFETY: the class is one of Windows, and the names live for ever.
        let window = unsafe {
            CreateWindowExW(
                WINDOW_EX_STYLE::default(),
                w!("STATIC"),
                w!(""),
                WINDOW_STYLE::default(),
                0,
                0,
                0,
                0,
                Some(HWND_MESSAGE),
                None,
                None,
                None,
            )?
        };
        Ok(Self(window))
    }
}

impl Drop for Owner {
    fn drop(&mut self) {
        // SAFETY: this thread made it.
        let _ = unsafe { DestroyWindow(self.0) };
    }
}

/// The clipboard, which no other program can use until this goes away.
struct Open;

impl Open {
    fn new(owner: &Owner) -> io::Result<Self> {
        for _ in 0..TRIES {
            // SAFETY: the window is of this thread.
            if unsafe { OpenClipboard(Some(owner.0)) }.is_ok() {
                return Ok(Self);
            }
            thread::sleep(WAIT);
        }
        Err(io::Error::from_raw_os_error(ERROR_BUSY.0.cast_signed()))
    }
}

impl Drop for Open {
    fn drop(&mut self) {
        // SAFETY: this thread opened it.
        let _ = unsafe { CloseClipboard() };
    }
}

/// Memory of the kind that the clipboard takes.
struct Memory(Owned<HGLOBAL>, usize);

impl Memory {
    fn new(length: usize) -> io::Result<Self> {
        // SAFETY: it is new memory that nobody else frees.
        let memory = unsafe { GlobalAlloc(GMEM_MOVEABLE, length) }
            .map_err(|_| io::Error::from_raw_os_error(ERROR_NOT_ENOUGH_MEMORY.0.cast_signed()))?;
        // SAFETY: the same.
        Ok(Self(unsafe { Owned::new(memory) }, length))
    }

    fn copied(bytes: &[u8]) -> io::Result<Self> {
        let mut memory = Self::new(bytes.len())?;
        memory.fill(|whole| whole.copy_from_slice(bytes))?;
        Ok(memory)
    }

    fn fill(&mut self, write: impl FnOnce(&mut [u8])) -> io::Result<()> {
        // SAFETY: the memory has that many bytes, which are all given a value before anybody sees them, and only this
        // function uses them until it returns.
        unsafe {
            let start = GlobalLock(*self.0);
            if start.is_null() {
                return Err(io::Error::last_os_error());
            }
            ptr::write_bytes(start, 0, self.1);
            write(std::slice::from_raw_parts_mut(start.cast(), self.1));
            // It is an error only if it was not locked.
            let _ = GlobalUnlock(*self.0);
        }
        Ok(())
    }
}

/// Files, as File Explorer copies them.
fn file_list(path: &Path) -> Vec<u8> {
    let header = DROPFILES {
        pFiles: mem::size_of::<DROPFILES>() as u32,
        fWide: true.into(),
        ..Default::default()
    };
    let mut list = bytes_of(&header).to_vec();
    // One zero ends the path, and another one the list.
    let path = path.as_os_str().encode_wide().chain([0, 0]);
    list.extend(path.flat_map(u16::to_le_bytes));
    list
}

fn bytes_of<T: Copy>(value: &T) -> &[u8] {
    // SAFETY: only for the structures of Windows of this file, which have no space between their fields.
    unsafe { std::slice::from_raw_parts(ptr::from_ref(value).cast(), mem::size_of::<T>()) }
}

fn dib_row(width: u32) -> usize {
    (width as usize * DIB_PIXEL).next_multiple_of(DIB_ROW)
}

fn dib_length([width, height]: Size) -> usize {
    mem::size_of::<BITMAPINFOHEADER>() + dib_row(width) * height as usize
}

/// Writes a bitmap, in the only way that every program understands: without transparency, whose place is white, and from
/// the last row to the first one. `out` has [`dib_length`] bytes, all zero.
fn write_dib(size: Size, rgba: &[u8], out: &mut [u8]) {
    let [width, height] = size;
    let header = BITMAPINFOHEADER {
        biSize: mem::size_of::<BITMAPINFOHEADER>() as u32,
        biWidth: width.cast_signed(),
        biHeight: height.cast_signed(),
        biPlanes: 1,
        biBitCount: 8 * DIB_PIXEL as u16,
        biCompression: BI_RGB.0,
        biSizeImage: u32::try_from(dib_row(width) * height as usize).unwrap_or(0),
        ..Default::default()
    };
    let (start, rows) = out.split_at_mut(mem::size_of::<BITMAPINFOHEADER>());
    start.copy_from_slice(bytes_of(&header));
    let pixels = rgba.chunks_exact(picture::byte_length([width, 1]));
    for (row, pixels) in rows.chunks_exact_mut(dib_row(width)).rev().zip(pixels) {
        let pixels = pixels.as_chunks::<PIXEL_BYTES>().0;
        for (out, [red, green, blue, alpha]) in
            row.as_chunks_mut::<DIB_PIXEL>().0.iter_mut().zip(pixels)
        {
            let over_white = |colour: u8| {
                let (colour, alpha) = (u32::from(colour), u32::from(*alpha));
                ((colour * alpha + 255 * (255 - alpha) + 127) / 255) as u8
            };
            *out = [*blue, *green, *red].map(over_white);
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_bitmap_goes_from_its_last_row_with_white_behind() {
        let pixels = [
            [10, 20, 30, 255],
            [255, 0, 0, 0],
            [0, 0, 0, 128],
            [40, 50, 60, 255],
        ];
        let mut out = vec![0; dib_length([2, 2])];
        write_dib([2, 2], &pixels.concat(), &mut out);
        let (header, rows) = out.split_at(40);
        // Its size, width, height, planes and bits.
        assert_eq!(
            header[..16],
            [40, 0, 0, 0, 2, 0, 0, 0, 2, 0, 0, 0, 1, 0, 24, 0]
        );
        assert_eq!(header[20], 16);
        assert_eq!(
            rows,
            [
                127, 127, 127, 60, 50, 40, 0,
                0, // The last row, with its two bytes to be even.
                30, 20, 10, 255, 255, 255, 0, 0,
            ]
        );
        assert_eq!(dib_length([4, 1]), 52);
    }

    #[test]
    fn a_file_is_a_list_of_one() {
        let list = file_list(Path::new(r"C:\ñ.png"));
        let (header, path) = list.split_at(20);
        assert_eq!(header[..4], [20, 0, 0, 0]);
        assert_eq!(header[16..], [1, 0, 0, 0]);
        let path: Vec<_> = path
            .chunks(2)
            .map(|unit| u16::from_le_bytes([unit[0], unit[1]]))
            .collect();
        assert_eq!(String::from_utf16(&path).unwrap(), "C:\\ñ.png\0\0");
    }
}
