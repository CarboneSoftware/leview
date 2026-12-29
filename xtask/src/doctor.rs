//! `cargo xtask doctor`: says which tools are missing and how to install them. It installs nothing.

use std::path::{Path, PathBuf};
use std::process::Command;

use anyhow::bail;

/// First build of Windows 11.
const WINDOWS_11: u32 = 22000;

pub const INNO_SETUP_INSTALL: &str = "winget install JRSoftware.InnoSetup";
pub const RSIGN_INSTALL: &str = "cargo install rsign2 --version 0.7.0 --locked";
pub const GITHUB_INSTALL: &str = "winget install GitHub.cli";

struct Tool {
    name: &'static str,
    /// The version found, or nothing if the tool is missing.
    version: Option<String>,
    install: &'static str,
}

pub fn run() -> anyhow::Result<()> {
    let sdk = windows_sdk();
    let tools = [
        Tool {
            name: "Windows 11",
            version: windows_build()
                .filter(|build| *build >= WINDOWS_11)
                .map(|build| format!("build {build}")),
            install: "Leview is built and tested only on Windows 11 x64",
        },
        Tool {
            name: "Git",
            // vcpkg comes with it.
            version: output("git", &["--version"]),
            install: "winget install Git.Git",
        },
        Tool {
            name: "Rust",
            // The version that rust-toolchain.toml asks for.
            version: output("rustc", &["--version"]),
            install: "winget install Rustlang.Rustup",
        },
        Tool {
            name: "rustfmt",
            version: output("cargo", &["fmt", "--version"]),
            install: "rustup component add rustfmt",
        },
        Tool {
            name: "Clippy",
            version: output("cargo", &["clippy", "--version"]),
            install: "rustup component add clippy",
        },
        Tool {
            name: "Visual C++ build tools",
            version: visual_cpp(),
            install: "winget install Microsoft.VisualStudio.BuildTools --override \
                      \"--passive --add Microsoft.VisualStudio.Workload.VCTools --includeRecommended\"",
        },
        Tool {
            name: "Windows SDK (rc.exe, fxc.exe)",
            version: sdk,
            install: "winget install Microsoft.WindowsSDK.10.0.26100",
        },
    ];

    let mut missing = 0;
    for tool in tools {
        match tool.version {
            Some(version) => println!("[ok]      {}: {version}", tool.name),
            None => {
                missing += 1;
                println!("[missing] {}\n          {}", tool.name, tool.install);
            }
        }
    }

    println!("\nOnly to build the installer and to publish it:");
    for (name, version, install) in [
        (
            "Inno Setup 6",
            inno_setup().map(|path| path.display().to_string()),
            INNO_SETUP_INSTALL,
        ),
        ("GitHub CLI", github(), GITHUB_INSTALL),
        ("rsign", rsign(), RSIGN_INSTALL),
    ] {
        match version {
            Some(version) => println!("[ok]      {name}: {version}"),
            None => println!("[absent]  {name}\n          {install}"),
        }
    }
    if missing > 0 {
        bail!("{missing} missing. Nothing was installed");
    }
    println!("\nNothing is missing to build Leview.");
    Ok(())
}

/// The compiler of the installer, for this user or for all of them.
pub fn inno_setup() -> Option<PathBuf> {
    let folders = [
        std::env::var_os("LOCALAPPDATA").map(|folder| Path::new(&folder).join("Programs")),
        program_files_x86(),
        std::env::var_os("ProgramFiles").map(PathBuf::from),
    ];
    folders
        .into_iter()
        .flatten()
        .map(|folder| folder.join(r"Inno Setup 6\ISCC.exe"))
        .find(|path| path.is_file())
}

pub fn github() -> Option<String> {
    output("gh", &["--version"])
}

pub fn rsign() -> Option<String> {
    output("rsign", &["--version"])
}

/// First line that a command prints, or nothing if it cannot run or fails.
fn output(program: impl AsRef<Path>, args: &[&str]) -> Option<String> {
    let output = Command::new(program.as_ref())
        .args(args)
        .current_dir(crate::root())
        .output()
        .ok()?;
    let text = String::from_utf8_lossy(&output.stdout);
    let line = text.lines().map(str::trim).find(|line| !line.is_empty())?;
    output.status.success().then(|| line.to_owned())
}

/// `ver` prints something like `Microsoft Windows [Version 10.0.26100.1]`, with "Version" translated.
fn windows_build() -> Option<u32> {
    parse_windows_build(&output("cmd", &["/c", "ver"])?)
}

fn parse_windows_build(text: &str) -> Option<u32> {
    let version = text.split_once("10.0.")?.1;
    version
        .split(|c: char| !c.is_ascii_digit())
        .next()?
        .parse()
        .ok()
}

/// Asks the Visual Studio installer, which is always in the same folder.
fn visual_cpp() -> Option<String> {
    let installer = program_files_x86()?.join(r"Microsoft Visual Studio\Installer\vswhere.exe");
    output(
        installer,
        &[
            "-latest",
            "-products",
            "*",
            "-requires",
            "Microsoft.VisualStudio.Component.VC.Tools.x86.x64",
            "-property",
            "installationVersion",
        ],
    )
}

/// The newest SDK that has the compilers of resources and shaders.
fn windows_sdk() -> Option<String> {
    let bin = program_files_x86()?.join(r"Windows Kits\10\bin");
    std::fs::read_dir(bin)
        .ok()?
        .filter_map(Result::ok)
        .filter(|entry| {
            ["rc.exe", "fxc.exe"]
                .iter()
                .all(|tool| entry.path().join("x64").join(tool).is_file())
        })
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|name| name.starts_with("10."))
        .max_by_key(|name| {
            name.split('.')
                .map(|part| part.parse().unwrap_or(0))
                .collect::<Vec<u32>>()
        })
}

fn program_files_x86() -> Option<PathBuf> {
    std::env::var_os("ProgramFiles(x86)").map(PathBuf::from)
}

#[cfg(test)]
mod tests {
    use super::parse_windows_build;

    #[test]
    fn the_build_is_read_in_any_language() {
        assert_eq!(
            parse_windows_build("Microsoft Windows [Version 10.0.26100.1]"),
            Some(26100)
        );
        assert_eq!(
            parse_windows_build("Microsoft Windows [Versión 10.0.22631.4]"),
            Some(22631)
        );
        assert_eq!(parse_windows_build("something else"), None);
    }
}
