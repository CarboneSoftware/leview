//! What Windows starts when the user signs in. Leview is there from its installation until the user
//! turns it off (decision 0016).
//!
//! The user can also turn it off in Windows, which writes that somewhere else. Nothing here touches that choice.

use std::path::Path;
use std::{env, io};

use windows_registry::CURRENT_USER;

use crate::registration::found;

/// The argument with which Windows starts Leview, which then shows nothing.
pub const BACKGROUND_ARGUMENT: &str = "--background";

/// Where Windows looks, in the registry of the user.
const RUN: &str = r"Software\Microsoft\Windows\CurrentVersion\Run";
/// The name of Leview there.
const NAME: &str = "Leview";

/// Makes Windows start this program with the user, or not any more.
pub fn set(on: bool) -> io::Result<()> {
    if on {
        write(RUN, &env::current_exe()?)
    } else {
        remove()
    }
}

/// Windows does not start Leview any more. It is right if it did not.
pub fn remove() -> io::Result<()> {
    remove_from(RUN)
}

fn write(key: &str, program: &Path) -> io::Result<()> {
    let program = program.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    let command = format!("\"{program}\" {BACKGROUND_ARGUMENT}");
    CURRENT_USER.create(key)?.set_string(NAME, command)?;
    Ok(())
}

fn remove_from(key: &str) -> io::Result<()> {
    if let Some(key) = found(CURRENT_USER.options().read().write().open(key))? {
        found(key.remove_value(NAME))?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// A key of its own instead of the one that Windows reads, which goes away at the end, also if the test fails.
    struct Temporary(String);

    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = CURRENT_USER.remove_tree(&self.0);
        }
    }

    #[test]
    fn it_is_written_and_removed_without_touching_the_others() {
        let key = Temporary(format!(
            r"Software\Leview-test-{}-startup",
            std::process::id()
        ));
        remove_from(&key.0).unwrap();
        assert!(CURRENT_USER.open(&key.0).is_err(), "nothing was there");

        let other = CURRENT_USER.create(&key.0).unwrap();
        other.set_string("Other", "other.exe").unwrap();
        for folder in ["Leview", "Año nuevo"] {
            let program = format!(r"C:\Users\Ana Paz\{folder}\leview.exe");
            write(&key.0, Path::new(&program)).unwrap();
            let command = format!("\"{program}\" --background");
            assert_eq!(other.get_string(NAME).unwrap(), command);
        }
        for _ in 0..2 {
            remove_from(&key.0).unwrap();
            assert!(other.get_string(NAME).is_err());
            assert_eq!(other.get_string("Other").unwrap(), "other.exe");
        }
    }
}
