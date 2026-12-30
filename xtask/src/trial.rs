//! `cargo xtask update-trial`: two versions of a Leview that can be updated from this computer, with their installers, to test
//! the updates by hand. They are not the ones of the users: they have the feature `e2e`, another name and another folder, and
//! they are not registered in Windows.

use std::fs;

use crate::dist::Build;

/// The one that is installed first, and the one that it finds.
const VERSIONS: [&str; 2] = ["1.0.0", "1.0.1"];

pub fn run() -> anyhow::Result<()> {
    let folder = crate::root().join("target").join("update-trial");
    fs::create_dir_all(&folder)?;
    // Those of another day, whatever their name was.
    for file in fs::read_dir(&folder)?.flatten() {
        let path = file.path();
        if path.extension().is_some_and(|extension| extension == "exe") {
            fs::remove_file(path)?;
        }
    }
    let mut installers = Vec::new();
    for version in VERSIONS {
        let build = Build {
            version,
            folder: folder.clone(),
            is_trial: true,
        };
        installers.push(build.make()?);
    }
    println!();
    for installer in installers {
        println!("{}", installer.display());
    }
    println!(
        "\nTo test them with nobody at the computer: cargo test -p leview-e2e --test updates -- --ignored --test-threads=1\n\
         By hand: cargo run --release -p leview-e2e --bin update-server"
    );
    Ok(())
}
