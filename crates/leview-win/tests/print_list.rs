//! Which programs of the makers of the printers are loaded. It is alone in its process, so that nobody else loads them.
#![allow(
    unsafe_code,
    clippy::unwrap_used,
    reason = "a test stops at what it does not expect"
)]

use leview_win::print::{describe, list};
use windows::Win32::Foundation::HMODULE;
use windows::Win32::System::ProcessStatus::{EnumProcessModules, GetModuleFileNameExW};
use windows::Win32::System::Threading::GetCurrentProcess;

/// The libraries of this process, by their paths.
fn libraries() -> Vec<String> {
    let mut all = [HMODULE::default(); 1024];
    let mut bytes = 0;
    // SAFETY: Windows writes only in the memory that it is given, whose size it knows.
    unsafe {
        let process = GetCurrentProcess();
        EnumProcessModules(
            process,
            all.as_mut_ptr(),
            size_of_val(&all) as u32,
            &mut bytes,
        )
        .unwrap();
        let count = bytes as usize / size_of::<HMODULE>();
        all[..count]
            .iter()
            .map(|library| {
                let mut path = [0; 1024];
                let length = GetModuleFileNameExW(Some(process), Some(*library), &mut path);
                String::from_utf16_lossy(&path[..length as usize]).to_lowercase()
            })
            .collect()
    }
}

#[test]
fn only_asking_a_printer_loads_its_driver() {
    let of_drivers = || {
        let mut found = libraries();
        found.retain(|path| path.contains(r"\spool\drivers\") || path.contains(r"\driverstore\"));
        found
    };
    let printers = list().unwrap();
    println!("after the list: {:?}", of_drivers());
    assert!(of_drivers().is_empty());
    let name = "Microsoft Print to PDF";
    if printers.iter().any(|printer| printer.name == name) {
        describe(name).unwrap();
        println!("after asking one: {:?}", of_drivers());
        assert!(!of_drivers().is_empty());
    }
}
