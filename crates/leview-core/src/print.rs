//! Printers, and where a picture goes on a sheet of paper (FR-19). Nothing here talks to one: it only has what it says.

use serde::{Deserialize, Serialize};

use crate::picture::Size;
use crate::viewport::Drawing;

/// Dots per inch of a picture that does not say its own (P14/AC-3).
pub const DENSITY: f64 = 96.0;
/// Those that make sense. Other ones are as if they were not there.
const DENSITIES: [f64; 2] = [1.0, 100_000.0];
const MILLIMETRES: f64 = 25.4;
/// The least white around a picture that fits the page, in millimetres, and the most of the shorter side of the paper that it
/// may take. In a small sheet it would be too much.
const MARGIN: f64 = 8.0;
const MARGIN_PART: f64 = 0.04;
/// Dots per inch that nobody tells apart, and those from which more are drawn in vain.
const FINE: [f64; 2] = [300.0, 600.0];

/// A sheet as the printer sees it. All of it is in its dots, and across goes first.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Page {
    pub paper: Size,
    /// What it can reach: left, top, width and height.
    pub printable: [u32; 4],
    /// Dots per inch.
    pub density: Size,
}

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Fit {
    /// All of it, as large as it can be.
    #[default]
    Page,
    /// Each of its dots has the size that the file says.
    Actual,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Printer {
    pub name: String,
    /// It is the one that Windows would choose.
    pub is_default: bool,
}

/// Something that the user may have to do before a printer prints. Windows keeps what is sent to it until then.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Trouble {
    Offline,
    Paused,
    NoPaper,
    /// Its cover is open, the paper is stuck or it has no ink.
    Other,
}

/// What a printer can do now.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Details {
    /// Its sheet, with the size that the user has chosen in Windows: upright and lying down.
    pub pages: [Page; 2],
    pub trouble: Option<Trouble>,
}

#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct Options {
    pub copies: u16,
    pub is_landscape: bool,
}

/// Why something could not be printed, as far as the user can do something.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Reason {
    /// The user has said no, here or to what the printer asked.
    Cancelled,
    /// The printer is not there any more.
    Gone,
    NoPermission,
    /// The folder where the file had to go is not there.
    NoFolder,
    /// The part of Windows that prints is off.
    NoService,
    NoRoom,
    /// The program of its maker has stopped working.
    Crashed,
    /// The same program does not answer.
    Silent,
    Other,
}

/// Where a picture goes.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Layout {
    /// All of the picture: left, top, width and height in dots of the paper. It may be out of it.
    pub place: [f64; 4],
    /// What the ink reaches of it.
    pub seen: [f64; 4],
    /// Some of it is not printed.
    pub is_cut: bool,
}

/// What is drawn and where it goes.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Plan {
    /// The part of the picture that is needed, and the size with which it is drawn.
    pub drawing: Drawing,
    /// Where its first dot is on the paper.
    pub at: [i32; 2],
    /// How many dots of the paper each one that is drawn takes, across and down.
    pub dots: u32,
}

/// The density of a picture, if it is one that makes sense.
pub fn density(across: f64, down: f64) -> Option<[f64; 2]> {
    let [least, most] = DENSITIES;
    let is_right = |density: f64| (least..=most).contains(&density);
    (is_right(across) && is_right(down)).then_some([across, down])
}

impl Page {
    /// Whether it is wider than high.
    pub fn is_landscape(&self) -> bool {
        let [width, height] = self.inches();
        width > height
    }

    fn inches(&self) -> [f64; 2] {
        [0, 1].map(|axis| f64::from(self.paper[axis]) / f64::from(self.density[axis].max(1)))
    }

    /// The size of the paper, in millimetres.
    pub fn millimetres(&self) -> [f64; 2] {
        self.inches().map(|side| side * MILLIMETRES)
    }

    /// What the ink reaches: left, top, right and bottom.
    fn reach(&self) -> [f64; 4] {
        let [left, top, width, height] = self.printable.map(f64::from);
        let [across, down] = self.paper.map(f64::from);
        [
            left,
            top,
            (left + width).min(across),
            (top + height).min(down),
        ]
    }

    /// Puts a picture in the middle of the paper. `density` is that of the picture, in dots per inch across and down.
    pub fn lay_out(&self, picture: Size, density: [f64; 2], fit: Fit) -> Layout {
        let reach = self.reach();
        let own = self.density.map(|side| f64::from(side.max(1)));
        let [width, height] = picture.map(|side| f64::from(side.max(1)));
        // The dots of the paper of each one of the picture.
        let (times, area) = match fit {
            Fit::Actual => ([0, 1].map(|axis| own[axis] / density[axis]), reach),
            Fit::Page => {
                let shorter = self.inches().into_iter().fold(f64::INFINITY, f64::min);
                let margin = (MARGIN / MILLIMETRES).min(shorter * MARGIN_PART);
                let [across, down] = own.map(|side| side * margin);
                let paper = self.paper.map(f64::from);
                let area = [
                    reach[0].max(across),
                    reach[1].max(down),
                    reach[2].min(paper[0] - across),
                    reach[3].min(paper[1] - down),
                ];
                // On screen its dots are square, and so they are here.
                let inches = ((area[2] - area[0]) / own[0] / width)
                    .min((area[3] - area[1]) / own[1] / height)
                    .max(f64::MIN_POSITIVE);
                (own.map(|side| side * inches), area)
            }
        };
        let sides = [width * times[0], height * times[1]];
        let middle = match fit {
            Fit::Actual => self.paper.map(|side| f64::from(side) / 2.0),
            Fit::Page => [0, 1].map(|axis| f64::midpoint(area[axis], area[axis + 2])),
        };
        let start = [0, 1].map(|axis| middle[axis] - sides[axis] / 2.0);
        let first = [0, 1].map(|axis| start[axis].max(area[axis]));
        let last = [0, 1].map(|axis| (start[axis] + sides[axis]).min(area[axis + 2]));
        let seen = [0, 1].map(|axis| (last[axis] - first[axis]).max(0.0));
        Layout {
            place: [start[0], start[1], sides[0], sides[1]],
            seen: [first[0], first[1], seen[0], seen[1]],
            // Less than a dot is nothing.
            is_cut: (0..2).any(|axis| seen[axis] + 1.0 < sides[axis]),
        }
    }
}

impl Layout {
    /// What has to be drawn of a picture of this size to print it on `page`. Nothing if none of it is on the paper.
    pub fn plan(&self, picture: Size, page: &Page) -> Option<Plan> {
        let times = [0, 1].map(|axis| self.place[axis + 2] / f64::from(picture[axis]));
        // More detail than the picture has is not worth its time, and less than what people see is ugly.
        let dots = (0..2).map(|axis| {
            let density = f64::from(page.density[axis]);
            density / (density / times[axis]).clamp(FINE[0], FINE[1])
        });
        let dots = (dots.fold(f64::INFINITY, f64::min) as u32).max(1);
        let part = |axis: usize| {
            let first = (self.seen[axis] - self.place[axis]) / times[axis];
            let last = first + self.seen[axis + 2] / times[axis];
            // What the arithmetic loses is not another dot.
            let first = (first + 1e-6).floor().max(0.0) as u32;
            let last = ((last - 1e-6).ceil() as u32).min(picture[axis]);
            let count = last.checked_sub(first).filter(|count| *count > 0)?;
            let out = f64::from(count) * times[axis] / f64::from(dots);
            let at = self.place[axis] + f64::from(first) * times[axis];
            Some((first, count, (out.round() as u32).max(1), at.round() as i32))
        };
        let ((left, width, across, x), (top, height, down, y)) = (part(0)?, part(1)?);
        Some(Plan {
            drawing: Drawing {
                region: [left, top, width, height],
                out: [across, down],
            },
            at: [x, y],
            dots,
        })
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A4 at 600 dots per inch, with a printer that does not reach the edges.
    const PAGE: Page = Page {
        paper: [4960, 7016],
        printable: [100, 100, 4760, 6816],
        density: [600, 600],
    };

    fn turned(page: Page) -> Page {
        let [left, top, width, height] = page.printable;
        Page {
            paper: [page.paper[1], page.paper[0]],
            printable: [top, left, height, width],
            density: page.density,
        }
    }

    fn millimetres(dots: f64, page: &Page) -> f64 {
        dots / f64::from(page.density[0]) * 25.4
    }

    /// P14/AC-3.
    #[test]
    fn the_actual_size_is_what_the_file_says() {
        let layout = PAGE.lay_out([1200, 900], [300.0; 2], Fit::Actual);
        assert!((millimetres(layout.place[2], &PAGE) - 101.6).abs() < 0.01);
        assert!((millimetres(layout.place[3], &PAGE) - 76.2).abs() < 0.01);
        assert!(!layout.is_cut);
        // In the middle of the paper.
        assert_eq!(layout.place[0], (4960.0 - 2400.0) / 2.0);
        let plan = layout.plan([1200, 900], &PAGE).unwrap();
        assert_eq!(plan.drawing.region, [0, 0, 1200, 900]);
        assert_eq!(plan.drawing.out.map(|side| side * plan.dots), [2400, 1800]);
        // Without that, 96.
        let layout = PAGE.lay_out([480, 96], [DENSITY; 2], Fit::Actual);
        assert!((millimetres(layout.place[2], &PAGE) - 127.0).abs() < 0.01);
        // A fax has other dots down than across, and so may a printer.
        let page = Page {
            density: [1200, 600],
            paper: [9920, 7016],
            printable: [0, 0, 9920, 7016],
        };
        let layout = page.lay_out([400, 200], [200.0, 100.0], Fit::Actual);
        assert_eq!([layout.place[2], layout.place[3]], [2400.0, 1200.0]);
    }

    #[test]
    fn what_does_not_fit_leaves_its_centre() {
        for page in [PAGE, turned(PAGE)] {
            let picture = [8000, 6000];
            let layout = page.lay_out(picture, [300.0; 2], Fit::Actual);
            assert!(layout.is_cut);
            let seen = page.printable.map(f64::from);
            assert_eq!(layout.seen, seen);
            let plan = layout.plan(picture, &page).unwrap();
            let [left, top, width, height] = plan.drawing.region;
            // As much at one side as at the other.
            assert!((2 * left + width).abs_diff(picture[0]) <= 1);
            assert!((2 * top + height).abs_diff(picture[1]) <= 1);
            assert!(width < picture[0] && height < picture[1]);
            assert!(plan.at[0] <= seen[0] as i32 && plan.at[0] > seen[0] as i32 - 3);
        }
    }

    #[test]
    fn what_fits_the_page_is_whole_and_leaves_white_around() {
        for page in [PAGE, turned(PAGE)] {
            for picture in [[4000, 3000], [30, 4000], [1, 1], [65_535, 4]] {
                let layout = page.lay_out(picture, [72.0; 2], Fit::Page);
                assert!(!layout.is_cut);
                let [left, top, width, height] = layout.place;
                let least = 8.0 / 25.4 * 600.0 - 0.01;
                let [across, down] = page.paper.map(f64::from);
                assert!(left >= least && top >= least, "{picture:?} {layout:?}");
                assert!(left + width <= across - least && top + height <= down - least);
                // It touches two of them, and its form is the same.
                assert!((left - least).min(top - least) < 1.0);
                let form = f64::from(picture[0]) / f64::from(picture[1]);
                assert!((width / height / form - 1.0).abs() < 1e-9);
                assert!(layout.plan(picture, &page).is_some());
            }
        }
        // A printer that leaves more than that.
        let page = Page {
            printable: [500, 100, 4000, 6000],
            ..PAGE
        };
        let layout = page.lay_out([100, 100], [96.0; 2], Fit::Page);
        assert_eq!([layout.place[0], layout.place[2]], [500.0, 4000.0]);
    }

    #[test]
    fn no_more_is_drawn_than_what_is_seen() {
        // A small picture on all of the page, a photo, one that is much larger than the page, and a very fine printer.
        let fine = Page {
            paper: [9920, 14_032],
            printable: [0, 0, 9920, 14_032],
            density: [1200, 1200],
        };
        for (page, picture, dots) in [
            (PAGE, [640, 400], 2),
            (PAGE, [4000, 3000], 1),
            (PAGE, [16_000, 16_000], 1),
            (fine, [16_000, 16_000], 2),
            (fine, [640, 400], 4),
        ] {
            let layout = page.lay_out(picture, [96.0; 2], Fit::Page);
            let plan = layout.plan(picture, &page).unwrap();
            assert_eq!(plan.dots, dots, "{picture:?}");
            for axis in 0..2 {
                let covered = f64::from(plan.drawing.out[axis] * plan.dots);
                assert!((covered - layout.place[axis + 2]).abs() <= f64::from(dots));
            }
        }
    }

    #[test]
    fn a_density_that_makes_no_sense_is_none() {
        assert_eq!(density(300.0, 300.0), Some([300.0; 2]));
        for [across, down] in [
            [0.0, 300.0],
            [300.0, f64::NAN],
            [-1.0, 1.0],
            [f64::INFINITY; 2],
        ] {
            assert_eq!(density(across, down), None);
        }
        assert!(!PAGE.is_landscape() && turned(PAGE).is_landscape());
        let [width, height] = PAGE.millimetres();
        assert!((width - 210.0).abs() < 0.1 && (height - 297.0).abs() < 0.1);
    }
}
