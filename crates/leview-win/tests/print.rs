//! Prints to a file with "Microsoft Print to PDF", which every Windows has, and measures what is in it with the reader of
//! Windows. Nothing goes to any other printer.
#![allow(
    unsafe_code,
    clippy::unwrap_used,
    clippy::expect_used,
    reason = "a test stops at what it does not expect"
)]

use std::path::Path;
use std::sync::{Mutex, PoisonError};
use std::thread::sleep;
use std::time::{Duration, Instant};

use leview_core::print::{Fit, Options, Page};
use leview_win::print::{Band, Job, describe, forget, is_queued, list};
use leview_win::recycle::TrialFolder;
use windows::Data::Pdf::{PdfDocument, PdfPageRenderOptions};
use windows::Graphics::Imaging::{BitmapAlphaMode, BitmapDecoder, BitmapPixelFormat};
use windows::Graphics::Imaging::{BitmapTransform, ColorManagementMode, ExifOrientationMode};
use windows::Storage::StorageFile;
use windows::Storage::Streams::InMemoryRandomAccessStream;
use windows::core::HSTRING;

const PRINTER: &str = "Microsoft Print to PDF";
/// It loses one of two jobs that begin at the same time.
static TURN: Mutex<()> = Mutex::new(());
/// The pixels of a millimetre with which it is measured.
const FINE: f64 = 8.0;

struct Sheet {
    /// In millimetres.
    size: [f64; 2],
    /// Where what is dark is: left, top, right and bottom.
    dark: [f64; 4],
    /// Blue, green, red and nothing.
    pixels: Vec<u8>,
    width: usize,
    fine: f64,
}

impl Sheet {
    fn colour(&self, at: [f64; 2]) -> [u8; 3] {
        let [x, y] = at.map(|side| (side * self.fine) as usize);
        let [blue, green, red, _] = self.pixels.as_chunks::<4>().0[y * self.width + x];
        [red, green, blue]
    }
}

fn measure(path: &Path) -> Vec<Sheet> {
    let file = StorageFile::GetFileFromPathAsync(&HSTRING::from(path)).unwrap();
    let file = file.join().unwrap();
    // Windows writes it a little after the end of the job.
    let until = Instant::now() + Duration::from_secs(30);
    let document = loop {
        match PdfDocument::LoadFromFileAsync(&file).unwrap().join() {
            Ok(document) => break document,
            Err(error) => assert!(Instant::now() < until, "{error}"),
        }
        sleep(Duration::from_millis(50));
    };
    let sheet = |number| {
        let page = document.GetPage(number).unwrap();
        // In units of 1/96 of an inch.
        let size = page.Size().unwrap();
        let size = [size.Width, size.Height].map(|side| f64::from(side) / 96.0 * 25.4);
        let [width, height] = size.map(|side| (side * FINE).round() as u32);
        let options = PdfPageRenderOptions::new().unwrap();
        options.SetDestinationWidth(width).unwrap();
        options.SetDestinationHeight(height).unwrap();
        let stream = InMemoryRandomAccessStream::new().unwrap();
        page.RenderWithOptionsToStreamAsync(&stream, &options)
            .unwrap()
            .join()
            .unwrap();
        let decoder = BitmapDecoder::CreateAsync(&stream).unwrap().join().unwrap();
        // It may have made it larger, for the screen of this computer.
        let [width, height] = [
            decoder.PixelWidth().unwrap(),
            decoder.PixelHeight().unwrap(),
        ];
        let fine = f64::from(width) / size[0];
        let pixels = decoder.GetPixelDataTransformedAsync(
            BitmapPixelFormat::Bgra8,
            BitmapAlphaMode::Ignore,
            &BitmapTransform::new().unwrap(),
            ExifOrientationMode::IgnoreExifOrientation,
            ColorManagementMode::DoNotColorManage,
        );
        let pixels = pixels.unwrap().join().unwrap().DetachPixelData().unwrap();
        assert_eq!(pixels.len(), (width * height * 4) as usize);
        let mut dark = [u32::MAX, u32::MAX, 0, 0];
        for (number, pixel) in pixels.as_chunks::<4>().0.iter().enumerate() {
            if pixel[..3].iter().all(|level| *level < 128) {
                let [x, y] = [number as u32 % width, number as u32 / width];
                dark = [
                    dark[0].min(x),
                    dark[1].min(y),
                    dark[2].max(x + 1),
                    dark[3].max(y + 1),
                ];
            }
        }
        Sheet {
            size,
            dark: dark.map(|side| f64::from(side) / fine),
            pixels: pixels.to_vec(),
            width: width as usize,
            fine,
        }
    };
    (0..document.PageCount().unwrap()).map(sheet).collect()
}

/// Prints a black picture in two bands.
fn print(job: &mut Job, picture: [u32; 2], density: f64, fit: Fit) {
    let page: Page = *job.page();
    let layout = page.lay_out(picture, [density; 2], fit);
    let plan = layout.plan(picture, &page).unwrap();
    let [width, height] = plan.drawing.out;
    let half = height / 2;
    for _ in 0..job.repeats() {
        job.start_page().unwrap();
        for (start, rows) in [(0, half), (half, height - half)] {
            let band = Band {
                bytes: &[20, 20, 20, 255].repeat((width * rows) as usize),
                size: [width, rows],
                at: [plan.at[0], plan.at[1] + (start * plan.dots) as i32],
                dots: plan.dots,
            };
            job.draw(&band).unwrap();
        }
        job.end_page().unwrap();
    }
}

/// FR-19/AC-1 and P14/AC-3.
#[test]
fn what_is_printed_has_the_size_that_was_asked_for() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let printers = list().unwrap();
    if !printers.iter().any(|printer| printer.name == PRINTER) {
        eprintln!("this computer has no {PRINTER}");
        return;
    }
    let details = describe(PRINTER).unwrap();
    assert_eq!(details.trouble, None);
    let [upright, lying] = details.pages;
    assert!(
        !upright.is_landscape() && lying.is_landscape(),
        "{details:?}"
    );

    let folder = TrialFolder::new("print").unwrap();
    let output = folder.path().join("a.pdf");
    let start = |options, output: &Path| {
        Job::start(PRINTER, options, "Leview: a test", Some(output), &|_| true)
    };
    let options = Options {
        copies: 1,
        is_landscape: true,
    };
    let mut job = start(options, &output).unwrap();
    assert_eq!(*job.page(), lying);
    print(&mut job, [1200, 600], 300.0, Fit::Actual);
    job.finish().unwrap();
    let sheets = measure(&output);
    assert_eq!(sheets.len(), 1);
    let Sheet {
        size: [width, height],
        dark: [left, top, right, bottom],
        ..
    } = sheets[0];
    let near = |one: f64, other: f64| (one - other).abs() < 0.3;
    assert!(width > height);
    assert!(near(right - left, 101.6) && near(bottom - top, 50.8));
    assert!(near(left, width - right) && near(top, height - bottom));

    // Two copies, although this one does not know how to repeat a sheet, on all of the paper.
    let options = Options {
        copies: 2,
        is_landscape: false,
    };
    let output = folder.path().join("b.pdf");
    let mut job = start(options, &output).unwrap();
    print(&mut job, [100, 100], 96.0, Fit::Page);
    job.finish().unwrap();
    let sheets = measure(&output);
    assert_eq!(sheets.len(), 2);
    for sheet in sheets {
        let ([width, height], [left, top, right, bottom]) = (sheet.size, sheet.dark);
        assert!(width < height && near(left, 8.0) && near(right, width - 8.0));
        assert!(near(right - left, bottom - top));
    }
}

/// What is not finished is not printed.
#[test]
fn a_job_that_stops_prints_nothing() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    if describe(PRINTER).is_err() {
        return;
    }
    let folder = TrialFolder::new("print-stops").unwrap();
    let output = folder.path().join("a.pdf");
    let options = Options {
        copies: 1,
        is_landscape: false,
    };
    let mut job = Job::start(PRINTER, options, "Leview: a test", Some(&output), &|_| true).unwrap();
    job.start_page().unwrap();
    drop(job);
    sleep(Duration::from_secs(1));
    let length = output.metadata().map_or(0, |file| file.len());
    assert_eq!(length, 0);
}

/// The colours are the right ones, and what can be seen through shows the paper.
#[test]
fn colours_are_printed_over_white_paper() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    let Ok(details) = describe(PRINTER) else {
        return;
    };
    let folder = TrialFolder::new("print-colours").unwrap();
    let output = folder.path().join("a.pdf");
    let options = Options {
        copies: 1,
        is_landscape: false,
    };
    let mut job = Job::start(PRINTER, options, "Leview: a test", Some(&output), &|_| true).unwrap();
    job.start_page().unwrap();
    // Blue, green, red and alpha, in stripes of an inch from the corner of the paper. The width is not a multiple of four.
    let dots = details.pages[0].density[0] / 50;
    let colours = [
        [0, 0, 255, 255],
        [0, 128, 0, 255],
        [255, 0, 0, 255],
        [0, 0, 0, 0],
        [0, 0, 0, 128],
    ];
    let row: Vec<u8> = colours
        .iter()
        .flat_map(|colour| colour.repeat(50))
        .chain([0; 4])
        .collect();
    let band = Band {
        bytes: &row.repeat(50),
        size: [251, 50],
        at: [0, 0],
        dots,
    };
    job.draw(&band).unwrap();
    job.end_page().unwrap();
    job.finish().unwrap();
    let sheet = measure(&output).remove(0);
    let expected = [[255, 0, 0], [0, 128, 0], [0, 0, 255], [255; 3], [127; 3]];
    for (place, expected) in expected.into_iter().enumerate() {
        let seen = sheet.colour([25.4 * (place as f64 + 0.5), 12.7]);
        let far = seen
            .iter()
            .zip(expected)
            .map(|(one, other)| one.abs_diff(other));
        assert!(far.max().unwrap() < 8, "{place}: {seen:?}");
    }
}

/// A job whose process was ended may stay in the queue. Only that one is taken out of it.
#[test]
fn only_the_same_job_is_taken_out_of_the_queue() {
    let _turn = TURN.lock().unwrap_or_else(PoisonError::into_inner);
    if describe(PRINTER).is_err() {
        return;
    }
    let folder = TrialFolder::new("print-queue").unwrap();
    let title = format!("Leview: a test {}", std::process::id());
    let options = Options {
        copies: 1,
        is_landscape: false,
    };
    let start = |name: &str| {
        let output = folder.path().join(name);
        Job::start(PRINTER, options, &title, Some(&output), &|_| true).unwrap()
    };
    let (mut first, mut second) = (start("a.pdf"), start("b.pdf"));
    let is_there = |job: &Job| is_queued(PRINTER, job.number(), &title).unwrap();
    assert!(first.number() != second.number() && is_there(&first) && is_there(&second));
    // Another title, and a number that nobody has.
    assert!(!forget(PRINTER, first.number(), "Leview: another").unwrap());
    assert!(!forget(PRINTER, u32::MAX - 7, &title).unwrap());
    assert!(is_there(&first) && is_there(&second));
    assert!(forget(PRINTER, first.number(), &title).unwrap());
    // Windows takes it away when nobody writes in it any more. It is not printed, although it was not stopped.
    let number = first.number();
    for job in [&mut first, &mut second] {
        let _ = job.start_page();
        let _ = job.end_page();
        let _ = job.finish();
    }
    drop((first, second));
    let begun = Instant::now();
    let length = |name: &str| {
        let file = folder.path().join(name).metadata();
        file.map_or(0, |file| file.len())
    };
    while is_queued(PRINTER, number, &title).unwrap() || length("b.pdf") == 0 {
        assert!(begun.elapsed() < Duration::from_secs(30), "it stays");
        sleep(Duration::from_millis(20));
    }
    assert_eq!(length("a.pdf"), 0);
    assert!(!forget(PRINTER, number, &title).unwrap());
}
