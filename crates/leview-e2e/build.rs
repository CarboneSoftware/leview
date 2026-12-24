//! The tests must see real pixels on a scaled screen, which Windows decides by the manifest.

fn main() {
    println!("cargo::rerun-if-changed=e2e.manifest");
    let folder = std::env::var("CARGO_MANIFEST_DIR").unwrap_or_default();
    println!("cargo::rustc-link-arg-tests=/MANIFEST:EMBED");
    println!("cargo::rustc-link-arg-tests=/MANIFESTINPUT:{folder}/e2e.manifest");
}
