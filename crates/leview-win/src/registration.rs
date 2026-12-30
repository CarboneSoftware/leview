//! What Windows knows about Leview: its file types, its place in "Open with" and its page of default
//! applications (architecture, section 5.6). It is written only for this user.
//!
//! Which application opens a file is chosen by the user in Windows, and nothing here touches that choice.

use std::collections::BTreeSet;
use std::io;
use std::path::Path;

use leview_core::formats::{FORMATS, FormatInfo};
use windows::Win32::Foundation::ERROR_FILE_NOT_FOUND;
use windows::Win32::UI::Shell::{SHCNE_ASSOCCHANGED, SHCNF_IDLIST, SHChangeNotify};
use windows_registry::{CURRENT_USER, Key};

use crate::activation::CLASS;
use crate::identity;

/// The name of Leview in `RegisteredApplications`, which is also the one in the address of its page.
pub(crate) const APPLICATION: &str = "Leview";
const PROGRAM: &str = "leview.exe";
const COMPANY: &str = "Servaltek";
/// Where Windows looks, in the registry of the user.
const SOFTWARE: &str = "Software";

/// The name of a format in the registry, such as `Leview.jpg`.
pub(crate) fn prog_id(format: &FormatInfo) -> String {
    format!("{APPLICATION}.{}", format.extensions[0])
}

/// Whether what opens a file, as Windows names it, is Leview. The second name is that of an application
/// chosen by its program.
pub(crate) fn is_ours(format: &FormatInfo, prog_id_in_use: &str) -> bool {
    prog_id_in_use.eq_ignore_ascii_case(&prog_id(format))
        || prog_id_in_use.eq_ignore_ascii_case(&format!(r"Applications\{PROGRAM}"))
}

/// Tells Windows what `program` opens. `description` is what the user reads about it in Windows Settings.
pub fn register(program: &Path, description: &str) -> io::Result<()> {
    write(SOFTWARE, program, description)?;
    tell_windows();
    Ok(())
}

/// Removes all that [`register`] writes, also that of an earlier version. If something cannot be removed, the rest
/// is, and this returns the first error.
pub fn unregister() -> io::Result<()> {
    let removed = remove(SOFTWARE);
    tell_windows();
    removed
}

pub fn is_registered() -> bool {
    CURRENT_USER
        .open(format!(r"{SOFTWARE}\RegisteredApplications"))
        .is_ok_and(|applications| applications.get_string(APPLICATION).is_ok())
}

/// File Explorer keeps the icons and the applications of each type until it hears of a change.
fn tell_windows() {
    // SAFETY: this event carries nothing.
    unsafe { SHChangeNotify(SHCNE_ASSOCCHANGED, SHCNF_IDLIST, None, None) };
}

fn class_key() -> String {
    format!(r"Classes\CLSID\{{{CLASS:?}}}")
}

/// `root` is the key that has `Classes`.
fn write(root: &str, program: &Path, description: &str) -> io::Result<()> {
    let program = program.to_str().ok_or(io::ErrorKind::InvalidInput)?;
    let icon = format!("\"{program}\",0");
    let root = CURRENT_USER.create(root)?;

    let class = root.create(class_key())?;
    class.set_string("", APPLICATION)?;
    class
        .create("LocalServer32")?
        .set_string("", format!("\"{program}\""))?;

    let classes = root.create("Classes")?;
    let capabilities = root.create(format!(r"{APPLICATION}\Capabilities"))?;
    let associations = capabilities.create("FileAssociations")?;
    for format in &FORMATS {
        let name = prog_id(format);
        let key = classes.create(&name)?;
        key.set_string("", format.name)?;
        key.set_string("FriendlyTypeName", format.name)?;
        // Without it, the files that are opened would be missing from the list of recent ones in the taskbar.
        key.set_string("AppUserModelID", identity::ID)?;
        key.create("DefaultIcon")?.set_string("", &icon)?;
        let application = key.create("Application")?;
        application.set_string("ApplicationName", APPLICATION)?;
        application.set_string("ApplicationCompany", COMPANY)?;
        application.set_string("ApplicationDescription", description)?;
        application.set_string("ApplicationIcon", &icon)?;
        write_open(&key, program)?;
        for extension in format.extensions {
            classes
                .create(format!(r".{extension}\OpenWithProgids"))?
                .set_string(&name, "")?;
            associations.set_string(format!(".{extension}"), &name)?;
        }
    }

    let application = classes.create(format!(r"Applications\{PROGRAM}"))?;
    application.set_string("FriendlyAppName", APPLICATION)?;
    application.create("DefaultIcon")?.set_string("", &icon)?;
    let types = application.create("SupportedTypes")?;
    for extension in extensions() {
        types.set_string(extension, "")?;
    }
    write_open(&application, program)?;

    capabilities.set_string("ApplicationName", APPLICATION)?;
    capabilities.set_string("ApplicationDescription", description)?;
    capabilities.set_string("ApplicationIcon", &icon)?;
    // The last one: from here on, Windows offers it.
    root.create("RegisteredApplications")?.set_string(
        APPLICATION,
        format!(r"{SOFTWARE}\{APPLICATION}\Capabilities"),
    )?;
    Ok(())
}

/// How File Explorer opens files with Leview: all the selected ones at once, through [`CLASS`]. The command
/// is for the programs that start one by themselves, and for those that only read which program it is.
fn write_open(key: &Key, program: &str) -> io::Result<()> {
    let open = key.create(r"shell\open")?;
    open.set_string("MultiSelectModel", "Player")?;
    let command = open.create("command")?;
    command.set_string("", format!("\"{program}\" \"%1\""))?;
    command.set_string("DelegateExecute", format!("{{{CLASS:?}}}"))?;
    Ok(())
}

/// Those of every format, with their dot.
fn extensions() -> impl Iterator<Item = String> {
    let all = FORMATS.iter().flat_map(|format| format.extensions);
    all.map(|extension| format!(".{extension}"))
}

/// The first error of several steps that do not depend on each other.
#[derive(Default)]
struct FirstError(Option<io::Error>);

impl FirstError {
    /// What a step found, or nothing if it failed.
    fn keep<T>(&mut self, result: io::Result<Option<T>>) -> Option<T> {
        result.unwrap_or_else(|error| {
            self.0.get_or_insert(error);
            None
        })
    }

    fn result(self) -> io::Result<()> {
        self.0.map_or(Ok(()), Err)
    }
}

fn remove(root: &str) -> io::Result<()> {
    let Some(root) = found(CURRENT_USER.options().read().write().open(root))? else {
        return Ok(());
    };
    let mut errors = FirstError::default();
    let mut extensions: BTreeSet<_> = extensions().collect();
    let mut names: BTreeSet<_> = FORMATS.iter().map(prog_id).collect();
    // An earlier version may have had other formats.
    let associations = root.open(format!(r"{APPLICATION}\Capabilities\FileAssociations"));
    if let Some(associations) = errors.keep(found(associations))
        && let Some(values) = errors.keep(found(associations.values()))
    {
        for (extension, name) in values {
            let name = String::try_from(name).unwrap_or_default();
            if extension.starts_with('.') && name.starts_with(&format!("{APPLICATION}.")) {
                extensions.insert(extension);
                names.insert(name);
            }
        }
    }

    // First what makes Windows offer it.
    let applications = root.options().read().write().open("RegisteredApplications");
    if let Some(applications) = errors.keep(found(applications)) {
        errors.keep(found(applications.remove_value(APPLICATION)));
    }
    let classes = root.options().read().write().open("Classes");
    if let Some(classes) = errors.keep(found(classes)) {
        for extension in &extensions {
            errors.keep(remove_from(&classes, extension, &names).map(Some));
        }
        for name in &names {
            errors.keep(found(classes.remove_tree(name)));
        }
        errors.keep(found(
            classes.remove_tree(format!(r"Applications\{PROGRAM}")),
        ));
    }
    errors.keep(found(root.remove_tree(class_key())));
    errors.keep(found(root.remove_tree(APPLICATION)));
    errors.result()
}

/// Takes Leview out of the applications of an extension. The keys that are left with nothing go too.
fn remove_from(classes: &Key, extension: &str, names: &BTreeSet<String>) -> io::Result<()> {
    let key = format!(r"{extension}\OpenWithProgids");
    let Some(applications) = found(classes.options().read().write().open(&key))? else {
        return Ok(());
    };
    let mut errors = FirstError::default();
    for name in names {
        errors.keep(found(applications.remove_value(name)));
    }
    errors.result()?;
    drop(applications);
    for key in [key.as_str(), extension] {
        let is_empty = {
            let key = classes.open(key)?;
            key.keys()?.next().is_none() && key.values()?.next().is_none()
        };
        if !is_empty {
            break;
        }
        classes.remove_tree(key)?;
    }
    Ok(())
}

/// Nothing if the key or the value is not there.
pub(crate) fn found<T>(result: windows_registry::Result<T>) -> io::Result<Option<T>> {
    match result {
        Ok(value) => Ok(Some(value)),
        Err(error) if error.code() == ERROR_FILE_NOT_FOUND.to_hresult() => Ok(None),
        Err(error) => Err(error.into()),
    }
}

#[cfg(test)]
mod tests {
    use windows::Win32::Foundation::{E_ACCESSDENIED, HLOCAL, LocalFree};
    use windows::Win32::Security::Authorization::{
        ConvertStringSecurityDescriptorToSecurityDescriptorW, SDDL_REVISION_1,
    };
    use windows::Win32::Security::{DACL_SECURITY_INFORMATION, PSECURITY_DESCRIPTOR};
    use windows::Win32::System::Registry::{HKEY, KEY_ALL_ACCESS, RegSetKeySecurity};
    use windows::core::PCWSTR;

    use super::*;
    use crate::wide;

    /// A key of its own instead of `Software`, which goes away at the end, also if the test fails.
    struct Temporary(String);

    impl Temporary {
        fn new(test: &str) -> Self {
            let this = Self(format!(
                r"Software\Leview-test-{}-{test}",
                std::process::id()
            ));
            CURRENT_USER.create(&this.0).unwrap();
            this
        }

        fn key(&self, path: &str) -> windows_registry::Result<Key> {
            CURRENT_USER
                .options()
                .read()
                .write()
                .open(format!(r"{}\{path}", self.0))
        }

        fn text(&self, path: &str, name: &str) -> String {
            self.key(path)
                .and_then(|key| key.get_string(name))
                .unwrap_or_else(|error| panic!("{path} {name}: {error}"))
        }

        /// Every key and value below it.
        fn all(&self) -> Vec<String> {
            fn visit(key: &Key, path: &str, all: &mut Vec<String>) {
                for (name, value) in key.values().unwrap() {
                    let value = String::try_from(value).unwrap_or_default();
                    all.push(format!("{path} {name}={value}"));
                }
                for name in key.keys().unwrap() {
                    let path = format!(r"{path}\{name}");
                    all.push(path.clone());
                    visit(&key.open(&name).unwrap(), &path, all);
                }
            }
            let mut all = Vec::new();
            visit(&CURRENT_USER.open(&self.0).unwrap(), "", &mut all);
            all.sort();
            all
        }
    }

    impl Drop for Temporary {
        fn drop(&mut self) {
            let _ = CURRENT_USER.remove_tree(&self.0);
        }
    }

    const EXE: &str = r"C:\Users\Año nuevo\Leview\leview.exe";

    fn write_in(root: &Temporary) {
        write(&root.0, Path::new(EXE), "Opens files").unwrap();
    }

    #[test]
    fn each_format_has_a_name_of_its_own() {
        let names: BTreeSet<_> = FORMATS.iter().map(prog_id).collect();
        assert_eq!(names.len(), FORMATS.len());
        assert!(names.contains("Leview.jpg"));
        let all: Vec<_> = extensions().collect();
        assert_eq!(all.iter().collect::<BTreeSet<_>>().len(), all.len());
    }

    #[test]
    fn only_the_names_of_leview_are_ours() {
        let jpeg = &FORMATS[0];
        for name in [
            "Leview.jpg",
            "leview.JPG",
            r"Applications\leview.exe",
            r"applications\Leview.EXE",
        ] {
            assert!(is_ours(jpeg, name), "{name}");
        }
        for name in ["Leview.png", "jpegfile", "Leview.jpg2", "", "leview.exe"] {
            assert!(!is_ours(jpeg, name), "{name}");
        }
    }

    #[test]
    fn what_is_written_is_what_windows_reads() {
        let root = Temporary::new("write");
        write_in(&root);
        let class = format!("{{{CLASS:?}}}");
        let server = format!(r"Classes\CLSID\{class}\LocalServer32");
        assert_eq!(root.text(&server, ""), format!("\"{EXE}\""));
        assert_eq!(
            root.text("RegisteredApplications", "Leview"),
            r"Software\Leview\Capabilities"
        );
        assert_eq!(
            root.text(r"Leview\Capabilities", "ApplicationDescription"),
            "Opens files"
        );
        for open in [
            r"Classes\Leview.jpg\shell\open",
            r"Classes\Applications\leview.exe\shell\open",
        ] {
            assert_eq!(root.text(open, "MultiSelectModel"), "Player");
            let command = format!(r"{open}\command");
            assert_eq!(root.text(&command, "DelegateExecute"), class);
            assert_eq!(root.text(&command, ""), format!("\"{EXE}\" \"%1\""));
        }
        for format in &FORMATS {
            let name = prog_id(format);
            assert_eq!(
                root.text(&format!(r"Classes\{name}"), "FriendlyTypeName"),
                format.name
            );
            assert_eq!(
                root.text(&format!(r"Classes\{name}"), "AppUserModelID"),
                identity::ID
            );
            for extension in format.extensions {
                let key = format!(r"Classes\.{extension}\OpenWithProgids");
                assert_eq!(root.text(&key, &name), "");
                let dotted = format!(".{extension}");
                let associations = r"Leview\Capabilities\FileAssociations";
                assert_eq!(root.text(associations, &dotted), name);
                let types = r"Classes\Applications\leview.exe\SupportedTypes";
                assert_eq!(root.text(types, &dotted), "");
            }
        }
        let first = root.all();
        write_in(&root);
        assert_eq!(root.all(), first, "a second time changes nothing");
        assert!(!first.iter().any(|entry| entry.contains("UserChoice")));
    }

    #[test]
    fn removing_it_leaves_only_what_others_wrote() {
        let root = Temporary::new("remove");
        // Of other programs: one more application, a type of file and a value in the key of the extension.
        let software = CURRENT_USER.create(&root.0).unwrap();
        for key in [
            r"Classes\.jpg\OpenWithProgids",
            r"Classes\.png\ShellEx",
            r"Classes\CLSID\{11111111-1111-1111-1111-111111111111}",
            r"Classes\Applications\other.exe",
            r"Classes\Leviewer.jpg",
        ] {
            software.create(key).unwrap();
        }
        root.key(r"Classes\.jpg\OpenWithProgids")
            .unwrap()
            .set_string("Other.jpg", "")
            .unwrap();
        software
            .create(r"Classes\.mp3")
            .unwrap()
            .set_string("PerceivedType", "audio")
            .unwrap();
        software
            .create("RegisteredApplications")
            .unwrap()
            .set_string("Other", "x")
            .unwrap();
        let before = root.all();
        write_in(&root);
        // An earlier version also had this one.
        root.key(r"Leview\Capabilities\FileAssociations")
            .unwrap()
            .set_string(".old", "Leview.old")
            .unwrap();
        software.create(r"Classes\Leview.old\shell").unwrap();
        software
            .create(r"Classes\.old\OpenWithProgids")
            .unwrap()
            .set_string("Leview.old", "")
            .unwrap();
        remove(&root.0).unwrap();
        assert_eq!(root.all(), before);
        remove(&root.0).unwrap();
        assert_eq!(root.all(), before, "there was nothing to remove");
    }

    /// Lets this user do only this with a key.
    fn allow(key: &Key, rights: &str) {
        let mut descriptor = PSECURITY_DESCRIPTOR::default();
        let text = wide(format!("D:P(A;;{rights};;;WD)"));
        // SAFETY: the descriptor is made by Windows from a text that ends with zero, used once and released.
        unsafe {
            ConvertStringSecurityDescriptorToSecurityDescriptorW(
                PCWSTR(text.as_ptr()),
                SDDL_REVISION_1,
                &mut descriptor,
                None,
            )
            .unwrap();
            let set = RegSetKeySecurity(HKEY(key.as_raw()), DACL_SECURITY_INFORMATION, descriptor);
            LocalFree(Some(HLOCAL(descriptor.0)));
            set.ok().unwrap();
        }
    }

    #[test]
    fn what_cannot_be_removed_does_not_keep_the_rest() {
        let root = Temporary::new("locked");
        write_in(&root);
        let locked = [
            r"Classes\.png\OpenWithProgids",
            r"Classes\Leview.gif",
            r"Classes\Leview.gif\shell",
        ];
        // They are opened before: later, nobody can change them back.
        let keys = locked.map(|path| {
            let mut options = CURRENT_USER.options();
            options.access(KEY_ALL_ACCESS.0);
            options.open(format!(r"{}\{path}", root.0)).unwrap()
        });
        keys.iter().for_each(|key| allow(key, "KR"));
        let result = remove(&root.0);
        let left = root.all();
        keys.iter().for_each(|key| allow(key, "KA"));
        assert_eq!(result.unwrap_err().raw_os_error(), Some(E_ACCESSDENIED.0));
        let is_locked = |entry: &str| {
            locked
                .iter()
                .any(|path| entry.starts_with(&format!(r"\{path}")))
        };
        let ours: Vec<_> = left
            .iter()
            .filter(|entry| entry.contains("Leview") && !is_locked(entry))
            .collect();
        assert!(ours.is_empty(), "{ours:#?}");
        assert!(left.iter().any(|entry| entry.contains("Leview.png")));

        // The next time it can.
        remove(&root.0).unwrap();
        assert!(!root.all().iter().any(|entry| entry.contains("Leview")));
    }

    #[test]
    fn where_nothing_else_was_nothing_is_left() {
        let root = Temporary::new("alone");
        write_in(&root);
        remove(&root.0).unwrap();
        // These belong to Windows.
        let left = [
            r"\Classes",
            r"\Classes\Applications",
            r"\Classes\CLSID",
            r"\RegisteredApplications",
        ];
        assert_eq!(root.all(), left);
        remove(&format!(r"{}\missing", root.0)).unwrap();
    }
}
