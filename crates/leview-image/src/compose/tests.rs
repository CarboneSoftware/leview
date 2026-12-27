use std::cell::Cell;

use fast_image_resize::images::{Image as Reduced, ImageRef};
use fast_image_resize::{PixelType, Resizer};
use leview_core::edit::{Adjust, Crop, Geometry};

use super::*;

/// A picture in which every pixel is different from those next to it, but not by much.
fn smooth([width, height]: Size) -> Vec<u8> {
    let wave =
        |at: u32, length: f64| ((f64::from(at) / length).sin() * 110.0 + 128.0).round() as u8;
    (0..height)
        .flat_map(|y| {
            (0..width).flat_map(move |x| [wave(x + y, 9.0), wave(x, 23.0), wave(y, 31.0), 255])
        })
        .collect()
}

/// One with hard edges, as a drawing or a page.
fn sharp([width, height]: Size) -> Vec<u8> {
    (0..height)
        .flat_map(|y| (0..width).map(move |x| if (x / 7 + y / 5) % 2 == 0 { 0 } else { 255 }))
        .flat_map(|level: u8| [level, 255 - level, level, 255])
        .collect()
}

fn geometry(turns: i8, is_flipped: bool, tilt: i16, crop: Option<Crop>) -> EditDoc {
    let mut geometry = Geometry::default();
    geometry.turn(turns);
    if is_flipped {
        geometry.flip_across();
    }
    geometry.set_tilt(tilt);
    geometry.set_crop(crop);
    EditDoc {
        geometry,
        adjust: Adjust::default(),
    }
}

/// What the editor shows, without the pixels around it.
fn drawn(source: &Source, doc: &EditDoc, shown: Shown, drawing: Drawing) -> Vec<u8> {
    let part = exact(doc, shown, drawing);
    let mixed = Mixed::draw(source, &part, &mut Painter::new().unwrap(), &|| true);
    let bytes = mixed.unwrap().unwrap().with(doc.adjust).unwrap();
    let [width, height] = drawing.out;
    self::part(&bytes, width + 2, [1, 1, width, height])
}

fn exact(doc: &EditDoc, shown: Shown, drawing: Drawing) -> Part {
    Part {
        geometry: doc.geometry,
        shown,
        drawing,
        is_rough: false,
    }
}

/// All of the result with its own size, as it is saved.
fn saved(source: &Source, doc: &EditDoc) -> (Vec<u8>, Size) {
    let size = doc.size(source.size());
    let mut canvas = room(size).unwrap();
    let mut painter = Painter::new().unwrap();
    compose(source, doc, &mut painter, &mut canvas, &|_| {}).unwrap();
    (canvas, size)
}

fn furthest(one: &[u8], other: &[u8]) -> u8 {
    assert_eq!(one.len(), other.len());
    let far = one.iter().zip(other).map(|(a, b)| a.abs_diff(*b));
    far.max().unwrap_or(0)
}

/// The rows of a part of a picture.
fn part(bytes: &[u8], width: u32, [left, top, columns, rows]: [u32; 4]) -> Vec<u8> {
    let row = |y: u32| (y * width + left) as usize * PIXEL_BYTES;
    (top..top + rows)
        .flat_map(|y| &bytes[row(y)..][..columns as usize * PIXEL_BYTES])
        .copied()
        .collect()
}

#[test]
fn turns_and_flips_move_whole_pixels() {
    // The alpha of the last one is not even seen, and stays.
    let bytes: Vec<u8> = (1..=6_u8)
        .flat_map(|n| [n, n * 10, n * 40, n % 6 * 50])
        .collect();
    let source = Source::new(&bytes, [3, 2], true).unwrap();
    for (turns, is_flipped, size, expected) in [
        (0, false, [3, 2], [1, 2, 3, 4, 5, 6]),
        (1, false, [2, 3], [4, 1, 5, 2, 6, 3]),
        (2, false, [3, 2], [6, 5, 4, 3, 2, 1]),
        (3, false, [2, 3], [3, 6, 2, 5, 1, 4]),
        (0, true, [3, 2], [3, 2, 1, 6, 5, 4]),
        (1, true, [2, 3], [1, 4, 2, 5, 3, 6]),
    ] {
        let (pixels, out) = saved(&source, &geometry(turns, is_flipped, 0, None));
        assert_eq!(out, size);
        let expected: Vec<u8> = expected
            .iter()
            .flat_map(|n: &u8| bytes[(usize::from(*n) - 1) * 4..][..4].to_vec())
            .collect();
        assert_eq!(pixels, expected, "{turns} {is_flipped}");
    }
    let crop = Crop {
        centre: [2.0, 1.5],
        size: [2, 1],
    };
    let (pixels, out) = saved(&source, &geometry(0, false, 0, Some(crop)));
    assert_eq!((pixels, out), (bytes[16..].to_vec(), [2, 1]));
}

/// P12/AC-2: the preview at 100 % is the file. The preview draws the part that is seen, wherever it is.
#[test]
fn a_part_with_its_own_size_is_as_the_same_part_of_the_file() {
    let size = [1700, 1300];
    let crop = Crop {
        centre: [800.0, 700.0],
        size: [1300, 1100],
    };
    for bytes in [smooth(size), sharp(size)] {
        let source = Source::new(bytes, size, false)
            .unwrap()
            .with_smaller()
            .unwrap();
        for (turns, is_flipped, tilt) in
            [(0, false, 0), (3, true, 0), (0, false, -35), (1, true, 287)]
        {
            let mut doc = geometry(turns, is_flipped, tilt, Some(crop));
            doc.adjust.contrast = 25;
            let (file, [width, height]) = saved(&source, &doc);
            for region in [
                [0, 0, width, height],
                [3, 5, 200, 300],
                [width - 401, height - 333, 401, 333],
                [width / 2, height / 3, 77, 401],
            ] {
                let drawing = Drawing {
                    region,
                    out: [region[2], region[3]],
                };
                let seen = drawn(&source, &doc, Shown::Result, drawing);
                let far = furthest(&seen, &part(&file, width, region));
                assert!(far == 0, "{turns} {is_flipped} {tilt} {region:?}: {far}");
            }
        }
    }
}

#[test]
fn an_angle_leaves_nothing_empty_and_no_seams() {
    // Of one colour, so that any seam or corner is seen. It needs several parts.
    let size = [2300, 1500];
    let bytes = [40, 90, 200, 255].repeat(2300 * 1500);
    let source = Source::new(&bytes, size, false).unwrap();
    for tilt in [-450, -3, 1, 120, 450] {
        let (pixels, _) = saved(&source, &geometry(1, false, tilt, None));
        for pixel in pixels.as_chunks::<4>().0 {
            assert!(
                furthest(pixel, &[40, 90, 200, 255]) <= 1,
                "{tilt}: {pixel:?}"
            );
        }
    }
}

#[test]
fn an_angle_turns_the_picture_around_its_middle() {
    // White above the middle and black below it.
    let size = [401, 401];
    let bytes: Vec<u8> = (0..401 * 401)
        .flat_map(|at| {
            if at / 401 < 200 {
                [255; 4]
            } else {
                [0, 0, 0, 255]
            }
        })
        .collect();
    let source = Source::new(bytes, size, false).unwrap();
    let doc = geometry(0, false, 100, None);
    let (pixels, [width, height]) = saved(&source, &doc);
    let level = |x: u32, y: u32| pixels[(y * width + x) as usize * 4];
    // To the right, the edge between them goes down 10 degrees: 17.6 pixels in 100.
    let (x, y) = (width / 2, height / 2);
    for (across, down) in [(-100_i32, -18_i32), (0, 0), (100, 18)] {
        let at = |by: i32| {
            level(
                x.wrapping_add_signed(across),
                y.wrapping_add_signed(down + by),
            )
        };
        assert!(at(-4) > 250 && at(4) < 5, "{across}");
    }
}

#[test]
fn a_smaller_drawing_is_the_same_picture() {
    let size = [3000, 2000];
    let source = Source::new(smooth(size), size, false).unwrap();
    let with_smaller = Source::new(smooth(size), size, false)
        .unwrap()
        .with_smaller()
        .unwrap();
    assert_eq!(with_smaller.level(1.0).size, size);
    assert_eq!(with_smaller.level(0.51).size, size);
    assert_eq!(with_smaller.level(0.5).size, [1500, 1000]);
    assert_eq!(with_smaller.level(0.3).size, [1500, 1000]);
    assert_eq!(with_smaller.level(0.001).size, [375, 250]);

    for (doc, stage) in [
        (geometry(0, false, 0, None), [700, 500]),
        (geometry(1, true, 77, None), [700, 500]),
        // Exactly half and a quarter, where each pixel of the drawing is also on one of the picture.
        (geometry(0, false, 0, None), [1500, 1000]),
        (geometry(1, false, 0, None), [500, 750]),
    ] {
        let whole = doc.size(size);
        let out = picture::fitted(whole, stage);
        let seen = drawn(
            &with_smaller,
            &doc,
            Shown::Result,
            Drawing::whole(whole, out),
        );
        // What the viewer would show of the file.
        let (file, _) = saved(&source, &doc);
        let file = ImageRef::new(whole[0], whole[1], &file, PixelType::U8x4).unwrap();
        let mut reduced = Reduced::new(out[0], out[1], PixelType::U8x4);
        Resizer::new().resize(&file, &mut reduced, None).unwrap();
        let far = seen.iter().zip(reduced.buffer());
        let far: u64 = far.map(|(a, b)| u64::from(a.abs_diff(*b))).sum();
        let mean = far as f64 / seen.len() as f64;
        assert!(mean < 2.5, "{out:?}: {mean}");
    }
}

/// A picture of thin lines would be all black or all white if only some of its pixels were taken.
#[test]
fn half_the_size_is_the_mean_of_the_pixels() {
    let size = [1200, 800];
    let bytes: Vec<u8> = (0..1200 * 800)
        .flat_map(|at| {
            if at % 2 == 0 {
                [0, 0, 0, 255]
            } else {
                [255; 4]
            }
        })
        .collect();
    let source = Source::new(bytes, size, false)
        .unwrap()
        .with_smaller()
        .unwrap();
    let doc = EditDoc::default();
    for out in [[600, 400], [400, 267], [300, 200]] {
        let seen = drawn(&source, &doc, Shown::Result, Drawing::whole(size, out));
        let is_grey = |pixel: &[u8; 4]| pixel[0].abs_diff(128) <= 2;
        assert!(seen.as_chunks::<4>().0.iter().all(is_grey), "{out:?}");
    }
}

/// While a slider moves, the picture is drawn with less care. It is the same picture.
#[test]
fn a_rough_drawing_is_the_same_picture() {
    let size = [3000, 2000];
    let source = Source::new(smooth(size), size, false)
        .unwrap()
        .with_smaller()
        .unwrap();
    let doc = geometry(1, true, 77, None);
    let whole = doc.size(size);
    let drawing = Drawing::whole(whole, picture::fitted(whole, [900, 900]));
    let part = exact(&doc, Shown::Result, drawing);
    let mut painter = Painter::new().unwrap();
    let mut draw = |part: &Part| {
        let mixed = Mixed::draw(&source, part, &mut painter, &|| true).unwrap();
        mixed.unwrap().into_with(Adjust::default())
    };
    let is_rough = true;
    let (one, other) = (draw(&part), draw(&Part { is_rough, ..part }));
    let far = one
        .iter()
        .zip(&other)
        .map(|(a, b)| u64::from(a.abs_diff(*b)));
    assert!(far.sum::<u64>() as f64 / (one.len() as f64) < 2.0);
}

/// One that nobody waits for ends at the next piece, whatever its size is.
#[test]
fn a_drawing_stops_when_nobody_needs_it() {
    let size = [2600, 1600];
    let source = Source::new(smooth(size), size, false).unwrap();
    let doc = geometry(0, false, 40, None);
    let whole = doc.size(size);
    let part = exact(&doc, Shown::Result, Drawing::whole(whole, whole));
    let mut painter = Painter::new().unwrap();
    let asked = Cell::new(0);
    let is_needed = || {
        asked.set(asked.get() + 1);
        asked.get() < 3
    };
    let mixed = Mixed::draw(&source, &part, &mut painter, &is_needed).unwrap();
    assert!(mixed.is_none());
    assert_eq!(asked.get(), 3);
    // The painter is as good as before.
    let mixed = Mixed::draw(&source, &part, &mut painter, &|| true).unwrap();
    assert!(mixed.is_some());
}

/// The pixels that are kept give each colour as if it were drawn again.
#[test]
fn other_colours_need_no_other_drawing() {
    let size = [900, 700];
    let source = Source::new(smooth(size), size, false).unwrap();
    let mut doc = geometry(0, false, 40, None);
    let whole = doc.size(size);
    let drawing = Drawing::whole(whole, whole);
    let part = exact(&doc, Shown::Result, drawing);
    let mut painter = Painter::new().unwrap();
    let mixed = Mixed::draw(&source, &part, &mut painter, &|| true).unwrap();
    let mixed = mixed.unwrap();
    for contrast in [-60, 0, 80] {
        doc.adjust.contrast = contrast;
        let bytes = mixed.with(doc.adjust).unwrap();
        let inside = self::part(&bytes, whole[0] + 2, [1, 1, whole[0], whole[1]]);
        assert!(inside == saved(&source, &doc).0, "{contrast}");
    }
}

#[test]
fn what_is_transparent_stays_so_and_stains_nothing() {
    // The left half is a red that cannot be seen, and the right one white.
    let size = [600, 400];
    let bytes: Vec<u8> = (0..600 * 400)
        .flat_map(|at| {
            if at % 600 < 300 {
                [0, 0, 255, 0]
            } else {
                [255; 4]
            }
        })
        .collect();
    let source = Source::new(bytes, size, true)
        .unwrap()
        .with_smaller()
        .unwrap();
    for (tilt, out) in [(50, None), (0, Some([300, 200])), (0, Some([900, 600]))] {
        let doc = geometry(0, false, tilt, None);
        let whole = doc.size(size);
        let out = out.unwrap_or(whole);
        let pixels = drawn(&source, &doc, Shown::Result, Drawing::whole(whole, out));
        let mut alphas = [false; 2];
        for [blue, green, red, alpha] in pixels.as_chunks::<4>().0 {
            match alpha {
                0 => alphas[0] = true,
                255 => alphas[1] = true,
                _ => {}
            }
            // With little alpha, each level of a colour is many of what is written.
            if *alpha > 40 {
                assert!(red.abs_diff(*blue) < 6 && red.abs_diff(*green) < 6 && *red > 240);
            }
        }
        assert_eq!(alphas, [true; 2], "{tilt}");
    }
}

#[test]
fn the_crop_tool_sees_all_the_picture_and_nothing_in_the_corners() {
    let size = [500, 300];
    let bytes = [10, 200, 30, 255].repeat(500 * 300);
    let source = Source::new(bytes, size, false)
        .unwrap()
        .with_smaller()
        .unwrap();
    let crop = Crop {
        centre: [100.0, 100.0],
        size: [50, 50],
    };
    let doc = geometry(1, false, 0, Some(crop));
    let whole = Shown::Whole.of(&doc.geometry, size).size;
    assert_eq!(whole, [300, 500]);
    let pixels = drawn(&source, &doc, Shown::Whole, Drawing::whole(whole, whole));
    assert!(
        pixels
            .as_chunks::<4>()
            .0
            .iter()
            .all(|pixel| *pixel == [10, 200, 30, 255])
    );

    let doc = geometry(0, false, 200, Some(crop));
    let whole = Shown::Whole.of(&doc.geometry, size).size;
    let pixels = drawn(&source, &doc, Shown::Whole, Drawing::whole(whole, whole));
    let at = |x: u32, y: u32| {
        let start = (y * whole[0] + x) as usize * 4;
        pixels[start..start + 4].to_vec()
    };
    for (x, y) in [
        (0, 0),
        (whole[0] - 1, 0),
        (0, whole[1] - 1),
        (whole[0] - 1, whole[1] - 1),
    ] {
        assert_eq!(at(x, y), [0; 4]);
    }
    assert_eq!(at(whole[0] / 2, whole[1] / 2), [10, 200, 30, 255]);
    // At the edge of the picture, its colour does not get darker.
    for pixel in pixels
        .as_chunks::<4>()
        .0
        .iter()
        .filter(|pixel| pixel[3] > 60)
    {
        assert!(furthest(&pixel[..3], &[10, 200, 30]) <= 4, "{pixel:?}");
    }
}

#[test]
fn the_edges_are_repeated_around_it() {
    let size = [90, 70];
    let source = Source::new(smooth(size), size, false).unwrap();
    let doc = geometry(1, false, 30, None);
    let whole = doc.size(size);
    let drawing = Drawing {
        region: [0, 0, whole[0], whole[1] / 2],
        out: [whole[0], whole[1] / 2],
    };
    let plain = drawn(&source, &doc, Shown::Result, drawing);
    let mut painter = Painter::new().unwrap();
    let part_of_it = exact(&doc, Shown::Result, drawing);
    let mixed = Mixed::draw(&source, &part_of_it, &mut painter, &|| true).unwrap();
    let bordered = mixed.unwrap().into_with(doc.adjust);
    let [width, height] = drawing.out;
    let row = width + 2;
    assert_eq!(bordered.len(), picture::byte_length([row, height + 2]));
    assert_eq!(part(&bordered, row, [1, 1, width, height]), plain);
    let pixel = |x, y| part(&bordered, row, [x, y, 1, 1]);
    for y in 0..height + 2 {
        for x in 0..row {
            let inside = (x.clamp(1, width), y.clamp(1, height));
            assert_eq!(pixel(x, y), pixel(inside.0, inside.1), "{x} {y}");
        }
    }
}

#[test]
fn a_part_that_does_not_exist_is_refused() {
    let bytes = vec![0; 40 * 30 * 4];
    let source = Source::new(&bytes, [40, 30], false).unwrap();
    let doc = EditDoc::default();
    let mut painter = Painter::new().unwrap();
    let mut try_with = |region, out: Size| {
        let part = exact(&doc, Shown::Result, Drawing { region, out });
        Mixed::draw(&source, &part, &mut painter, &|| true).is_ok()
    };
    assert!(try_with([0, 0, 40, 30], [4, 3]));
    assert!(!try_with([0, 0, 41, 30], [4, 3]));
    assert!(!try_with([u32::MAX, 0, 2, 30], [4, 3]));
    assert!(!try_with([0, 0, 0, 30], [4, 3]));
    assert!(!try_with([0, 0, 40, 30], [0, 3]));
    let mut small = vec![0; 40 * 30 * 4 - 1];
    assert!(compose(&source, &doc, &mut painter, &mut small, &|_| {}).is_err());
    assert!(Source::new(&bytes[1..], [40, 30], false).is_err());
    assert!(Source::new(Vec::new(), [0, 30], false).is_err());
}

/// How long it takes, for whoever changes it: `cargo test -p leview-image --release speed -- --ignored --nocapture`.
#[test]
#[ignore = "it only measures"]
fn speed() {
    let size = [4000, 3000];
    let source = Source::new(smooth(size), size, false).unwrap();
    let start = std::time::Instant::now();
    let source = source.with_smaller().unwrap();
    println!("smaller {:?}", start.elapsed());
    let mut painter = Painter::new().unwrap();
    for tilt in [0, 35] {
        for (stage, zoom) in [
            ([992, 704], None),
            ([3552, 2032], None),
            ([1400, 900], Some(1)),
            ([3552, 2032], Some(1)),
        ] {
            let mut doc = geometry(0, false, tilt, None);
            doc.adjust.contrast = 9;
            let whole = doc.size(size);
            let drawing = match zoom {
                None => Drawing::whole(whole, picture::fitted(whole, stage)),
                Some(_) => {
                    let out = [0, 1].map(|axis| whole[axis].min(stage[axis]));
                    Drawing {
                        region: [0, 0, out[0], out[1]],
                        out,
                    }
                }
            };
            for is_rough in [false, true] {
                let part = Part {
                    is_rough,
                    ..exact(&doc, Shown::Result, drawing)
                };
                let mut times = Vec::new();
                let mut colours = Vec::new();
                for _ in 0..5 {
                    let start = std::time::Instant::now();
                    let mixed = Mixed::draw(&source, &part, &mut painter, &|| true).unwrap();
                    times.push(start.elapsed().as_millis());
                    let start = std::time::Instant::now();
                    mixed.unwrap().with(doc.adjust).unwrap();
                    colours.push(start.elapsed().as_millis());
                }
                println!(
                    "{tilt} {:?} rough {is_rough}: {times:?} ms, colours {colours:?}",
                    drawing.out
                );
            }
        }
    }
}
