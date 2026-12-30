//! Takes the pictures of the README, with files made here: `cargo test -p leview-e2e --test pictures -- --ignored`.
//!
//! No picture shows a folder, a name or the desktop of whoever takes them. Look at them before they are published.

#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]

use std::path::{Path, PathBuf};
use std::process::Command;
use std::thread::sleep;
use std::time::Duration;
use std::{array, fs};

use image::{Rgb, RgbImage, Rgba, RgbaImage};
use leview_e2e::{Leview, Picture};
use leview_win::recycle::TrialFolder;
use leview_win::window::main_screen;
use uiautomation::patterns::UIRangeValuePattern;

/// Of each window, in design pixels.
const SIZE: [f64; 2] = [1000.0, 680.0];
/// Of the corners that Windows rounds, in design pixels.
const CORNER: f64 = 8.0;
const SETTINGS: &str = r#"{"version":1,"background":false,"volume":0,"default_app_offer_done":true,"update_check":false,"theme":"dark","language":"en"}"#;

fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn mix(from: [f32; 3], to: [f32; 3], part: f32) -> [f32; 3] {
    array::from_fn(|channel| from[channel] + (to[channel] - from[channel]) * part.clamp(0.0, 1.0))
}

/// A sunset over some hills, made of sums. `hue` is how late it is.
fn landscape([width, height]: [u32; 2], hue: f32) -> RgbImage {
    let (wide, high) = (width as f32, height as f32);
    let sky = [
        mix([42.0, 62.0, 122.0], [58.0, 34.0, 92.0], hue),
        [250.0, 172.0, 116.0],
    ];
    let sun = [0.68, 0.47];
    RgbImage::from_fn(width, height, |x, y| {
        // The colours change so little that without this they would make stripes.
        let grain = (x * 5 + y * 3) % 8;
        let (x, y) = (x as f32 / wide, y as f32 / high);
        let mut colour = mix(sky[0], sky[1], y * 1.6);
        let far = ((x - sun[0]) * wide / high).hypot(y - sun[1]);
        colour = mix([255.0, 236.0, 190.0], colour, (far - 0.06) * 160.0);
        colour = mix(mix(colour, [255.0, 214.0, 150.0], 0.5), colour, far * 2.6);
        for (place, hill) in [
            [118.0, 86.0, 124.0],
            [78.0, 62.0, 108.0],
            [44.0, 42.0, 82.0],
            [22.0, 26.0, 52.0],
        ]
        .into_iter()
        .enumerate()
        {
            let place = place as f32;
            let wave = |times: f32, tall: f32| (x * times + place * 2.3 + hue * 4.0).sin() * tall;
            let top = 0.56 + place * 0.1 + wave(5.0, 0.045) + wave(13.0, 0.014) + wave(31.0, 0.004);
            colour = mix(colour, hill, (y - top) * high / 2.0);
        }
        Rgb(colour.map(|value| (value + grain as f32 / 8.0) as u8))
    })
}

/// Saves what is seen of the window, without the border that Windows leaves around it, where the desktop would be seen.
fn take(leview: &Leview, name: &str) {
    // The tooltips and the movements end.
    sleep(Duration::from_millis(1_200));
    let window = leview.window().unwrap();
    let whole = window.get_bounding_rectangle().unwrap();
    let close = leview.find("window-close").unwrap();
    let close = close.get_bounding_rectangle().unwrap();
    let border = u32::try_from(whole.get_right() - close.get_right()).unwrap();
    // Two more, for the line of Windows around it and what is seen through it.
    let border = border + 2;
    let picture = Picture::of(&window).unwrap();
    let [width, height] = picture.size();
    let size = [width - 2 * border, height - border - 2];
    let corner = CORNER * f64::from(main_screen().unwrap().scale);
    let seen = RgbaImage::from_fn(size[0], size[1], |x, y| {
        let away = |at: u32, side: u32| {
            let at = f64::from(at) + 0.5;
            (corner - at).max(at - (f64::from(side) - corner)).max(0.0)
        };
        let is_outside = away(x, size[0]).hypot(away(y, size[1])) > corner - 1.0;
        let [r, g, b] = picture.at(x + border, y + 2).unwrap();
        Rgba([r, g, b, if is_outside { 0 } else { 255 }])
    });
    let folder = root().join("pictures");
    fs::create_dir_all(&folder).unwrap();
    seen.save(folder.join(name)).unwrap();
}

fn open(path: &Path) -> Leview {
    open_with(path, SETTINGS)
}

fn open_with(path: &Path, settings: &str) -> Leview {
    let leview = Leview::start_with_settings(&[path], settings).unwrap();
    leview.resize(SIZE[0], SIZE[1]).unwrap();
    leview
}

fn set(leview: &Leview, id: &str, value: f64) {
    let slider = leview.find(id).unwrap();
    let slider = slider.get_pattern::<UIRangeValuePattern>().unwrap();
    slider.set_value(value).unwrap();
}

/// Stops at a second. Only then does it have a volume, so nobody hears it. No control is left with the focus or the pointer.
fn stop_at(leview: &Leview, second: f64) {
    leview.find("timeline").unwrap();
    // After a key, the slider would have the ring of the focus.
    leview.invoke("play").unwrap();
    set(leview, "timeline", second);
    set(leview, "volume", 60.0);
}

/// Takes nothing but the pictures, so it is not one of the checks.
#[test]
#[ignore = "it writes the pictures of the README"]
fn the_readme_has_pictures() {
    let folder = TrialFolder::new("e2e-pictures").unwrap();
    let path = |name: &str| folder.path().join(name);
    for (place, name) in ["Coast.jpg", "Hills.jpg", "Valley.jpg"].iter().enumerate() {
        let image = landscape([2400, 1500], place as f32 / 2.0);
        image.save(path(name)).unwrap();
    }

    let leview = open(&path("Hills.jpg"));
    leview.find("zoom-level").unwrap();
    take(&leview, "image.png");
    leview.press("e").unwrap();
    leview.find("crop-frame").unwrap();
    leview.click("crop-16-9").unwrap();
    take(&leview, "edit.png");
    drop(leview);

    let light = SETTINGS.replace("dark", "light");
    let leview = open_with(&path("Coast.jpg"), &light);
    leview.find("zoom-level").unwrap();
    leview.press("e").unwrap();
    leview.toggle("tool-adjust").unwrap();
    set(&leview, "adjust-brightness", 12.0);
    set(&leview, "adjust-saturation", 30.0);
    take(&leview, "adjust.png");
    drop(leview);

    // A slow walk over the hills.
    let film = path("Sunset.mp4");
    let made = Command::new(root().join("target/release/ffmpeg.exe"))
        .args(["-v", "error", "-loop", "1", "-framerate", "30", "-i"])
        .arg(path("Valley.jpg"))
        .args([
            "-vf",
            "scale=2400:-2,crop=1920:1080:t*4:200",
            "-t",
            "90",
            "-pix_fmt",
            "yuv420p",
        ])
        .arg(&film)
        .status()
        .unwrap();
    assert!(made.success());
    let leview = open(&film);
    stop_at(&leview, 34.0);
    take(&leview, "video.png");
    leview.press("e").unwrap();
    set(&leview, "trim-start", 18.0);
    set(&leview, "trim-end", 61.0);
    take(&leview, "trim.png");
    drop(leview);

    // The songs of the samples, with a cover that is nicer to see than their test card.
    let songs = folder.path().join("songs");
    fs::create_dir(&songs).unwrap();
    for song in fs::read_dir(root().join("target/fixtures/music")).unwrap() {
        let song = song.unwrap().path();
        let name = song.file_name().unwrap().to_str().unwrap();
        if name.starts_with(char::is_numeric) {
            fs::copy(&song, songs.join(name)).unwrap();
        }
    }
    let name = "02 Sal en las ventanas.flac";
    let cover = path("Cover.jpg");
    landscape([900, 900], 0.8).save(&cover).unwrap();
    let made = Command::new(root().join("target/release/ffmpeg.exe"))
        .args(["-v", "error", "-y", "-i"])
        .arg(root().join("target/fixtures/music").join(name))
        .arg("-i")
        .arg(&cover)
        .args(["-map", "0:a", "-map", "1:v", "-c", "copy"])
        .args(["-disposition:v", "attached_pic"])
        .arg(songs.join(name))
        .status()
        .unwrap();
    assert!(made.success());
    let leview = open(&songs.join(name));
    stop_at(&leview, 2.0);
    leview.toggle("show-queue").unwrap();
    leview.find("queue").unwrap();
    take(&leview, "music.png");
}
