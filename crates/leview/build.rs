//! Puts the icon, the properties and the manifest into `leview.exe`.

use std::io;

use winresource::WindowsResource;

fn main() -> io::Result<()> {
    println!("cargo::rerun-if-changed=assets/icon/leview.ico");
    println!("cargo::rerun-if-changed=leview.manifest");
    WindowsResource::new()
        // GPUI looks for the icon of its windows under this number.
        .set_icon_with_id("assets/icon/leview.ico", "1")
        .set_manifest_file("leview.manifest")
        .set("CompanyName", "Servaltek")
        .set("ProductName", "Leview")
        .set("FileDescription", "Leview")
        .set("LegalCopyright", "© 2026 Servaltek. GPL-3.0-or-later")
        .set("OriginalFilename", "leview.exe")
        .set("InternalName", "leview")
        .compile()
}
