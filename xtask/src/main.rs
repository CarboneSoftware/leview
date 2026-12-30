//! Developer commands of Leview. Run them with `cargo xtask <command>`.

mod bench;
mod check;
mod cuts;
mod dist;
mod doctor;
mod download;
mod fetch_native;
mod fixtures;
mod folders;
mod heif;
mod icon;
mod info;
mod licences;
mod pictures;
mod release;
mod songs;
mod teletext;
mod tracks;
mod trial;
mod vcpkg;
mod videos;

use std::path::PathBuf;
use std::process::ExitCode;

use release::Options;

const HELP: &str = "\
Commands:
  cargo xtask doctor            Check that the tools are installed. Installs nothing
  cargo xtask check [--no-e2e]  Format, clippy, tests and end-to-end tests
  cargo xtask bench all         Every limit of speed, memory, size and playback, in one table. Builds the
                                installer and opens windows for ten minutes
  cargo xtask bench image       Time and memory of an image of 12 megapixels. Opens windows
  cargo xtask bench video       First frame, dropped frames and memory of a 1080p video. Opens windows
  cargo xtask bench audio       First sound of a song, and memory while it plays. Opens windows
  cargo xtask bench browse      Time to go to the next image of 12 megapixels. Opens windows
  cargo xtask bench controls    Time that a window takes to answer while it opens, saves and plays. Opens windows
  cargo xtask bench edit        Time until an image of 12 megapixels follows a slider. Opens windows
  cargo xtask bench preview     Time of the picture over the timeline, and frames dropped by it. Opens windows
  cargo xtask bench background  Time of an image of 12 megapixels with Leview closed and in the background, and what it
                                takes while it waits. Not in `all`. Opens windows
  cargo xtask fetch-native      Download libmpv and FFmpeg, place them beside the program, and build libheif
  cargo xtask fixtures          Make and download the sample files of the tests
  cargo xtask icon              Make the .ico of the application from its SVG
  cargo xtask licences          List what others made and check that its licences are allowed
  cargo xtask dist              Build the installer in target/dist. Installs nothing
  cargo xtask update-trial      Build two versions to test the updates, in target/update-trial. Installs nothing
  cargo xtask release <version> [--dry-run [--no-e2e]]
                                Check, build, sign and publish a version, after asking. With --dry-run it
                                does not sign or publish: it says what it would do";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["doctor"] => doctor::run(),
        ["check"] => check::run(true),
        ["check", "--no-e2e"] => check::run(false),
        ["bench", scenario] => bench::run(scenario),
        ["fetch-native"] => fetch_native::run(),
        ["fixtures"] => fixtures::run(),
        ["icon"] => icon::run(),
        ["licences"] => licences::run(false),
        ["dist"] => dist::run(),
        ["update-trial"] => trial::run(),
        ["release", version, options @ ..] if !version.starts_with('-') => {
            let options = match options {
                [] => Options {
                    is_rehearsal: false,
                    end_to_end: true,
                },
                ["--dry-run"] => Options {
                    is_rehearsal: true,
                    end_to_end: true,
                },
                // Only here: what is published has passed every check.
                ["--dry-run", "--no-e2e"] => Options {
                    is_rehearsal: true,
                    end_to_end: false,
                },
                _ => return help(),
            };
            release::run(version, &options)
        }
        _ => return help(),
    };
    match result {
        Ok(()) => ExitCode::SUCCESS,
        Err(error) => {
            eprintln!("\nError: {error:#}");
            ExitCode::FAILURE
        }
    }
}

fn help() -> ExitCode {
    eprintln!("{HELP}");
    ExitCode::FAILURE
}

/// The root of the repository, whatever folder the command runs from.
fn root() -> PathBuf {
    let mut root = PathBuf::from(env!("CARGO_MANIFEST_DIR"));
    root.pop();
    root
}
