//! Shared memory, for pixels: a worker writes them and the UI process copies them out.

use std::os::windows::io::{AsHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::{io, ptr, slice};

use leview_core::ipc::HandleValue;
use windows::Win32::Foundation::INVALID_HANDLE_VALUE;
use windows::Win32::System::Memory::{
    CreateFileMappingW, FILE_MAP, FILE_MAP_READ, FILE_MAP_WRITE, MEMORY_MAPPED_VIEW_ADDRESS,
    MapViewOfFile, PAGE_READWRITE, UnmapViewOfFile,
};

use crate::process::receive;
use crate::raw;

/// Memory that this process creates and lends to a worker.
pub struct Section {
    handle: OwnedHandle,
    length: usize,
}

impl Section {
    /// What a worker may do with it.
    pub(crate) const WRITE_ACCESS: u32 = FILE_MAP_READ.0 | FILE_MAP_WRITE.0;

    /// Reserves `length` bytes, all zero.
    pub fn new(length: usize) -> io::Result<Self> {
        // SAFETY: a new handle that nobody else owns. It has no name, so no other program can open it.
        let handle = unsafe {
            OwnedHandle::from_raw_handle(
                CreateFileMappingW(
                    INVALID_HANDLE_VALUE,
                    None,
                    PAGE_READWRITE,
                    (length as u64 >> 32) as u32,
                    length as u32,
                    None,
                )?
                .0,
            )
        };
        Ok(Self { handle, length })
    }

    /// Copies the first `length` bytes. A worker could go on writing in the section, so nothing reads it
    /// directly.
    pub fn copy(&self, length: usize) -> io::Result<Vec<u8>> {
        if length > self.length {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "longer than the section",
            ));
        }
        let view = View::new(self.handle.as_handle(), FILE_MAP_READ, length)?;
        let mut bytes = Vec::with_capacity(length);
        // SAFETY: the view and the vector have `length` bytes each and do not overlap. If the worker
        // writes meanwhile, the bytes are other ones, and any byte is valid.
        unsafe {
            ptr::copy_nonoverlapping(view.start(), bytes.as_mut_ptr(), length);
            bytes.set_len(length);
        }
        Ok(bytes)
    }
}

impl AsHandle for Section {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.handle.as_handle()
    }
}

/// In a worker, the memory that a request brings.
pub struct Canvas {
    view: View,
    length: usize,
}

impl Canvas {
    /// Fails if the section has less than `length` bytes.
    pub fn receive(section: HandleValue, length: usize) -> io::Result<Self> {
        let section = receive(section)?;
        let view = View::new(section.as_handle(), FILE_MAP_WRITE, length)?;
        Ok(Self { view, length })
    }

    pub fn bytes(&mut self) -> &mut [u8] {
        // SAFETY: the view has `length` bytes, only this value uses it in this process, and the other one
        // does not touch it until it gets the reply.
        unsafe { slice::from_raw_parts_mut(self.view.start(), self.length) }
    }
}

/// A section seen as memory of this process.
struct View(MEMORY_MAPPED_VIEW_ADDRESS);

impl View {
    fn new(section: BorrowedHandle, access: FILE_MAP, length: usize) -> io::Result<Self> {
        if length == 0 {
            // For Windows it would mean the whole section.
            return Err(io::Error::new(io::ErrorKind::InvalidInput, "an empty view"));
        }
        // SAFETY: Windows checks the access and that the section is as long as the view.
        let address = unsafe { MapViewOfFile(raw(section), access, 0, 0, length) };
        if address.Value.is_null() {
            return Err(io::Error::last_os_error());
        }
        Ok(Self(address))
    }

    fn start(&self) -> *mut u8 {
        self.0.Value.cast()
    }
}

impl Drop for View {
    fn drop(&mut self) {
        // SAFETY: the address is that of `new`, and nothing keeps references to it.
        let _ = unsafe { UnmapViewOfFile(self.0) };
    }
}

#[cfg(test)]
mod tests {
    use std::os::windows::io::{AsRawHandle, IntoRawHandle};

    use super::*;

    /// What a worker gets: another handle of the same section.
    fn lend(section: &Section) -> HandleValue {
        let handle = section.handle.try_clone().unwrap().into_raw_handle();
        handle as HandleValue
    }

    #[test]
    fn what_is_written_on_one_side_is_copied_on_the_other() {
        let section = Section::new(10_000).unwrap();
        let mut canvas = Canvas::receive(lend(&section), 10_000).unwrap();
        canvas.bytes()[9_999] = 7;
        canvas.bytes()[0] = 3;
        let copy = section.copy(10_000).unwrap();
        assert_eq!((copy[0], copy[5_000], copy[9_999]), (3, 0, 7));
        assert_eq!(section.copy(1).unwrap(), [3]);
    }

    #[test]
    fn nothing_beyond_the_section_can_be_reached() {
        let section = Section::new(4096).unwrap();
        assert!(section.copy(4097).is_err());
        assert!(section.copy(0).is_err());
        assert!(Canvas::receive(lend(&section), 4097).is_err());
        assert!(Canvas::receive(section.handle.as_raw_handle() as u64 + 0xFFF0, 1).is_err());
    }
}
