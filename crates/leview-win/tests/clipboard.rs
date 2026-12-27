//! The clipboard of Windows, but not the one of the user: each window station has its own, and this program moves to a
//! new one before it touches anything. That is why it has only one test.
#![expect(
    clippy::unwrap_used,
    reason = "clippy only allows it inside the tests, not in what they share"
)]
#![allow(
    unsafe_code,
    reason = "Rust has no other way to reach the clipboard and its window station"
)]

use std::ffi::c_void;
use std::path::PathBuf;
use std::{io, slice};

use leview_win::clipboard::{self, Picture};
use windows::Win32::Foundation::{GENERIC_ALL, HANDLE, HGLOBAL};
use windows::Win32::System::DataExchange::{
    CloseClipboard, EnumClipboardFormats, GetClipboardData, GetClipboardFormatNameW, OpenClipboard,
};
use windows::Win32::System::Memory::{GlobalLock, GlobalSize, GlobalUnlock};
use windows::Win32::System::StationsAndDesktops::{
    CreateDesktopW, CreateWindowStationW, DESKTOP_CONTROL_FLAGS, GetProcessWindowStation,
    GetUserObjectInformationW, SetProcessWindowStation, UOI_NAME,
};
use windows::Win32::UI::Shell::{DragQueryFileW, HDROP};
use windows::core::{PCWSTR, w};

fn station_name() -> String {
    let mut name = [0_u16; 256];
    // SAFETY: Windows writes in `name` up to its length.
    unsafe {
        let station = GetProcessWindowStation().unwrap();
        GetUserObjectInformationW(
            HANDLE(station.0),
            UOI_NAME,
            Some(name.as_mut_ptr().cast()),
            size_of_val(&name) as u32,
            None,
        )
        .unwrap();
    }
    let end = name.iter().position(|unit| *unit == 0).unwrap();
    String::from_utf16_lossy(&name[..end])
}

/// Leaves this program out of the desktop of the user.
fn move_away() {
    // SAFETY: the station and its desktop last as long as this program, which has no windows yet. The threads that start
    // after this have that desktop.
    unsafe {
        let station = CreateWindowStationW(PCWSTR::null(), 0, GENERIC_ALL.0, None).unwrap();
        SetProcessWindowStation(station).unwrap();
        CreateDesktopW(
            w!("leview-test"),
            PCWSTR::null(),
            None,
            DESKTOP_CONTROL_FLAGS::default(),
            GENERIC_ALL.0,
            None,
        )
        .unwrap();
    }
}

fn bytes_of(memory: HANDLE) -> Vec<u8> {
    let memory = HGLOBAL(memory.0);
    // SAFETY: the clipboard is open, so nobody changes it.
    unsafe {
        let start: *const c_void = GlobalLock(memory);
        let bytes = slice::from_raw_parts(start.cast(), GlobalSize(memory)).to_vec();
        let _ = GlobalUnlock(memory);
        bytes
    }
}

/// The formats of the clipboard in order, by name or number, with what each one has.
fn contents() -> Vec<(String, Vec<u8>)> {
    let mut all = Vec::new();
    // SAFETY: the clipboard is open meanwhile, and Windows writes in `name` up to its length.
    unsafe {
        OpenClipboard(None).unwrap();
        let mut format = 0;
        loop {
            format = EnumClipboardFormats(format);
            if format == 0 {
                break;
            }
            let mut name = [0_u16; 64];
            let length = GetClipboardFormatNameW(format, &mut name);
            let name = match length {
                0 => format.to_string(),
                length => String::from_utf16_lossy(&name[..length as usize]),
            };
            // Those that Windows makes from others may not be memory.
            let is_ours = ["PNG", "8", "15", "Preferred DropEffect"].contains(&name.as_str());
            if is_ours {
                all.push((name, bytes_of(GetClipboardData(format).unwrap())));
            }
        }
        CloseClipboard().unwrap();
    }
    all
}

/// The files that the clipboard has, as File Explorer reads them.
fn files() -> Vec<String> {
    // SAFETY: the clipboard is open meanwhile.
    unsafe {
        OpenClipboard(None).unwrap();
        let list = HDROP(GetClipboardData(15).unwrap().0);
        let count = DragQueryFileW(list, u32::MAX, None);
        let files = (0..count)
            .map(|number| {
                let mut path = [0; 512];
                let length = DragQueryFileW(list, number, Some(&mut path));
                String::from_utf16_lossy(&path[..length as usize])
            })
            .collect();
        CloseClipboard().unwrap();
        files
    }
}

#[test]
fn a_file_and_its_picture_replace_what_there_was() {
    let before = station_name();
    move_away();
    assert_ne!(station_name(), before, "it is still where the user is");
    assert_ne!(station_name(), "WinSta0");

    let path = r"C:\Fotos\Año nuevo 日本.png";
    let picture = Picture {
        size: [1, 1],
        rgba: vec![1, 2, 3, 255],
        png: b"any bytes".to_vec(),
    };
    clipboard::copy(PathBuf::from(path), Some(picture)).unwrap();
    let all = contents();
    let names: Vec<_> = all.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["PNG", "8", "15", "Preferred DropEffect"]);
    assert!(all[0].1.starts_with(b"any bytes"));
    assert_eq!(all[1].1[40..43], [3, 2, 1]);
    assert_eq!(all[3].1[..4], [1, 0, 0, 0]);
    assert_eq!(files(), [path]);

    // Without a picture, nothing is left of the one before.
    clipboard::copy(PathBuf::from(r"C:\song.mp3"), None).unwrap();
    let all = contents();
    let names: Vec<_> = all.iter().map(|(name, _)| name.as_str()).collect();
    assert_eq!(names, ["15", "Preferred DropEffect"]);
    assert_eq!(files(), [r"C:\song.mp3"]);

    // While another one has it, it waits a little and says so.
    // SAFETY: this thread opens and closes it.
    unsafe { OpenClipboard(None).unwrap() };
    let busy = clipboard::copy(PathBuf::from(r"C:\other.mp3"), None).unwrap_err();
    // SAFETY: the same.
    unsafe { CloseClipboard().unwrap() };
    assert_eq!(busy.kind(), io::ErrorKind::ResourceBusy);
    assert_eq!(files(), [r"C:\song.mp3"]);
}
