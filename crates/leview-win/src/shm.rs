//! Shared memory, for pixels: a worker writes them and the UI process copies them out.

use std::os::windows::io::{AsHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::{io, ptr, slice};

use leview_core::ipc::HandleValue;
use leview_core::picture::{self, PIXEL_BYTES, Size};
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
    /// The same, if it only has to see what another one wrote.
    pub(crate) const READ_ACCESS: u32 = FILE_MAP_READ.0;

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

    /// Memory with these bytes.
    pub fn of(bytes: &[u8]) -> io::Result<Self> {
        let section = Self::new(bytes.len())?;
        let view = View::new(section.handle.as_handle(), FILE_MAP_WRITE, bytes.len())?;
        // SAFETY: the view has that many bytes, and nobody else has it yet.
        unsafe { ptr::copy_nonoverlapping(bytes.as_ptr(), view.start(), bytes.len()) };
        drop(view);
        Ok(section)
    }

    /// Copies a picture of this size as it is. It is an error if there is no memory for it.
    pub fn copy(&self, size: Size) -> io::Result<Vec<u8>> {
        let length = picture::byte_length(size);
        let view = self.view(length)?;
        let mut bytes = Vec::new();
        bytes
            .try_reserve_exact(length)
            .map_err(|_| io::ErrorKind::OutOfMemory)?;
        // SAFETY: the view has that many bytes, and the vector has room for them. They do not overlap. If the worker
        // writes meanwhile, the bytes are other ones, and any byte is valid.
        unsafe {
            ptr::copy_nonoverlapping(view.start(), bytes.as_mut_ptr(), length);
            bytes.set_len(length);
        }
        Ok(bytes)
    }

    /// The same in other memory, which no worker has ever had, so that nobody changes it: this process sees it, and can lend
    /// it to a worker that only reads.
    pub fn keep(&self, size: Size) -> io::Result<(Self, Lent)> {
        let length = picture::byte_length(size);
        let from = self.view(length)?;
        let kept = Self::new(length)?;
        let to = View::new(kept.handle.as_handle(), FILE_MAP_WRITE, length)?;
        // SAFETY: both views have that many bytes, and they are of different sections. If the worker writes meanwhile in
        // the first one, the bytes are other ones, and any byte is valid.
        unsafe { ptr::copy_nonoverlapping(from.start(), to.start(), length) };
        drop(to);
        let view = kept.view(length)?;
        Ok((kept, Lent { view, length }))
    }

    fn view(&self, length: usize) -> io::Result<View> {
        if length > self.length {
            return Err(io::Error::new(
                io::ErrorKind::InvalidInput,
                "longer than the section",
            ));
        }
        View::new(self.handle.as_handle(), FILE_MAP_READ, length)
    }

    /// Copies a picture of this size with its edges repeated around it, one pixel wide. The result has two
    /// more pixels in each direction. A worker could go on writing in the section, so nothing reads it directly.
    pub fn copy_bordered(&self, size: Size) -> io::Result<Vec<u8>> {
        let view = self.view(picture::byte_length(size))?;
        let row = size[0] as usize * PIXEL_BYTES;
        let whole_row = row + 2 * PIXEL_BYTES;
        let mut bytes = Vec::with_capacity(picture::byte_length(size.map(|side| side + 2)));
        for number in 0..size[1] as usize {
            let start = bytes.len();
            // In the place of the pixel at the left, which is known after the row.
            bytes.extend_from_slice(&[0; PIXEL_BYTES]);
            bytes.reserve(row);
            // SAFETY: the view has all the rows, and the vector has just reserved one more. They do not
            // overlap. If the worker writes meanwhile, the bytes are other ones, and any byte is valid.
            unsafe {
                let source = view.start().add(number * row);
                ptr::copy_nonoverlapping(source, bytes.as_mut_ptr().add(bytes.len()), row);
                bytes.set_len(bytes.len() + row);
            }
            let first = start + PIXEL_BYTES;
            bytes.copy_within(first..first + PIXEL_BYTES, start);
            bytes.extend_from_within(start + row..start + row + PIXEL_BYTES);
            if number == 0 {
                bytes.extend_from_within(start..);
            }
        }
        bytes.extend_from_within(bytes.len() - whole_row..);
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

/// A picture that is only read: in a worker the one that it was lent, and in the UI process its own.
pub struct Lent {
    view: View,
    length: usize,
}

impl Lent {
    /// Fails if the section has less than `length` bytes.
    pub fn receive(section: HandleValue, length: usize) -> io::Result<Self> {
        let section = receive(section)?;
        let view = View::new(section.as_handle(), FILE_MAP_READ, length)?;
        Ok(Self { view, length })
    }

    pub fn bytes(&self) -> &[u8] {
        // SAFETY: the view has `length` bytes and lives as long as the slice. Whoever wrote them has finished: the UI
        // process lends a picture only after the answer of the worker that drew it, and one that it keeps was written
        // before this value existed.
        unsafe { slice::from_raw_parts(self.view.start(), self.length) }
    }
}

impl AsRef<[u8]> for Lent {
    fn as_ref(&self) -> &[u8] {
        self.bytes()
    }
}

/// A section seen as memory of this process.
struct View(MEMORY_MAPPED_VIEW_ADDRESS);

// SAFETY: the memory belongs to the process, and any of its threads can use it and return it.
unsafe impl Send for View {}
// SAFETY: the view itself only gives its address. Each owner of one says who can write there.
unsafe impl Sync for View {}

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
        let copy = section.copy_bordered([50, 50]).unwrap();
        // The corners, which are repeated.
        assert_eq!((copy[0], copy[5_000], copy[copy.len() - 1]), (3, 0, 7));
        let plain = section.copy([50, 50]).unwrap();
        assert_eq!((plain.len(), plain[0], plain[9_999]), (10_000, 3, 7));
        assert!(section.copy([50, 51]).is_err() && section.copy([0, 1]).is_err());
    }

    #[test]
    fn a_lent_picture_is_what_was_written() {
        let section = Section::new(8).unwrap();
        let mut canvas = Canvas::receive(lend(&section), 8).unwrap();
        canvas.bytes().copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let lent = Lent::receive(lend(&section), 8).unwrap();
        drop((canvas, section));
        assert_eq!(lent.bytes(), [1, 2, 3, 4, 5, 6, 7, 8]);
    }

    #[test]
    fn a_picture_that_is_kept_is_out_of_reach_of_who_wrote_it() {
        let section = Section::new(8).unwrap();
        let mut canvas = Canvas::receive(lend(&section), 8).unwrap();
        canvas.bytes().copy_from_slice(&[1, 2, 3, 4, 5, 6, 7, 8]);
        let (kept, view) = section.keep([2, 1]).unwrap();
        canvas.bytes().fill(9);
        assert_eq!(view.bytes(), [1, 2, 3, 4, 5, 6, 7, 8]);
        assert_eq!(kept.copy([2, 1]).unwrap(), view.as_ref());
        // It stays while someone sees it.
        drop((section, canvas, kept));
        assert_eq!(view.bytes()[7], 8);
        assert!(Section::new(8).unwrap().keep([3, 1]).is_err());
    }

    #[test]
    fn a_picture_is_copied_with_its_edges_repeated_around_it() {
        let section = Section::new(24).unwrap();
        let mut canvas = Canvas::receive(lend(&section), 24).unwrap();
        let pixel = |value: u8| [value, value, value, 255];
        canvas
            .bytes()
            .copy_from_slice(&[1, 2, 3, 4, 5, 6].map(pixel).concat());
        let copy = section.copy_bordered([3, 2]).unwrap();
        let expected = [
            [1, 1, 2, 3, 3],
            [1, 1, 2, 3, 3],
            [4, 4, 5, 6, 6],
            [4, 4, 5, 6, 6],
        ];
        assert_eq!(
            copy,
            expected
                .concat()
                .into_iter()
                .flat_map(pixel)
                .collect::<Vec<_>>()
        );
        let one = section.copy_bordered([1, 1]).unwrap();
        assert_eq!(one, pixel(1).repeat(9));
        assert!(section.copy_bordered([3, 3]).is_err());
        assert!(section.copy_bordered([0, 2]).is_err());
    }

    #[test]
    fn nothing_beyond_the_section_can_be_reached() {
        let section = Section::new(4096).unwrap();
        assert!(section.copy_bordered([32, 32]).is_ok());
        assert!(section.copy_bordered([32, 33]).is_err());
        assert!(Canvas::receive(lend(&section), 4097).is_err());
        assert!(Lent::receive(lend(&section), 4097).is_err());
        assert!(Canvas::receive(section.handle.as_raw_handle() as u64 + 0xFFF0, 1).is_err());
    }
}
