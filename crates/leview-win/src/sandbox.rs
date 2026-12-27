//! The AppContainer of the image worker: a process in it opens no file of the user, no address and nothing of other
//! programs (decision 0002). It works with what Leview hands to it, open. What it can still read is its own program,
//! the folder that Windows makes for it, and what Windows leaves to the most restricted applications: its libraries,
//! its fonts and a part of its registry.

use std::os::windows::ffi::OsStrExt;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, PoisonError};
use std::time::Duration;
use std::{fs, io, ptr, thread};

use windows::Win32::Foundation::{
    ERROR_ACCESS_DENIED, ERROR_ALREADY_EXISTS, ERROR_FILE_NOT_FOUND, HANDLE, HLOCAL, LocalFree,
};
use windows::Win32::Security::Authorization::{
    ConvertSidToStringSidW, EXPLICIT_ACCESS_W, GRANT_ACCESS, GetNamedSecurityInfoW, SE_FILE_OBJECT,
    SetEntriesInAclW, SetNamedSecurityInfoW, TRUSTEE_IS_SID, TRUSTEE_IS_USER, TRUSTEE_W,
};
use windows::Win32::Security::Isolation::{
    CreateAppContainerProfile, DeleteAppContainerProfile,
    DeriveAppContainerSidFromAppContainerName, GetAppContainerFolderPath,
};
use windows::Win32::Security::{
    ACL, DACL_SECURITY_INFORMATION, FreeSid, GetTokenInformation, NO_INHERITANCE,
    PSECURITY_DESCRIPTOR, PSID, SECURITY_CAPABILITIES, TOKEN_GROUPS, TOKEN_QUERY,
    TokenCapabilities, TokenIsAppContainer,
};
use windows::Win32::Storage::FileSystem::{FILE_GENERIC_EXECUTE, FILE_GENERIC_READ};
use windows::Win32::System::Com::CoTaskMemFree;
use windows::Win32::System::Threading::{
    OpenProcess, OpenProcessToken, PROCESS_QUERY_LIMITED_INFORMATION,
};
use windows::core::{HRESULT, PCWSTR, PWSTR};

use crate::wide;

/// The one of the Leview that the user has. Windows keeps it by this name, so it never changes.
const NAME: &str = "Servaltek.Leview.ImageWorker";
/// The one of a Leview with a data folder of its own, such as those of the tests.
const TEST_NAME: &str = "Servaltek.Leview.Test";

/// A place where a process can run without reaching anything. It has no capabilities.
#[derive(Clone, Copy, Debug)]
pub struct Sandbox {
    name: &'static str,
}

impl Sandbox {
    /// The one of the user, or that of the tests for a Leview that does not use the data of the user.
    pub fn new(is_of_user: bool) -> Self {
        Self {
            name: if is_of_user { NAME } else { TEST_NAME },
        }
    }

    /// Writes it down in Windows, if it is not there, and lets it read and run `program`: nothing else of its folder.
    /// It is needed the first time, and again when an update brings another program.
    pub fn prepare(self, program: &Path) -> io::Result<()> {
        let name = wide(self.name);
        let name = PCWSTR(name.as_ptr());
        let title = wide("Leview");
        let title = PCWSTR(title.as_ptr());
        // SAFETY: the three texts end with zero and live until the call returns.
        match unsafe { CreateAppContainerProfile(name, title, title, None) } {
            Ok(sid) => drop(Sid(sid)),
            Err(error) if error.code() == HRESULT::from_win32(ERROR_ALREADY_EXISTS.0) => {}
            Err(error) => return Err(error.into()),
        }
        allow(program, &self.sid()?)
    }

    /// Takes it out of Windows, with the folder that Windows made for it. It is not an error if it was not there.
    pub fn remove(self) -> io::Result<()> {
        let name = wide(self.name);
        // SAFETY: the text ends with zero and lives until the call returns.
        unsafe { DeleteAppContainerProfile(PCWSTR(name.as_ptr()))? };
        Ok(())
    }

    /// Whether Windows has it, which is when it keeps a folder for it.
    pub fn exists(self) -> io::Result<bool> {
        let mut text = PWSTR::null();
        let sid = self.sid()?;
        // SAFETY: the identifier lives until the calls return, and both texts are freed as they ask.
        unsafe {
            ConvertSidToStringSidW(sid.0, &mut text)?;
            let _text = Local(text.0.cast());
            match GetAppContainerFolderPath(PCWSTR(text.0)) {
                Ok(folder) => {
                    CoTaskMemFree(Some(folder.0.cast()));
                    Ok(true)
                }
                Err(error) if error.code() == HRESULT::from_win32(ERROR_FILE_NOT_FOUND.0) => {
                    Ok(false)
                }
                Err(error) => Err(error.into()),
            }
        }
    }

    /// Who a process in it is for Windows. It depends only on the name.
    pub(crate) fn sid(self) -> io::Result<Sid> {
        let name = wide(self.name);
        // SAFETY: the text ends with zero, and what it returns is ours.
        Ok(Sid(unsafe {
            DeriveAppContainerSidFromAppContainerName(PCWSTR(name.as_ptr()))?
        }))
    }
}

/// Whether a program could not start because Windows does not have its sandbox, or because it cannot read it.
pub(crate) fn is_missing(error: &io::Error) -> bool {
    [ERROR_FILE_NOT_FOUND, ERROR_ACCESS_DENIED]
        .map(|code| HRESULT::from_win32(code.0).0)
        .iter()
        .any(|code| error.raw_os_error() == Some(*code))
}

/// Who a sandbox is.
pub(crate) struct Sid(PSID);

impl Sid {
    /// What a new process gets to be in the sandbox. It is valid while this value lives.
    pub(crate) fn capabilities(&self) -> SECURITY_CAPABILITIES {
        SECURITY_CAPABILITIES {
            AppContainerSid: self.0,
            Capabilities: ptr::null_mut(),
            CapabilityCount: 0,
            Reserved: 0,
        }
    }
}

impl Drop for Sid {
    fn drop(&mut self) {
        // SAFETY: the function that made it says that it is freed so, and nobody else has it.
        unsafe { FreeSid(self.0) };
    }
}

/// Memory that a function of Windows asks to free with `LocalFree`.
struct Local(*mut std::ffi::c_void);

impl Drop for Local {
    fn drop(&mut self) {
        // SAFETY: it is of the function that wrote it here, and nobody else frees it.
        unsafe { LocalFree(Some(HLOCAL(self.0))) };
    }
}

/// Adds to the permissions of a file the one to read it and run it.
fn allow(file: &Path, who: &Sid) -> io::Result<()> {
    let mut path: Vec<u16> = file.as_os_str().encode_wide().chain([0]).collect();
    let mut before: *mut ACL = ptr::null_mut();
    let mut description = PSECURITY_DESCRIPTOR::default();
    // SAFETY: the path ends with zero, and the two places are ours. What is written in them is freed below.
    unsafe {
        GetNamedSecurityInfoW(
            PCWSTR(path.as_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(&mut before),
            None,
            &mut description,
        )
        .ok()?;
    }
    let _description = Local(description.0);
    if before.is_null() {
        // Without a list everyone can, and a list with only this one would leave out everyone else.
        return Ok(());
    }
    let more = EXPLICIT_ACCESS_W {
        grfAccessPermissions: FILE_GENERIC_READ.0 | FILE_GENERIC_EXECUTE.0,
        grfAccessMode: GRANT_ACCESS,
        grfInheritance: NO_INHERITANCE,
        Trustee: TRUSTEE_W {
            TrusteeForm: TRUSTEE_IS_SID,
            TrusteeType: TRUSTEE_IS_USER,
            // For this form, it is not a text.
            ptstrName: PWSTR(who.0.0.cast()),
            ..Default::default()
        },
    };
    let mut after: *mut ACL = ptr::null_mut();
    // SAFETY: the old list lives in the description, and the new one is freed below.
    unsafe { SetEntriesInAclW(Some(&[more]), Some(before), &mut after).ok()? };
    let _after = Local(after.cast());
    // SAFETY: the path ends with zero and the list has just been made.
    unsafe {
        SetNamedSecurityInfoW(
            PWSTR(path.as_mut_ptr()),
            SE_FILE_OBJECT,
            DACL_SECURITY_INFORMATION,
            None,
            None,
            Some(after),
            None,
        )
        .ok()?;
    }
    Ok(())
}

/// Whether a process is in a sandbox without any capability, for the tests.
pub fn is_confined(process: u32) -> io::Result<bool> {
    use std::os::windows::io::{AsRawHandle, FromRawHandle, OwnedHandle};

    let mut is_inside = 0_u32;
    // Room for the list with a few of them, aligned like it.
    let mut capabilities = [TOKEN_GROUPS::default(); 64];
    let mut written = 0;
    // SAFETY: new handles that nobody else owns, and places of ours with their sizes.
    unsafe {
        let process = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, false, process)?;
        let process = OwnedHandle::from_raw_handle(process.0);
        let mut token = HANDLE::default();
        OpenProcessToken(HANDLE(process.as_raw_handle()), TOKEN_QUERY, &mut token)?;
        let _token = OwnedHandle::from_raw_handle(token.0);
        GetTokenInformation(
            token,
            TokenIsAppContainer,
            Some((&raw mut is_inside).cast()),
            size_of_val(&is_inside) as u32,
            &mut written,
        )?;
        GetTokenInformation(
            token,
            TokenCapabilities,
            Some(capabilities.as_mut_ptr().cast()),
            size_of_val(&capabilities) as u32,
            &mut written,
        )?;
    }
    Ok(is_inside != 0 && capabilities[0].GroupCount == 0)
}

/// A copy of the program for the tests and `xtask bench`: the first image changes the permissions of the program, and
/// writes a profile in Windows. While there is one of these, the profile of the tests is there.
pub struct Trial {
    program: PathBuf,
}

static TRIALS: Mutex<usize> = Mutex::new(0);

impl Trial {
    /// The copy stays beside `original`, so that another trial of the same build finds it.
    pub fn of(original: &Path) -> io::Result<Self> {
        let mut trials = TRIALS.lock().unwrap_or_else(PoisonError::into_inner);
        let folder = original.with_file_name("trial");
        fs::create_dir_all(&folder)?;
        for library in ["libmpv-2.dll", "ffmpeg.exe", "ffprobe.exe"] {
            let (from, to) = (original.with_file_name(library), folder.join(library));
            if from.exists() && !is_same(&from, &to) {
                // It is large. Its permissions do not change.
                let _ = fs::remove_file(&to);
                fs::hard_link(from, to)?;
            }
        }
        let program = folder.join(original.file_name().unwrap_or_default());
        if !is_same(original, &program) {
            fs::copy(original, &program)?;
        }
        *trials += 1;
        Ok(Self { program })
    }

    pub fn program(&self) -> &Path {
        &self.program
    }
}

impl Drop for Trial {
    fn drop(&mut self) {
        let mut trials = TRIALS.lock().unwrap_or_else(PoisonError::into_inner);
        *trials -= 1;
        if *trials == 0 {
            // The last worker may be ending.
            for _ in 0..50 {
                if Sandbox::new(false).remove().is_ok() {
                    break;
                }
                thread::sleep(Duration::from_millis(20));
            }
        }
    }
}

/// Whether a file is a copy of the other. The copies of Windows keep the time.
fn is_same(one: &Path, other: &Path) -> bool {
    let mark = |path: &Path| {
        let file = fs::metadata(path).ok()?;
        Some((file.len(), file.modified().ok()?))
    };
    mark(one).is_some_and(|one| mark(other) == Some(one))
}

#[cfg(test)]
mod tests;
