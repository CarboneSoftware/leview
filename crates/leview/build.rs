//! Puts the icon, the properties and the manifest into `leview.exe`, and says which version it is.

use std::{env, io};

use winresource::{VersionInfo, WindowsResource};

/// Another version for the end-to-end tests of the updates, which need two. It is of no use without the feature `e2e`.
const E2E_VERSION: &str = "LEVIEW_E2E_VERSION";

fn main() -> io::Result<()> {
    println!("cargo::rerun-if-changed=assets/icon/leview.ico");
    println!("cargo::rerun-if-changed=leview.manifest");
    println!("cargo::rerun-if-env-changed={E2E_VERSION}");
    let version = version()?;
    println!("cargo::rustc-env=LEVIEW_VERSION={version}");
    let [major, minor, patch] = numbers(&version)?;
    // Windows shows it for the program, and the one that the updates are tested with is another one.
    let name = if env::var_os("CARGO_FEATURE_E2E").is_some() {
        "Leview update trial"
    } else {
        "Leview"
    };
    let number = major << 48 | minor << 32 | patch << 16;
    WindowsResource::new()
        // GPUI looks for the icon of its windows under this number.
        .set_icon_with_id("assets/icon/leview.ico", "1")
        .set_manifest_file("leview.manifest")
        .set("CompanyName", "Servaltek")
        .set("ProductName", name)
        .set("FileDescription", name)
        .set("LegalCopyright", "© 2026 Servaltek. GPL-3.0-or-later")
        .set("OriginalFilename", "leview.exe")
        .set("InternalName", "leview")
        .set("FileVersion", &version)
        .set("ProductVersion", &version)
        .set_version_info(VersionInfo::FILEVERSION, number)
        .set_version_info(VersionInfo::PRODUCTVERSION, number)
        .compile()
}

fn version() -> io::Result<String> {
    if env::var_os("CARGO_FEATURE_E2E").is_some()
        && let Ok(version) = env::var(E2E_VERSION)
    {
        return Ok(version);
    }
    env::var("CARGO_PKG_VERSION").map_err(io::Error::other)
}

fn numbers(version: &str) -> io::Result<[u64; 3]> {
    let numbers: Result<Vec<_>, _> = version.split('.').map(str::parse).collect();
    let numbers = numbers.map_err(io::Error::other)?;
    let wrong = |_| io::Error::other("a version has three numbers");
    numbers.try_into().map_err(wrong)
}
