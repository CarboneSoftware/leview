//! Job objects: Windows ends the processes of a job when its last handle closes, even if Leview crashes.

use std::os::windows::io::{AsHandle, BorrowedHandle, FromRawHandle, OwnedHandle};
use std::{io, mem};

use windows::Win32::System::JobObjects::{
    CreateJobObjectW, JOB_OBJECT_LIMIT, JOB_OBJECT_LIMIT_ACTIVE_PROCESS,
    JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION, JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE,
    JOB_OBJECT_LIMIT_PROCESS_MEMORY, JOB_OBJECT_UILIMIT_DESKTOP,
    JOB_OBJECT_UILIMIT_DISPLAYSETTINGS, JOB_OBJECT_UILIMIT_EXITWINDOWS,
    JOB_OBJECT_UILIMIT_GLOBALATOMS, JOB_OBJECT_UILIMIT_HANDLES, JOB_OBJECT_UILIMIT_READCLIPBOARD,
    JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS, JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
    JOBOBJECT_BASIC_LIMIT_INFORMATION, JOBOBJECT_BASIC_UI_RESTRICTIONS,
    JOBOBJECT_EXTENDED_LIMIT_INFORMATION, JobObjectBasicUIRestrictions,
    JobObjectExtendedLimitInformation, SetInformationJobObject,
};

use crate::raw;

/// A job for one process, which cannot start others.
pub struct Job(OwnedHandle);

impl Job {
    /// `memory` is the most that the process can reserve, in bytes.
    pub fn new(memory: usize) -> io::Result<Self> {
        // SAFETY: a new handle that nobody else owns.
        let job = unsafe { OwnedHandle::from_raw_handle(CreateJobObjectW(None, None)?.0) };
        let limits = JOBOBJECT_EXTENDED_LIMIT_INFORMATION {
            BasicLimitInformation: JOBOBJECT_BASIC_LIMIT_INFORMATION {
                LimitFlags: JOB_OBJECT_LIMIT(
                    JOB_OBJECT_LIMIT_KILL_ON_JOB_CLOSE.0
                        | JOB_OBJECT_LIMIT_ACTIVE_PROCESS.0
                        | JOB_OBJECT_LIMIT_PROCESS_MEMORY.0
                        // Without it, Windows could keep a crashed process while it writes a report.
                        | JOB_OBJECT_LIMIT_DIE_ON_UNHANDLED_EXCEPTION.0,
                ),
                ActiveProcessLimit: 1,
                ..Default::default()
            },
            ProcessMemoryLimit: memory,
            ..Default::default()
        };
        // SAFETY: `limits` is the structure of this class, with its size.
        unsafe {
            SetInformationJobObject(
                raw(job.as_handle()),
                JobObjectExtendedLimitInformation,
                (&raw const limits).cast(),
                mem::size_of_val(&limits) as u32,
            )?;
        }
        Ok(Self(job))
    }

    /// Its process cannot use the clipboard, the windows of others or the settings of the screen.
    pub fn keep_from_the_desktop(&self) -> io::Result<()> {
        let limits = JOBOBJECT_BASIC_UI_RESTRICTIONS {
            UIRestrictionsClass: JOB_OBJECT_UILIMIT_DESKTOP
                | JOB_OBJECT_UILIMIT_DISPLAYSETTINGS
                | JOB_OBJECT_UILIMIT_EXITWINDOWS
                | JOB_OBJECT_UILIMIT_GLOBALATOMS
                | JOB_OBJECT_UILIMIT_HANDLES
                | JOB_OBJECT_UILIMIT_READCLIPBOARD
                | JOB_OBJECT_UILIMIT_SYSTEMPARAMETERS
                | JOB_OBJECT_UILIMIT_WRITECLIPBOARD,
        };
        // SAFETY: `limits` is the structure of this class, with its size.
        unsafe {
            SetInformationJobObject(
                raw(self.as_handle()),
                JobObjectBasicUIRestrictions,
                (&raw const limits).cast(),
                mem::size_of_val(&limits) as u32,
            )?;
        }
        Ok(())
    }
}

impl AsHandle for Job {
    fn as_handle(&self) -> BorrowedHandle<'_> {
        self.0.as_handle()
    }
}
