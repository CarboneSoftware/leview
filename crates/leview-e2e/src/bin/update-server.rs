//! `cargo run --release -p leview-e2e --bin update-server -- [case] [installer]`: offers an update from this computer to a Leview that
//! was made with `cargo xtask update-trial`, until Ctrl+C.

use std::env;
use std::path::PathBuf;
use std::thread::sleep;
use std::time::Duration;

use anyhow::{Context, bail};
use leview_e2e::updates::{ADDRESS, Case, KEY, UpdateServer, trial_installers};

fn main() -> anyhow::Result<()> {
    let mut arguments = env::args_os().skip(1);
    let case = arguments
        .next()
        .map(|case| case.to_string_lossy().into_owned());
    let Some(case) = case.as_deref().map_or(Some(Case::Good), Case::named) else {
        let names = Case::ALL.map(|(name, _)| name).join(", ");
        bail!("the cases are {names}");
    };
    let installer = match arguments.next() {
        Some(installer) => PathBuf::from(installer),
        None => trial_installers()?
            .pop()
            .context("run cargo xtask update-trial first")?,
    };
    let server = UpdateServer::start(&installer, case)?;
    println!("Offers {} ({case:?}).", installer.display());
    println!("In the PowerShell that starts Leview, with a data folder that is not yours:\n");
    println!("  $env:LEVIEW_DATA_DIR = \"$env:TEMP\\leview-update-trial\"");
    println!("  $env:{ADDRESS} = \"{}\"", server.address);
    println!("  $env:{KEY} = \"{}\"", server.key);
    println!("\nWhat it is asked for:");
    let mut told = 0;
    loop {
        for request in server.asked().into_iter().skip(told) {
            told += 1;
            println!("\n{request}");
        }
        sleep(Duration::from_millis(200));
    }
}
