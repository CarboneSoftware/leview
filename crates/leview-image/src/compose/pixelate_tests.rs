//! What an area hides cannot be seen, whatever is done to the picture before or after (FR-17, BR-04).

use std::cell::Cell;
use std::collections::HashSet;

use leview_core::edit::{Adjust, Crop, Figure, Kind, Object, Pixelate, STRENGTHS, Shape, Text};

use super::pixelate::{Levels, Tone};
use super::tests::{colour_at, geometry, over, part, saved};
use super::*;

/// Noise in which nothing is like what is next to it.
fn noise([width, height]: Size) -> Vec<u8> {
    let mut state = 7_u32;
    let mut next = move || {
        state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        (state >> 24) as u8
    };
    (0..width * height)
        .flat_map(|_| [next(), next(), next(), 255])
        .collect()
}

fn area(id: u32, [left, top, right, bottom]: [f64; 4], strength: u8) -> Object {
    Object {
        id,
        placement: Affine::shift([left, top]),
        kind: Kind::Pixelate(Pixelate {
            ends: [[0.0; 2], [right - left, bottom - top]],
            strength,
            seed: 20 + id,
        }),
    }
}

fn words(id: u32, at: [f64; 2], size: u32) -> Object {
    Object {
        id,
        placement: Affine::shift(at),
        kind: Kind::Text(Text {
            content: "LV 2043 clave".to_owned(),
            font: "Segoe UI".to_owned(),
            size,
            is_bold: true,
            is_italic: false,
            colour: 0x000000,
            width: None,
            extent: [f64::from(size) * 7.0, f64::from(size) * 1.6],
        }),
    }
}

/// The colours of the pixels of a result that show a rectangle of the original.
fn colours(pixels: &[u8], doc: &EditDoc, picture: Size, shown: [f64; 4]) -> HashSet<[u8; 4]> {
    let Projection { affine, size } = doc.geometry.result(picture);
    let back = affine.inverse();
    let all = pixels.as_chunks::<4>().0.iter().enumerate();
    let is_in = |number: usize| {
        let at = [number % size[0] as usize, number / size[0] as usize];
        let [x, y] = back.apply(at.map(|side| side as f64 + 0.5));
        (shown[0]..=shown[2]).contains(&x) && (shown[1]..=shown[3]).contains(&y)
    };
    all.filter(|(number, _)| is_in(*number))
        .map(|(_, pixel)| *pixel)
        .collect()
}

/// The colours of all the pixels that show an area, in order.
fn seen(source: &Source, doc: &EditDoc, [left, top, right, bottom]: [u32; 4]) -> Vec<[u8; 4]> {
    let (pixels, size) = saved(source, doc);
    let all = pixels.as_chunks::<4>().0;
    (top..bottom)
        .flat_map(|y| (left..right).map(move |x| (y * size[0] + x) as usize))
        .map(|at| all[at])
        .collect()
}

fn blocks_of(object: &Object) -> leview_core::edit::Blocks {
    match object.kind {
        Kind::Pixelate(area) => area.blocks(),
        _ => unreachable!(),
    }
}

/// Black letters over white, or the other way round, with a text in each line.
fn page(size: Size, lines: &[&str], letters: u32, [paper, ink]: [u32; 2]) -> Vec<u8> {
    let blank = paper.to_le_bytes();
    let blank = [blank[0], blank[1], blank[2], 255].repeat((size[0] * size[1]) as usize);
    let source = Source::new(blank, size, false).unwrap();
    let mut doc = EditDoc::default();
    for (line, id) in lines.iter().zip(1..) {
        let top = f64::from(letters) * 1.4 * f64::from(id - 1);
        let mut object = words(id, [4.0, top], letters);
        if let Kind::Text(text) = &mut object.kind {
            text.content = (*line).to_owned();
            text.colour = ink;
            text.extent[0] = f64::from(size[0]);
        }
        doc.objects.push(object);
    }
    saved(&source, &doc).0
}

/// Changes the places of the pixels of a rectangle, and nothing else.
fn stirred(pixels: &[u8], width: u32, [left, top, right, bottom]: [u32; 4]) -> Vec<u8> {
    let places: Vec<_> = (top..bottom)
        .flat_map(|y| (left..right).map(move |x| ((y * width + x) * 4) as usize))
        .collect();
    let mut new = pixels.to_vec();
    // 7919 is a prime, so each one goes to another place.
    assert!(!places.len().is_multiple_of(7919));
    for (number, place) in places.iter().enumerate() {
        let from = places[number * 7919 % places.len()];
        new[*place..place + 4].copy_from_slice(&pixels[from..from + 4]);
    }
    new
}

/// P14/AC-2: what is hidden decides one colour and how much it changes, and nothing else. Where each thing was does not
/// matter, whatever the strength, the letters and the colours are.
#[test]
fn the_blocks_do_not_depend_on_where_anything_was() {
    let size = [420, 160];
    let hidden = [10, 6, 410, 150];
    for (letters, colours) in [
        (20, [0xFFFFFF, 0x000000]),
        (20, [0x202020, 0xE0E0E0]),
        (90, [0xF2F2F2, 0x101010]),
    ] {
        let pixels = page(
            size,
            &["AB 123 CD", "clave 2043", "Lucía 88"],
            letters,
            colours,
        );
        let upside_down: Vec<_> = {
            let mut rows: Vec<_> = pixels.chunks((size[0] * 4) as usize).collect();
            // Only those of the area.
            rows[hidden[1] as usize..hidden[3] as usize].reverse();
            rows.concat()
        };
        let stirred = stirred(&pixels, size[0], hidden);
        assert!(pixels != stirred && pixels != upside_down);
        let sources =
            [pixels, stirred, upside_down].map(|pixels| Source::new(pixels, size, false).unwrap());
        for strength in STRENGTHS[0]..=STRENGTHS[1] {
            let doc = EditDoc {
                objects: vec![area(1, hidden.map(f64::from), strength)],
                ..EditDoc::default()
            };
            let [one, others @ ..] = sources.each_ref().map(|source| seen(source, &doc, hidden));
            assert!(others.iter().all(|other| *other == one), "{strength}");
            assert!(one.iter().collect::<HashSet<_>>().len() > 4);
        }
    }
}

/// How much of each pixel is covered by a text that starts at the corner of a picture.
fn ink(text: &str, letters: u32, size: Size) -> Vec<f64> {
    let page = page(size, &[text], letters, [0xFFFFFF, 0]);
    let pixels = page.as_chunks::<4>().0.iter();
    pixels
        .map(|pixel| 1.0 - f64::from(pixel[1]) / 255.0)
        .collect()
}

/// Whoever knows the tone, the font, the size and the place cannot tell the texts of the same length apart: all of them have
/// the same one, over any background. With the noise of a photo, when the background is between two steps, a part of them
/// has the other one.
#[test]
fn the_tone_does_not_tell_one_text_from_another() {
    let mut chance = noise([2000, 1]).into_iter().map(usize::from);
    let mut any = |of: &str| {
        let of: Vec<_> = of.chars().collect();
        // Every fourth one is always the same.
        let number = chance.by_ref().find(|number| *number != 255).unwrap();
        of[number % of.len()]
    };
    let mut plate = || {
        let letters = "ABCDEFGHJKLMNPRSTUVWXYZ";
        let kinds = [
            letters,
            letters,
            " ",
            "0123456789",
            "0123456789",
            "0123456789",
            " ",
            letters,
            letters,
        ];
        kinds.map(&mut any).iter().collect::<String>()
    };
    let plates: Vec<_> = (0..30).map(|_| plate()).collect();
    let lines: Vec<_> = plates
        .chunks(3)
        .map(|three| three.join(" ").to_lowercase())
        .collect();
    assert!(plates.iter().collect::<HashSet<_>>().len() > 25);
    let grain: Vec<_> = noise([420, 64])
        .into_iter()
        .map(|level| f64::from(level) / 255.0 - 0.5)
        .collect();
    for (texts, letters, size) in [
        (&plates, 40, [250, 60]),
        (&plates, 20, [130, 28]),
        (&lines, 20, [400, 28]),
    ] {
        let inks: Vec<_> = texts.iter().map(|text| ink(text, letters, size)).collect();
        let (mut sum, mut count) = (0.0, 0.0);
        for background in (0..=255).step_by(3).map(f64::from) {
            let front = if background > 127.0 { 0.0 } else { 255.0 };
            let tones = |noise: f64| {
                let all = inks.iter().enumerate().map(|(shift, ink)| {
                    let mut levels = Levels::new();
                    for (at, part) in ink.iter().enumerate() {
                        let grain = grain[(at * 4 + shift * 97 * 4) % grain.len()];
                        let level = background + (front - background) * part + grain * noise;
                        let level = level.round().clamp(0.0, 255.0) as u8;
                        levels.add(&[level, level, level, 255]);
                    }
                    levels.tone()
                });
                let mut found: Vec<(Tone, usize)> = Vec::new();
                for tone in all {
                    match found.iter_mut().find(|(one, _)| *one == tone) {
                        Some((_, count)) => *count += 1,
                        None => found.push((tone, 1)),
                    }
                }
                found
            };
            assert_eq!(tones(0.0).len(), 1, "{letters} {background}");
            // From -10 to 10 levels.
            let noisy = tones(20.0);
            assert!(noisy.len() <= 2, "{letters} {background} {noisy:?}");
            let most = noisy.iter().map(|(_, count)| *count).max().unwrap();
            let share = most as f64 / inks.len() as f64;
            (sum, count) = (sum + share, count + 1.0);
        }
        assert!(sum / count > 0.97, "{letters}: {}", sum / count);
    }
}

/// White, black and grey stay so, a grey has no tint, and only strong colours are left.
#[test]
fn a_tone_is_one_of_a_few_colours() {
    let tone = |[red, green, blue]: [u8; 3]| {
        let mut levels = Levels::new();
        (0..100).for_each(|_| levels.add(&[blue, green, red, 255]));
        let Tone { colour, changes } = levels.tone();
        assert_eq!(changes, 0);
        [colour[2], colour[1], colour[0]]
    };
    for grey in [0, 128, 255] {
        assert_eq!(tone([grey; 3]), [grey; 3]);
    }
    let mut all = HashSet::new();
    for level in 0..=255_u8 {
        let near = tone([level, level.saturating_sub(4), level.saturating_add(4)]);
        assert!(near[0] == near[1] && near[1] == near[2], "{level} {near:?}");
        assert!(near[0].abs_diff(level) <= 18);
        all.insert(near);
    }
    assert_eq!(all.len(), 9);
    // A skin and a red car.
    assert_eq!(tone([225, 180, 150]), [223, 191, 159]);
    let [red, green, blue] = tone([170, 60, 30]);
    assert!(red > green && green >= blue && red.abs_diff(170) < 32);
}

/// The same, with two texts that have as much ink.
#[test]
fn two_texts_with_the_same_tone_give_the_same_blocks() {
    let size = [300, 60];
    let hidden = [0, 0, 300, 60];
    let first = page(size, &["AB 123 CD"], 40, [0xFFFFFF, 0x000000]);
    let mut second = page(size, &["XK 907 WZ"], 40, [0xFFFFFF, 0x000000]);
    let count = |pixels: &[u8]| {
        let mut count = [0_usize; 256];
        for pixel in pixels.as_chunks::<4>().0 {
            count[pixel[0] as usize] += 1;
        }
        count
    };
    // The greys at the edges of its letters become those of the other one, from the darkest to the lightest.
    let mut order: Vec<_> = (0..second.len() / 4).collect();
    order.sort_by_key(|at| second[at * 4]);
    let levels = count(&first);
    let greys = (0..=255_u8).flat_map(|level| std::iter::repeat_n(level, levels[level as usize]));
    for (at, level) in order.into_iter().zip(greys) {
        second[at * 4..at * 4 + 3].fill(level);
    }
    assert!(first != second && count(&first) == count(&second));
    let sources = [first, second].map(|pixels| Source::new(pixels, size, false).unwrap());
    for strength in [1, 10, 20] {
        let doc = EditDoc {
            objects: vec![area(1, hidden.map(f64::from), strength)],
            ..EditDoc::default()
        };
        let [one, other] = sources.each_ref().map(|source| seen(source, &doc, hidden));
        assert!(one == other, "{strength}");
    }
}

/// The blocks are not like what is under them: over many areas, a dark place is under a light block as often as a dark one.
#[test]
fn the_blocks_have_nothing_in_common_with_what_they_cover() {
    let size = [420, 160];
    let hidden = [10, 6, 410, 150];
    for letters in [20, 50, 90] {
        let pixels = page(size, &["AB 123 CD", "clave 2043"], letters, [0xFFFFFF, 0]);
        let source = Source::new(pixels, size, false).unwrap();
        let below = seen(&source, &EditDoc::default(), hidden);
        for strength in [1, 10] {
            let mut all = Vec::new();
            for seed in 0..40 {
                let mut object = area(1, hidden.map(f64::from), strength);
                let blocks = blocks_of(&object);
                if let Kind::Pixelate(area) = &mut object.kind {
                    area.seed = seed;
                }
                let doc = EditDoc {
                    objects: vec![object],
                    ..EditDoc::default()
                };
                let over = seen(&source, &doc, hidden);
                // The mean of what is under each block, and its colour.
                let mut sums = vec![[0.0; 3]; blocks.total()];
                for (at, (below, over)) in below.iter().zip(&over).enumerate() {
                    let at = [at % 400, at / 400].map(|side| side as f64 + 0.5);
                    let sum = &mut sums[blocks.at(at)];
                    *sum = [
                        sum[0] + 1.0,
                        sum[1] + f64::from(below[1]),
                        f64::from(over[1]),
                    ];
                }
                all.push(alike(sums.iter().map(|sum| [sum[1] / sum[0], sum[2]])));
            }
            let mean = all.iter().sum::<f64>() / all.len() as f64;
            // With a true mosaic it is almost 1.
            assert!(mean.abs() < 0.08, "{letters} {strength}: {mean}");
        }
    }
}

/// How much two things change together, from -1 to 1.
fn alike(pairs: impl Iterator<Item = [f64; 2]>) -> f64 {
    let pairs: Vec<_> = pairs.collect();
    let count = pairs.len() as f64;
    let mean = [0, 1].map(|side| pairs.iter().map(|pair| pair[side]).sum::<f64>() / count);
    let sum = |one: usize, other: usize| -> f64 {
        let each = pairs.iter();
        each.map(|pair| (pair[one] - mean[one]) * (pair[other] - mean[other]))
            .sum()
    };
    sum(0, 1) / (sum(0, 0) * sum(1, 1)).sqrt()
}

/// Whatever the turns, the angle and the crop are, only the blocks are seen.
#[test]
fn a_hidden_area_has_only_its_blocks() {
    let size = [500, 400];
    let source = Source::new(noise(size), size, false).unwrap();
    let hidden = [120.3, 90.7, 330.1, 214.4];
    let crop = Crop {
        // It cuts the area.
        centre: [300.0, 200.0],
        size: [260, 190],
    };
    for (turns, is_flipped, tilt) in [
        (0, false, 0),
        (1, true, 0),
        (2, false, 123),
        (3, true, -450),
    ] {
        for crop in [None, Some(crop)] {
            for strength in [1, 10, 20] {
                let mut doc = geometry(turns, is_flipped, tilt, crop);
                doc.adjust.contrast = 20;
                doc.objects = vec![area(1, hidden, strength)];
                let blocks = blocks_of(&doc.objects[0]).total();
                let (pixels, _) = saved(&source, &doc);
                let seen = colours(&pixels, &doc, size, hidden);
                assert!(
                    !seen.is_empty() && seen.len() <= blocks,
                    "{turns} {tilt} {strength}: {}",
                    seen.len()
                );
            }
        }
    }
}

/// P14/AC-1: what is over the picture is hidden as well, and what is over the area is not.
#[test]
fn a_text_below_an_area_is_hidden_and_one_over_it_is_not() {
    let size = [500, 300];
    let source = Source::new(vec![255; 500 * 300 * 4], size, false).unwrap();
    let hidden = [40.0, 40.0, 460.0, 140.0];
    let text = words(1, [60.0, 60.0], 40);
    let mut doc = EditDoc {
        objects: vec![text.clone()],
        ..EditDoc::default()
    };
    let black = [0, 0, 0, 255];
    let seen = |doc: &EditDoc| colours(&saved(&source, doc).0, doc, size, hidden);
    assert!(seen(&doc).contains(&black));
    doc.objects.push(area(2, hidden, 1));
    let blocks = blocks_of(&doc.objects[1]).total();
    let under = seen(&doc);
    assert!(under.len() > 1 && under.len() <= blocks && !under.contains(&black));
    doc.objects.reverse();
    assert!(seen(&doc).contains(&black));
}

/// Its colour comes from all that is below it, also from a shape and from another area.
#[test]
fn an_area_has_the_colour_of_what_is_below_it() {
    let size = [300, 200];
    let source = Source::new(vec![255; 300 * 200 * 4], size, false).unwrap();
    let hidden = [20.0, 20.0, 180.0, 180.0];
    let red = Object {
        id: 1,
        placement: Affine::shift([10.0, 10.0]),
        kind: Kind::Shape(Shape {
            figure: Figure::Rectangle,
            ends: [[0.0; 2], [200.0, 180.0]],
            is_solid: true,
            colour: 0xC81414,
            opacity: 100,
            thickness: 8,
        }),
    };
    let mut doc = EditDoc {
        objects: vec![red, area(2, hidden, 5)],
        ..EditDoc::default()
    };
    let is_red = |doc: &EditDoc| {
        let seen = colours(&saved(&source, doc).0, doc, size, hidden);
        assert!(seen.len() > 10);
        seen.iter()
            .all(|[blue, green, red, _]| *red > *blue.max(green) + 50)
    };
    assert!(is_red(&doc));
    doc.objects.push(area(3, hidden, 12));
    assert!(is_red(&doc));
}

/// A crop that leaves almost nothing of an area does not tell the colour of the few pixels that are left.
#[test]
fn what_is_left_of_an_area_after_a_crop_says_nothing() {
    let size = [400, 300];
    let hidden = [100.0, 200.0, 300.0, 264.0];
    // A corner of 7 x 7 pixels, and one of 8 x 8.
    for (side, is_known) in [(7, false), (8, true)] {
        let crop = Crop {
            centre: [f64::from(100 + side) / 2.0, f64::from(200 + side) / 2.0],
            size: [100 + side, 200 + side],
        };
        let mut doc = geometry(0, false, 0, Some(crop));
        doc.objects = vec![area(1, hidden, 1)];
        let seen = |colour: [u8; 4]| {
            let source = Source::new(colour.repeat(400 * 300), size, false).unwrap();
            colours(&saved(&source, &doc).0, &doc, size, hidden)
        };
        let is_same = seen([200, 30, 30, 255]) == seen([30, 30, 200, 255]);
        assert_eq!(is_same, !is_known);
    }
}

/// How much is seen through what is hidden would have its shape, so the blocks let nothing through.
#[test]
fn what_is_transparent_is_covered_too() {
    let size = [320, 80];
    let hidden = [0, 0, 320, 64];
    // Letters that are only alpha, over a colour that is not seen.
    let letters = page([320, 80], &["AB 123"], 50, [0x000000, 0xFFFFFF]);
    let clear = |pixels: &[u8]| -> Vec<u8> {
        let all = pixels.as_chunks::<4>().0.iter();
        all.flat_map(|pixel| match pixel[0] {
            0 => [255, 255, 0, 0],
            alpha => [10, 20, 200, alpha],
        })
        .collect()
    };
    let pixels = clear(&letters);
    let stirred = stirred(&pixels, size[0], hidden);
    let doc = EditDoc {
        objects: vec![area(1, hidden.map(f64::from), 1)],
        ..EditDoc::default()
    };
    let [one, other] = [pixels, stirred].map(|pixels| {
        let source = Source::new(pixels, size, true).unwrap();
        let (saved, _) = saved(&source, &doc);
        // Out of it, all stays.
        assert_eq!(colour_at(&saved, size, [1.0, 70.0])[3], 0);
        seen(&source, &doc, hidden)
    });
    assert!(one == other);
    // The colour is that of the letters, and not the one that nobody saw.
    let is_right =
        |[blue, green, red, alpha]: &[u8; 4]| *alpha == 255 && *red > *blue.max(green) + 50;
    assert!(one.iter().all(is_right));
    // Where there is nothing at all, they are grey.
    let source = Source::new([90, 0, 250, 0].repeat(320 * 80), size, true).unwrap();
    let grey = seen(&source, &doc, hidden);
    assert!(grey.iter().all(|pixel| pixel[3] == 255
        && pixel[..3].iter().all(|level| level.abs_diff(128) < 40)));
}

/// The blocks of an area do not change when it moves, grows, or is done again after undoing it: only its tone does.
#[test]
fn the_blocks_stay_while_an_area_is_moved_and_resized() {
    let size = [600, 300];
    let source = Source::new([90, 120, 150, 255].repeat(600 * 300), size, false).unwrap();
    let of = |hidden: [u32; 4]| {
        let doc = EditDoc {
            objects: vec![area(1, hidden.map(f64::from), 10)],
            ..EditDoc::default()
        };
        // The part that all of them have.
        let [left, top, ..] = hidden;
        seen(&source, &doc, [left, top, left + 200, top + 100])
    };
    let first = of([10, 10, 230, 110]);
    assert!(first == of([10, 10, 230, 110]));
    assert!(first == of([300, 150, 520, 250]));
    assert!(first == of([10, 10, 480, 110]));
}

/// What is seen at any zoom, in haste or not, is what is saved, also of an area that is too large to look at all of it.
#[test]
fn no_preview_shows_other_blocks_than_the_file() {
    let size = [1600, 1200];
    let pixels = noise(size);
    let source = Source::new(&pixels[..], size, false)
        .unwrap()
        .with_smaller()
        .unwrap();
    // As who saves has it.
    let plain = Source::new(&pixels[..], size, false).unwrap();
    for (tilt, hidden) in [
        (0, [200.0, 160.0, 1000.0, 760.0]),
        (60, [200.0, 160.0, 1000.0, 760.0]),
        (0, [20.0, 20.0, 1580.0, 1180.0]),
        (60, [20.0, 20.0, 1580.0, 1180.0]),
    ] {
        let mut doc = geometry(0, false, tilt, None);
        doc.adjust = Adjust {
            brightness: 10,
            ..Adjust::default()
        };
        doc.objects = vec![area(1, hidden, 10)];
        let whole = doc.size(size);
        let (file, _) = saved(&plain, &doc);
        let blocks = colours(&file, &doc, size, hidden);
        assert!(blocks.len() > 10);
        let over = over(&doc);
        let mut painter = Painter::new().unwrap();
        for (out, is_rough) in [
            (whole, true),
            (whole.map(|side| side / 3), false),
            (whole.map(|side| side / 3), true),
            (whole.map(|side| side * 3 / 2), false),
        ] {
            let part_of_it = Part {
                geometry: doc.geometry,
                shown: Shown::Result,
                drawing: Drawing::whole(whole, out),
                is_rough,
            };
            let mixed = Mixed::draw(&source, &part_of_it, &mut painter, &|| true).unwrap();
            let look = Look {
                geometry: doc.geometry,
                shown: Shown::Result,
                adjust: doc.adjust,
            };
            let mut mosaics = Mosaics::default();
            let is_done = mosaics.follow(&source, &look, &over, &mut painter, &|| true);
            assert!(is_done.unwrap());
            let mut mixed = mixed.unwrap();
            mixed.change_colours(doc.adjust);
            let mixed = mixed.cover(&over, 0..1, &mosaics, &mut painter, &|| true);
            let bytes = mixed.unwrap().unwrap().into_bytes();
            let bytes = part(&bytes, out[0] + 2, [1, 1, out[0], out[1]]);
            let affine = doc.geometry.result(size).affine.inverse();
            for (number, pixel) in bytes.as_chunks::<4>().0.iter().enumerate() {
                let at = [number % out[0] as usize, number / out[0] as usize];
                let at = [0, 1].map(|axis| {
                    (at[axis] as f64 + 0.5) * f64::from(whole[axis]) / f64::from(out[axis])
                });
                let [x, y] = affine.apply(at);
                if (hidden[0]..hidden[2]).contains(&x) && (hidden[1]..hidden[3]).contains(&y) {
                    assert!(blocks.contains(pixel), "{tilt} {out:?} {pixel:?}");
                }
            }
        }
    }
}

/// What is known is not worked out again, unless something that matters has changed.
#[test]
fn a_tone_is_kept_until_something_below_them_changes() {
    let size = [600, 400];
    let source = Source::new(noise(size), size, false).unwrap();
    let shape = |id, left| Object {
        id,
        placement: Affine::shift([left, 50.0]),
        kind: Kind::Shape(Shape {
            figure: Figure::Rectangle,
            ends: [[0.0; 2], [50.0, 50.0]],
            is_solid: true,
            colour: 0xE5383B,
            opacity: 100,
            thickness: 8,
        }),
    };
    let mut doc = EditDoc {
        objects: vec![shape(1, 500.0), area(2, [50.0, 50.0, 250.0, 250.0], 5)],
        ..EditDoc::default()
    };
    let mut painter = Painter::new().unwrap();
    let mut mosaics = Mosaics::default();
    let mut works = |doc: &EditDoc| {
        let look = Look {
            geometry: doc.geometry,
            shown: Shown::Result,
            adjust: doc.adjust,
        };
        let asked = Cell::new(false);
        let is_needed = || {
            asked.set(true);
            true
        };
        let done = mosaics.follow(&source, &look, &over(doc), &mut painter, &is_needed);
        assert!(done.unwrap());
        asked.get()
    };
    assert!(works(&doc) && !works(&doc));
    // Far from it, and over it.
    doc.objects[0] = shape(1, 450.0);
    doc.objects.push(shape(3, 100.0));
    assert!(!works(&doc));
    doc.objects[0] = shape(1, 200.0);
    assert!(works(&doc) && !works(&doc));
    // Other blocks hide the same.
    doc.objects[1] = area(2, [50.0, 50.0, 250.0, 250.0], 9);
    assert!(!works(&doc));
    doc.adjust.contrast = 5;
    assert!(works(&doc));
    doc.geometry.turn(1);
    assert!(works(&doc) && !works(&doc));
}
