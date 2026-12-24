//! Developer commands of Leview. Run them with `cargo xtask <command>`.

mod check;
mod doctor;
mod icon;

use std::path::PathBuf;
use std::process::ExitCode;

const HELP: &str = "\
Commands:
  cargo xtask doctor            Check that the tools are installed. Installs nothing
  cargo xtask check [--no-e2e]  Format, clippy, tests and end-to-end tests
  cargo xtask icon              Make the .ico of the application from its SVG";

fn main() -> ExitCode {
    let args: Vec<String> = std::env::args().skip(1).collect();
    let args: Vec<&str> = args.iter().map(String::as_str).collect();
    let result = match args.as_slice() {
        ["doctor"] => doctor::run(),
        ["check"] => check::run(true),
        ["check", "--no-e2e"] => check::run(false),
        ["icon"] => icon::run(),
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
