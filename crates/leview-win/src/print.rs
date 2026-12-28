//! Printers of Windows (FR-19). It is only for the print worker: the driver of a printer, which is a program of its maker,
//! works in the process that calls it. There it can take as long as it wants, or fail, and the windows of Leview go on.

mod owner;
mod spooler;

pub use owner::{Need, Owner, asking, close, is_of_others};

use std::io;
use std::mem::{offset_of, size_of};
use std::path::Path;

use leview_core::picture::{self, PIXEL_BYTES, Size};
use leview_core::print::{Details, Options, Page, Printer, Reason, Trouble};
use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_CANCELLED, ERROR_DIRECTORY, ERROR_DISK_FULL, ERROR_HANDLE_DISK_FULL,
    ERROR_INVALID_PRINTER_NAME, ERROR_INVALID_PRINTER_STATE, ERROR_NOT_ENOUGH_MEMORY,
    ERROR_OUTOFMEMORY, ERROR_PATH_NOT_FOUND, ERROR_PRINT_CANCELLED, ERROR_PRINTER_DELETED,
    ERROR_PRINTER_NOT_FOUND, WIN32_ERROR,
};
use windows::Win32::Graphics::Gdi::{
    BI_RGB, BITMAPINFO, BITMAPINFOHEADER, COLORONCOLOR, CreateDCW, CreateICW, DEVMODEW,
    DIB_RGB_COLORS, DM_COPIES, DM_ORIENTATION, DeleteDC, GetDeviceCaps, HDC, HORZRES, LOGPIXELSX,
    LOGPIXELSY, PHYSICALHEIGHT, PHYSICALOFFSETX, PHYSICALOFFSETY, PHYSICALWIDTH, SRCCOPY,
    SetStretchBltMode, StretchDIBits, VERTRES,
};
use windows::Win32::Storage::Xps::{AbortDoc, DOCINFOW, EndDoc, EndPage, StartDocW, StartPage};
use windows::core::{PCWSTR, w};

use self::spooler::Spooler;
use crate::wide;

/// `DMORIENT_PORTRAIT` and `DMORIENT_LANDSCAPE` of `wingdi.h`.
const ORIENTATIONS: [i16; 2] = [1, 2];
/// `RPC_S_SERVER_UNAVAILABLE` of `winerror.h`.
const NO_SERVICE: WIN32_ERROR = WIN32_ERROR(1722);
/// What GDI says when it could not draw.
const NOT_DRAWN: i32 = 0;

/// What an error of this module means for the user.
pub fn reason_of(error: &io::Error) -> Reason {
    let Some(code) = error.raw_os_error() else {
        return match error.kind() {
            io::ErrorKind::OutOfMemory => Reason::NoRoom,
            _ => Reason::Other,
        };
    };
    // Some come as the number of COM for the same.
    let code = WIN32_ERROR(if code < 0 {
        code as u32 & 0xFFFF
    } else {
        code as u32
    });
    match code {
        ERROR_CANCELLED | ERROR_PRINT_CANCELLED => Reason::Cancelled,
        ERROR_INVALID_PRINTER_NAME
        | ERROR_PRINTER_DELETED
        | ERROR_PRINTER_NOT_FOUND
        | ERROR_INVALID_PRINTER_STATE => Reason::Gone,
        ERROR_ACCESS_DENIED => Reason::NoPermission,
        ERROR_PATH_NOT_FOUND | ERROR_DIRECTORY => Reason::NoFolder,
        NO_SERVICE => Reason::NoService,
        ERROR_DISK_FULL | ERROR_HANDLE_DISK_FULL | ERROR_NOT_ENOUGH_MEMORY | ERROR_OUTOFMEMORY => {
            Reason::NoRoom
        }
        _ => Reason::Other,
    }
}

/// Nobody wants it any more.
pub fn cancelled() -> io::Error {
    io::Error::from_raw_os_error(ERROR_CANCELLED.0 as i32)
}

/// The printers of the user, in the order of their names. The empty list is not an error.
pub fn list() -> io::Result<Vec<Printer>> {
    let spooler = Spooler::load()?;
    let default = spooler.default();
    let mut printers: Vec<_> = spooler
        .names()?
        .into_iter()
        .map(|name| Printer {
            is_default: default.as_ref() == Some(&name),
            name,
        })
        .collect();
    printers.sort_by_key(|printer| printer.name.to_lowercase());
    Ok(printers)
}

/// Asks a printer about its paper and how it is.
pub fn describe(name: &str) -> io::Result<Details> {
    let spooler = Spooler::load()?;
    let printer = spooler.open(name)?;
    let page = |is_landscape| {
        let settings = Settings::of(&spooler, &printer, name, is_landscape)?;
        let device = Device::information(name, &settings)?;
        device.page()
    };
    Ok(Details {
        pages: [page(false)?, page(true)?],
        // Some do not say it, and that is no reason not to print.
        trouble: spooler.trouble(&printer).unwrap_or_default(),
    })
}

/// Whether a job is still in the queue of its printer, and it is the same one: Windows gives a number again after a while, and
/// nobody else's job is ours.
pub fn is_queued(printer: &str, number: u32, title: &str) -> io::Result<bool> {
    let spooler = Spooler::load()?;
    is_same(&spooler, &spooler.open(printer)?, (printer, number, title))
}

fn is_same(
    spooler: &Spooler,
    handle: &spooler::Handle,
    (printer, number, title): (&str, u32, &str),
) -> io::Result<bool> {
    let job = spooler.job(handle, number)?;
    Ok(job.is_some_and(|[of, document]| of == printer && document == title))
}

/// The jobs that are in the queue of a printer, with their numbers and titles, for the tests.
pub fn documents(printer: &str) -> io::Result<Vec<(u32, String)>> {
    let spooler = Spooler::load()?;
    spooler.jobs(&spooler.open(printer)?)
}

/// Takes out of the queue a job whose process ended without saying that it stops. It says whether it was there. One that is
/// not the same in its number, its printer and its title is not touched.
pub fn forget(printer: &str, number: u32, title: &str) -> io::Result<bool> {
    let spooler = Spooler::load()?;
    let handle = spooler.open(printer)?;
    if !is_same(&spooler, &handle, (printer, number, title))? {
        return Ok(false);
    }
    spooler.delete_job(&handle, number)?;
    Ok(true)
}

/// How a printer has to print: a `DEVMODEW`, with what its driver keeps after it.
struct Settings(Vec<u64>);

impl Settings {
    /// What the user has chosen in Windows, with this orientation.
    fn of(
        spooler: &Spooler,
        printer: &spooler::Handle,
        name: &str,
        is_landscape: bool,
    ) -> io::Result<Self> {
        let mut settings = Self(spooler.settings(printer, name, None)?);
        let mode = settings.mode();
        mode.dmFields |= DM_ORIENTATION;
        mode.Anonymous1.Anonymous1.dmOrientation = ORIENTATIONS[usize::from(is_landscape)];
        // The driver changes the rest that depends on it.
        Ok(Self(spooler.settings(printer, name, Some(&settings.0))?))
    }

    fn mode(&mut self) -> &mut DEVMODEW {
        // SAFETY: `Spooler::settings` gives no fewer bytes than those of a DEVMODEW, aligned to 8. All of them are plain
        // numbers.
        unsafe { &mut *self.0.as_mut_ptr().cast() }
    }

    fn pointer(&self) -> *const DEVMODEW {
        self.0.as_ptr().cast()
    }
}

/// A printer to which something is drawn, or that is only asked.
struct Device(HDC);

impl Drop for Device {
    fn drop(&mut self) {
        // SAFETY: it is ours, and nobody uses it after this.
        unsafe {
            let _ = DeleteDC(self.0);
        }
    }
}

impl Device {
    fn new(name: &str, settings: &Settings) -> io::Result<Self> {
        let name = wide(name);
        // SAFETY: the name ends with a zero, and both it and the settings live until the call returns.
        let device = unsafe {
            CreateDCW(
                w!("WINSPOOL"),
                PCWSTR(name.as_ptr()),
                None,
                Some(settings.pointer()),
            )
        };
        Self::made(device)
    }

    /// Only to ask, which is faster.
    fn information(name: &str, settings: &Settings) -> io::Result<Self> {
        let name = wide(name);
        // SAFETY: as in `new`.
        let device = unsafe {
            CreateICW(
                w!("WINSPOOL"),
                PCWSTR(name.as_ptr()),
                None,
                Some(settings.pointer()),
            )
        };
        Self::made(device)
    }

    fn made(device: HDC) -> io::Result<Self> {
        if device.is_invalid() {
            return Err(last_error());
        }
        Ok(Self(device))
    }

    fn page(&self) -> io::Result<Page> {
        // SAFETY: the device is open.
        let ask = |what| unsafe { GetDeviceCaps(Some(self.0), what) }.max(0) as u32;
        let page = Page {
            paper: [ask(PHYSICALWIDTH), ask(PHYSICALHEIGHT)],
            printable: [
                ask(PHYSICALOFFSETX),
                ask(PHYSICALOFFSETY),
                ask(HORZRES),
                ask(VERTRES),
            ],
            density: [ask(LOGPIXELSX), ask(LOGPIXELSY)],
        };
        let [_, _, width, height] = page.printable;
        if page.paper.contains(&0) || page.density.contains(&0) || width == 0 || height == 0 {
            return Err(io::Error::other("the printer has no paper size"));
        }
        Ok(page)
    }
}

/// Pixels of blue, green, red and alpha, without space between rows, over white paper.
pub struct Band<'a> {
    pub bytes: &'a [u8],
    pub size: Size,
    /// Where the first one goes, from the corner of the paper and not of what the printer reaches.
    pub at: [i32; 2],
    /// How many dots each one takes, across and down.
    pub dots: u32,
}

/// Something that is being printed. If it goes away before [`Job::finish`], nothing of it is printed.
pub struct Job {
    device: Device,
    page: Page,
    /// How many times each sheet has to be drawn, because the printer cannot repeat it itself.
    repeats: u16,
    is_open: bool,
    /// That of Windows, in the queue of the printer.
    number: u32,
    /// The rows of the last band, as the printer wants them.
    rows: Vec<u8>,
}

impl Drop for Job {
    fn drop(&mut self) {
        if self.is_open {
            // SAFETY: the document has begun and has not ended.
            unsafe {
                AbortDoc(self.device.0);
            }
        }
    }
}

impl Job {
    /// Begins a document. `title` is what Windows calls it while it waits. Without `output`, it goes where the printer says,
    /// and one that prints to a file asks the user for its name here.
    ///
    /// `goes_on` is asked just before, and hears whether Windows is about to ask for the name of a file. Windows gives that
    /// window to the one that is in front then, whose ever it is, and disables it: see [`Owner`]. If it says no, the printer
    /// never knows of the job, and the reason is [`Reason::Cancelled`].
    pub fn start(
        printer: &str,
        options: Options,
        title: &str,
        output: Option<&Path>,
        goes_on: &dyn Fn(bool) -> bool,
    ) -> io::Result<Self> {
        let spooler = Spooler::load()?;
        let handle = spooler.open(printer)?;
        let mut settings = Settings::of(&spooler, &handle, printer, options.is_landscape)?;
        let copies = options.copies.max(1);
        let can_repeat = spooler.most_copies(printer, settings.pointer()) >= copies.into();
        if can_repeat {
            let mode = settings.mode();
            mode.dmFields |= DM_COPIES;
            mode.Anonymous1.Anonymous1.dmCopies = copies as i16;
        }
        let device = Device::new(printer, &settings)?;
        let page = device.page()?;
        let (title, output) = (wide(title), output.map(wide));
        let document = DOCINFOW {
            cbSize: size_of::<DOCINFOW>() as i32,
            lpszDocName: PCWSTR(title.as_ptr()),
            lpszOutput: output
                .as_ref()
                .map_or(PCWSTR::null(), |output| PCWSTR(output.as_ptr())),
            ..Default::default()
        };
        // Until here nobody has been asked anything.
        let asks = output.is_none() && spooler.asks(&handle)?;
        if !goes_on(asks) {
            return Err(cancelled());
        }
        // SAFETY: the texts end with a zero and live until the call returns.
        let number = check(unsafe { StartDocW(device.0, &document) })?;
        Ok(Self {
            device,
            page,
            repeats: if can_repeat { 1 } else { copies },
            is_open: true,
            number,
            rows: Vec::new(),
        })
    }

    pub fn page(&self) -> &Page {
        &self.page
    }

    /// The one with which Windows knows it, for [`forget`].
    pub fn number(&self) -> u32 {
        self.number
    }

    /// How many times the sheet has to be drawn.
    pub fn repeats(&self) -> u16 {
        self.repeats
    }

    pub fn start_page(&mut self) -> io::Result<()> {
        // SAFETY: the document has begun.
        check(unsafe { StartPage(self.device.0) }).map(drop)?;
        // SAFETY: the device is open. Each dot is repeated, and none is mixed with others.
        unsafe {
            SetStretchBltMode(self.device.0, COLORONCOLOR);
        }
        Ok(())
    }

    pub fn draw(&mut self, band: &Band) -> io::Result<()> {
        let Band {
            bytes,
            size,
            at,
            dots,
        } = *band;
        if bytes.is_empty() || bytes.len() != picture::byte_length(size) {
            return Err(io::Error::from(io::ErrorKind::InvalidInput));
        }
        self.pack(bytes, size)?;
        let [width, height] = size.map(|side| side as i32);
        let info = BITMAPINFO {
            bmiHeader: BITMAPINFOHEADER {
                biSize: size_of::<BITMAPINFOHEADER>() as u32,
                biWidth: width,
                // The first row is the highest one.
                biHeight: -height,
                biPlanes: 1,
                biBitCount: 24,
                biCompression: BI_RGB.0,
                ..Default::default()
            },
            ..Default::default()
        };
        // GDI counts from the corner of what the printer reaches.
        let [left, top, ..] = self.page.printable.map(|side| side as i32);
        let dots = dots as i32;
        // SAFETY: `rows` has all the pixels that the header says, and both live until the call returns.
        let drawn = unsafe {
            StretchDIBits(
                self.device.0,
                at[0] - left,
                at[1] - top,
                width * dots,
                height * dots,
                0,
                0,
                width,
                height,
                Some(self.rows.as_ptr().cast()),
                &info,
                DIB_RGB_COLORS,
                SRCCOPY,
            )
        };
        if drawn == NOT_DRAWN {
            return Err(last_error());
        }
        Ok(())
    }

    /// Blue, green and red over white, in rows of a whole number of four bytes. Not every driver understands the fourth one.
    fn pack(&mut self, bytes: &[u8], [width, height]: Size) -> io::Result<()> {
        let row = (width as usize * 3).next_multiple_of(4);
        let length = row * height as usize;
        self.rows.clear();
        self.rows
            .try_reserve(length)
            .map_err(|_| io::ErrorKind::OutOfMemory)?;
        self.rows.resize(length, 0);
        let from = bytes.chunks_exact(width as usize * PIXEL_BYTES);
        for (to, from) in self.rows.chunks_exact_mut(row).zip(from) {
            let to = to.as_chunks_mut::<3>().0;
            for (to, pixel) in to.iter_mut().zip(from.as_chunks::<PIXEL_BYTES>().0) {
                let alpha = u32::from(pixel[3]);
                *to = [0, 1, 2].map(|channel| {
                    let colour = u32::from(pixel[channel]) * alpha + 255 * (255 - alpha);
                    ((colour + 127) / 255) as u8
                });
            }
        }
        Ok(())
    }

    pub fn end_page(&mut self) -> io::Result<()> {
        // SAFETY: the page has begun.
        check(unsafe { EndPage(self.device.0) }).map(drop)
    }

    /// Gives it to the printer. After this, Windows takes care of it, and the job can go away.
    pub fn finish(&mut self) -> io::Result<()> {
        // SAFETY: the document has begun, and its pages have ended.
        check(unsafe { EndDoc(self.device.0) }).map(drop)?;
        self.is_open = false;
        Ok(())
    }
}

/// These calls of GDI return a number over zero if they work.
fn check(result: i32) -> io::Result<u32> {
    if result > 0 {
        Ok(result as u32)
    } else {
        Err(last_error())
    }
}

/// GDI does not always say why.
fn last_error() -> io::Error {
    let error = io::Error::last_os_error();
    if error.raw_os_error() == Some(0) {
        return io::Error::other("the printer did not say why");
    }
    error
}

/// What `dmSize` has to be at least for the fields that are used here.
const LEAST_MODE: usize = offset_of!(DEVMODEW, dmColor);

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn each_reason_has_its_numbers() {
        for (code, reason) in [
            (1223, Reason::Cancelled),
            (63, Reason::Cancelled),
            (1801, Reason::Gone),
            (1905, Reason::Gone),
            (5, Reason::NoPermission),
            (1722, Reason::NoService),
            (112, Reason::NoRoom),
            (3, Reason::NoFolder),
            (0x8007_04C7_u32 as i32, Reason::Cancelled),
            (87, Reason::Other),
        ] {
            assert_eq!(
                reason_of(&io::Error::from_raw_os_error(code)),
                reason,
                "{code}"
            );
        }
        assert_eq!(reason_of(&io::Error::other("no number")), Reason::Other);
        let full = io::Error::from(io::ErrorKind::OutOfMemory);
        assert_eq!(reason_of(&full), Reason::NoRoom);
    }

    #[test]
    fn a_printer_that_is_not_there_is_gone() {
        let name = "Leview, a printer that nobody has";
        assert_eq!(reason_of(&describe(name).unwrap_err()), Reason::Gone);
        let options = Options {
            copies: 1,
            is_landscape: false,
        };
        let started = Job::start(name, options, "a test", None, &|_| true)
            .err()
            .unwrap();
        assert_eq!(reason_of(&started), Reason::Gone);
    }
}
