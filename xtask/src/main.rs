//! Developer commands of Leview. Run them with `cargo xtask <command>`.

mod bench;
mod check;
mod doctor;
mod download;
mod fetch_native;
mod fixtures;
mod folders;
mod icon;
mod licences;
mod songs;
mod videos;

use std::path::PathBuf;
use std::process::ExitCode;

const HELP: &str = "\
Commands:
  cargo xtask doctor            Check that the tools are installed. Installs nothing
  cargo xtask check [--no-e2e]  Format, clippy, tests and end-to-end tests
  cargo xtask bench image       Time and memory of an image of 12 megapixels. Opens windows
  cargo xtask bench video       First frame, dropped frames and memory of a 1080p video. Opens windows
  cargo xtask bench audio       First sound of a song, and memory while it plays. Opens windows
  cargo xtask bench browse      Time to go to the next image of 12 megapixels. Opens windows
  cargo xtask fetch-native      Download libmpv and FFmpeg, and place them beside the program
  cargo xtask fixtures          Make and download the sample files of the tests
  cargo xtask icon              Make the .ico of the application from its SVG
  cargo xtask licences          List what others made and check that its licences are allowed";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["doctor"] => doctor::run(),
        ["check"] => check::run(true),
        ["check", "--no-e2e"] => check::run(false),
        ["bench", "image"] => bench::image(),
        ["bench", "video"] => bench::video(),
        ["bench", "audio"] => bench::audio(),
        ["bench", "browse"] => bench::browse(),
        ["fetch-native"] => fetch_native::run(),
        ["fixtures"] => fixtures::run(),
        ["icon"] => icon::run(),
        ["licences"] => licences::run(false),
        _ => {
            eprintln!("{HELP}");
            return ExitCode::FAILURE;
        }
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("\nError: {error:#}");
            ExitCode::FAILURE
        }
    }
}

/// The root of the repository, whatever folder the command runs from.
fn root() -> PathBuf {
    let mut root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    root.pop();
    root
}
