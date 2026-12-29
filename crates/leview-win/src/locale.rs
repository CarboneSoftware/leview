//! Language and regional settings of Windows.

use std::sync::OnceLock;
use std::time::{SystemTime, UNIX_EPOCH};
use std::{iter, mem, ptr};

use leview_core::facts::{DateTime, Location, Moment};
use windows::Win32::Foundation::{FILETIME, SYSTEMTIME};
use windows::Win32::Globalization::{
    DATE_SHORTDATE, GetDateFormatEx, GetLocaleInfoEx, GetTimeFormatEx, GetUserPreferredUILanguages,
    LOCALE_NOUSEROVERRIDE, LOCALE_SDECIMAL, LOCALE_SGROUPING, LOCALE_SLIST, LOCALE_STHOUSAND,
    MUI_LANGUAGE_NAME, TIME_NOSECONDS,
};
use windows::Win32::System::LibraryLoader::{
    GetProcAddress, LOAD_LIBRARY_SEARCH_SYSTEM32, LoadLibraryExW,
};
use windows::Win32::System::Time::{FileTimeToSystemTime, SystemTimeToTzSpecificLocalTimeEx};
use windows::core::{PCWSTR, PWSTR, s, w};

use crate::wide;

/// The display languages of the user, preferred first, as names such as `es-MX`.
///
/// Empty if Windows does not answer.
pub fn display_languages() -> Vec<String> {
    let mut count = 0;
    let mut length = 0;
    // SAFETY: without a buffer, Windows only writes the length it needs.
    let measured =
        unsafe { GetUserPreferredUILanguages(MUI_LANGUAGE_NAME, &mut count, None, &mut length) };
    if measured.is_err() {
        return Vec::new();
    }
    let mut buffer = vec![0u16; length as usize];
    // SAFETY: `buffer` holds the `length` units that Windows is told about.
    let filled = unsafe {
        GetUserPreferredUILanguages(
            MUI_LANGUAGE_NAME,
            &mut count,
            Some(PWSTR(buffer.as_mut_ptr())),
            &mut length,
        )
    };
    if filled.is_err() {
        return Vec::new();
    }
    // The names are separated by a zero and the list ends with two.
    buffer
        .split(|unit| *unit == 0)
        .filter(|name| !name.is_empty())
        .map(String::from_utf16_lossy)
        .collect()
}

/// How the user writes dates and numbers, which is not always as the language of the texts does.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct Regional {
    /// Its name with the zero at its end. Nothing for that of the user, with what they have changed in it.
    name: Option<Vec<u16>>,
    decimal: String,
    thousands: String,
    /// Digits of each group from the right. A zero at the end repeats the one before.
    groups: Vec<usize>,
    list: String,
}

impl Regional {
    /// That of the user. Windows may read it from the registry, so never call it from the UI thread.
    pub fn of_user() -> Self {
        Self::read(None)
    }

    /// What goes between the units and the decimals.
    pub fn mark(&self) -> &str {
        &self.decimal
    }

    /// That of a place, such as `es-AR`, as Windows brings it.
    pub fn named(name: &str) -> Self {
        Self::read(Some(wide(name)))
    }

    fn read(name: Option<Vec<u16>>) -> Self {
        let place = pointer(&name);
        let text = |kind: u32, or: &str| {
            let changed = if name.is_some() {
                LOCALE_NOUSEROVERRIDE
            } else {
                0
            };
            written(|buffer| {
                // SAFETY: the name ends with zero, and Windows writes only in the buffer.
                unsafe { GetLocaleInfoEx(place, kind | changed, buffer) }
            })
            .unwrap_or_else(|| or.to_owned())
        };
        Self {
            decimal: text(LOCALE_SDECIMAL, "."),
            thousands: text(LOCALE_STHOUSAND, ","),
            groups: text(LOCALE_SGROUPING, "3;0")
                .split(';')
                .filter_map(|digits| digits.parse().ok())
                .collect(),
            list: text(LOCALE_SLIST, ","),
            name,
        }
    }

    /// `4,032`.
    pub fn whole(&self, number: u64) -> String {
        let digits = number.to_string();
        let repeats = self.groups.last() == Some(&0);
        let sizes = self.groups.iter().copied().filter(|size| *size > 0);
        let last = sizes.clone().next_back().filter(|_| repeats);
        let mut sizes = sizes.chain(iter::repeat(last.unwrap_or(usize::MAX)));
        let mut groups = Vec::new();
        let mut rest = &digits[..];
        while let Some(size) = sizes.next().filter(|_| !rest.is_empty()) {
            let start = rest.len().saturating_sub(size);
            groups.push(&rest[start..]);
            rest = &rest[..start];
        }
        groups.reverse();
        groups.join(&self.thousands)
    }

    /// `23.976`, with those decimals at most and without zeros at the end.
    pub fn decimal(&self, number: f64, decimals: usize) -> String {
        let text = format!("{:.decimals$}", number.abs());
        let (whole, part) = text.split_once('.').unwrap_or((&text, ""));
        let part = part.trim_end_matches('0');
        let mut text = whole
            .parse()
            .map_or_else(|_| whole.to_owned(), |whole| self.whole(whole));
        if !part.is_empty() {
            text.push_str(&self.decimal);
            text.push_str(part);
        }
        if number < 0.0 && text != "0" {
            text.insert(0, '-');
        }
        text
    }

    /// `4.8 MB`.
    pub fn size(&self, bytes: u64) -> String {
        const UNITS: [(&str, u32, usize); 4] =
            [("TB", 40, 2), ("GB", 30, 2), ("MB", 20, 1), ("KB", 10, 0)];
        for (unit, power, decimals) in UNITS {
            let number = bytes as f64 / (1_u64 << power) as f64;
            // One that would be written as a thousand of the smaller unit.
            if number >= 0.9995 {
                let decimals = if number >= 100.0 { 0 } else { decimals };
                return format!("{} {unit}", self.decimal(number, decimals));
            }
        }
        format!("{} bytes", self.whole(bytes))
    }

    /// `f/5.6`.
    pub fn aperture(&self, number: f64) -> String {
        format!("f/{}", self.decimal(number, 2))
    }

    /// `1/60 s`, from seconds.
    pub fn exposure(&self, seconds: f64) -> String {
        // From here on, cameras write them as decimals.
        if seconds >= 0.3 {
            return format!("{} s", self.decimal(seconds, 1));
        }
        format!("1/{:.0} s", 1.0 / seconds)
    }

    /// `35 mm`.
    pub fn focal_length(&self, millimetres: f64) -> String {
        format!("{} mm", self.decimal(millimetres, 2))
    }

    /// `6.4 Mb/s`, from bits per second.
    pub fn bit_rate(&self, bits: u64) -> String {
        // Those of sound are always in the smaller unit.
        if bits >= 2_000_000 {
            format!("{} Mb/s", self.decimal(bits as f64 / 1e6, 1))
        } else {
            format!("{} kb/s", self.decimal(bits as f64 / 1e3, 0))
        }
    }

    /// `44.1 kHz`, from hertz.
    pub fn sample_rate(&self, hertz: u32) -> String {
        format!("{} kHz", self.decimal(f64::from(hertz) / 1e3, 3))
    }

    /// `-40.6512, -71.4087`.
    pub fn coordinates(&self, place: Location) -> String {
        // Always with the four decimals, which are ten metres.
        let write = |number: f64| format!("{number:.4}").replace('.', &self.decimal);
        // Where the comma is for the decimals, it cannot separate them.
        let mark = if self.list == self.decimal {
            ";"
        } else {
            self.list.trim()
        };
        format!(
            "{}{mark} {}",
            write(place.latitude()),
            write(place.longitude())
        )
    }

    /// `7/11/2026 6:12 AM`. Nothing if Windows cannot write it.
    pub fn date_time(&self, at: DateTime) -> Option<String> {
        let [year, month, day, hour, minute, second] = at.parts();
        self.moment(SYSTEMTIME {
            wYear: year,
            wMonth: month,
            wDay: day,
            wHour: hour,
            wMinute: minute,
            wSecond: second,
            ..Default::default()
        })
    }

    /// In the time of the place, or in that of this computer if it is universal.
    pub fn recorded(&self, moment: Moment) -> Option<String> {
        let at = match moment {
            Moment::There(at) => return self.date_time(at),
            Moment::Universal(at) => at,
        };
        let [year, month, day, hour, minute, second] = at.parts();
        self.moment(local(SYSTEMTIME {
            wYear: year,
            wMonth: month,
            wDay: day,
            wHour: hour,
            wMinute: minute,
            wSecond: second,
            ..Default::default()
        })?)
    }

    /// When a file was created or changed.
    pub fn file_time(&self, time: SystemTime) -> Option<String> {
        self.moment(Self::here(time)?)
    }

    /// Only the day, in the time of this computer: `7/11/2026`.
    pub fn day(&self, time: SystemTime) -> Option<String> {
        self.date(&Self::here(time)?)
    }

    fn here(time: SystemTime) -> Option<SYSTEMTIME> {
        /// From 1601, from which Windows counts, to 1970, in steps of 100 nanoseconds.
        const TO_1970: u64 = 116_444_736_000_000_000;
        let ticks = match time.duration_since(UNIX_EPOCH) {
            Ok(after) => TO_1970.checked_add(u64::try_from(after.as_nanos() / 100).ok()?)?,
            Err(before) => {
                let before = u64::try_from(before.duration().as_nanos() / 100).ok()?;
                TO_1970.checked_sub(before)?
            }
        };
        let time = FILETIME {
            dwLowDateTime: ticks as u32,
            dwHighDateTime: (ticks >> 32) as u32,
        };
        let mut universal = SYSTEMTIME::default();
        // SAFETY: both structures are ours.
        unsafe { FileTimeToSystemTime(&time, &mut universal).ok()? };
        local(universal)
    }

    fn moment(&self, at: SYSTEMTIME) -> Option<String> {
        let place = pointer(&self.name);
        let date = self.date(&at)?;
        // SAFETY: the name ends with zero, the structure is ours and Windows writes only in the buffer.
        let time = written(|buffer| unsafe {
            GetTimeFormatEx(place, TIME_NOSECONDS, Some(&at), PCWSTR::null(), buffer)
        })?;
        Some(format!("{date} {time}"))
    }

    fn date(&self, at: &SYSTEMTIME) -> Option<String> {
        let place = pointer(&self.name);
        // SAFETY: the name ends with zero, the structure is ours and Windows writes only in the buffer.
        written(|buffer| unsafe {
            GetDateFormatEx(
                place,
                DATE_SHORTDATE,
                Some(at),
                PCWSTR::null(),
                buffer,
                PCWSTR::null(),
            )
        })
    }
}

fn pointer(name: &Option<Vec<u16>>) -> PCWSTR {
    // The one of the user has no name.
    PCWSTR(name.as_ref().map_or(ptr::null(), |name| name.as_ptr()))
}

/// A text that Windows writes. It says how much it has written with the zero at its end, or zero if it fails.
fn written(write: impl FnOnce(Option<&mut [u16]>) -> i32) -> Option<String> {
    let mut buffer = [0; 128];
    let length = usize::try_from(write(Some(&mut buffer))).ok()?;
    let text = buffer.get(..length.checked_sub(1)?)?;
    Some(String::from_utf16_lossy(text))
}

/// In the zone of this computer, with the summer time of that day.
fn local(universal: SYSTEMTIME) -> Option<SYSTEMTIME> {
    let mut local = SYSTEMTIME::default();
    // SAFETY: both structures are ours. Without a zone, it is that of this computer.
    unsafe { SystemTimeToTzSpecificLocalTimeEx(None, &universal, &mut local).ok()? };
    Some(local)
}

/// The languages that files name with a code of their own, which the standard gave up.
const OLD_CODES: [(&str, &str); 20] = [
    ("alb", "sq"),
    ("arm", "hy"),
    ("baq", "eu"),
    ("bur", "my"),
    ("chi", "zh"),
    ("cze", "cs"),
    ("dut", "nl"),
    ("fre", "fr"),
    ("geo", "ka"),
    ("ger", "de"),
    ("gre", "el"),
    ("ice", "is"),
    ("mac", "mk"),
    ("mao", "mi"),
    ("may", "ms"),
    ("per", "fa"),
    ("rum", "ro"),
    ("slo", "sk"),
    ("tib", "bo"),
    ("wel", "cy"),
];

/// The name of the language with that code, such as `spa` or `es-419`, in the language `of`. Nothing for the codes
/// that say that it is not known. The first time it loads a library of Windows, so never call it from the UI thread.
pub fn language_name(code: &str, of: &str) -> Option<String> {
    let code = code.trim().to_lowercase();
    let main = code.split(['-', '_']).next()?;
    let is_code = (2..=3).contains(&main.len()) && main.bytes().all(|b| b.is_ascii_lowercase());
    if !is_code || matches!(main, "und" | "mis" | "mul" | "zxx") {
        return None;
    }
    let old = OLD_CODES.iter().find(|(old, _)| *old == main);
    let main = old.map_or(main, |(_, code)| code);
    let name = name_by_windows(main, of).unwrap_or_else(|| main.to_owned());
    let mut letters = name.chars();
    let first = letters.next()?;
    Some(first.to_uppercase().chain(letters).collect())
}

fn name_by_windows(code: &str, of: &str) -> Option<String> {
    /// `uloc_getDisplayLanguage`: two texts with a zero at their end, a buffer with its length, and an error. It
    /// returns the length of the name.
    type DisplayLanguage =
        unsafe extern "C" fn(*const u8, *const u8, *mut u16, i32, *mut i32) -> i32;
    static FUNCTION: OnceLock<Option<DisplayLanguage>> = OnceLock::new();
    // SAFETY: the library is that of Windows, which stays loaded, and its function has that shape.
    let function = FUNCTION.get_or_init(|| unsafe {
        let library = LoadLibraryExW(w!("icu.dll"), None, LOAD_LIBRARY_SEARCH_SYSTEM32).ok()?;
        let function = GetProcAddress(library, s!("uloc_getDisplayLanguage"))?;
        Some(mem::transmute::<
            unsafe extern "system" fn() -> isize,
            DisplayLanguage,
        >(function))
    });
    let function = (*function)?;
    let [code, of] = [code, of].map(|text| format!("{text}\0"));
    let mut buffer = [0; 128];
    let mut error = 0;
    // SAFETY: both texts end with zero, and the buffer has the length that it is told.
    let length = unsafe {
        function(
            code.as_ptr(),
            of.as_ptr(),
            buffer.as_mut_ptr(),
            buffer.len() as i32,
            &mut error,
        )
    };
    // Below zero there are only warnings.
    let name = buffer.get(..usize::try_from(length).ok()?)?;
    (error <= 0 && !name.is_empty()).then(|| String::from_utf16_lossy(name))
}

#[cfg(test)]
mod tests {
    use std::time::Duration;

    use super::*;

    #[test]
    fn numbers_are_written_as_in_each_place() {
        let [american, argentine, indian] = ["en-US", "es-AR", "en-IN"].map(Regional::named);
        assert_eq!(american.whole(1_234_567), "1,234,567");
        assert_eq!(argentine.whole(1_234_567), "1.234.567");
        assert_eq!(indian.whole(1_234_567), "12,34,567");
        assert_eq!(american.whole(0), "0");
        assert_eq!(american.whole(999), "999");
        assert_eq!(american.decimal(23.976_023, 3), "23.976");
        assert_eq!(argentine.decimal(-1_234.5, 3), "-1.234,5");
        assert_eq!(american.decimal(25.0, 3), "25");
        assert_eq!(american.decimal(-0.000_1, 3), "0");
        assert_eq!(american.decimal(100.0, 0), "100");
        assert_eq!(american.aperture(5.6), "f/5.6");
        assert_eq!(argentine.aperture(1.8), "f/1,8");
        assert_eq!(american.exposure(1.0 / 60.0), "1/60 s");
        assert_eq!(american.exposure(1.0 / 8_000.0), "1/8000 s");
        assert_eq!(argentine.exposure(2.5), "2,5 s");
        assert_eq!(american.focal_length(35.0), "35 mm");
        assert_eq!(american.bit_rate(6_400_000), "6.4 Mb/s");
        assert_eq!(american.bit_rate(911_600), "912 kb/s");
        assert_eq!(american.bit_rate(1_411_200), "1,411 kb/s");
        assert_eq!(argentine.sample_rate(44_100), "44,1 kHz");
        assert_eq!(american.sample_rate(48_000), "48 kHz");
    }

    #[test]
    fn a_format_can_group_only_the_first_digits() {
        let with = |groups: &[usize]| Regional {
            groups: groups.to_vec(),
            ..Regional::named("en-US")
        };
        assert_eq!(with(&[3]).whole(1_234_567), "1234,567");
        assert_eq!(with(&[0]).whole(1_234_567), "1234567");
        assert_eq!(with(&[]).whole(1_234_567), "1234567");
        assert_eq!(with(&[3, 2, 0]).whole(1_234_567), "12,34,567");
    }

    #[test]
    fn sizes_have_the_unit_that_suits_them() {
        let american = Regional::named("en-US");
        for (bytes, text) in [
            (0, "0 bytes"),
            (1_000, "1,000 bytes"),
            (1_024, "1 KB"),
            (355_000, "347 KB"),
            (1_048_575, "1 MB"),
            (5_033_165, "4.8 MB"),
            (123_731_968, "118 MB"),
            (4_423_816_315, "4.12 GB"),
            (u64::MAX, "16,777,216 TB"),
        ] {
            assert_eq!(american.size(bytes), text);
        }
        assert_eq!(Regional::named("es-AR").size(5_033_165), "4,8 MB");
    }

    #[test]
    fn coordinates_are_never_separated_by_the_mark_of_the_decimals() {
        let place = Location::new(-40.6512, -71.4087).unwrap();
        let write = |name| Regional::named(name).coordinates(place);
        assert_eq!(write("en-US"), "-40.6512, -71.4087");
        assert_eq!(write("es-AR"), "-40,6512; -71,4087");
        let strange = Regional {
            list: ",".to_owned(),
            ..Regional::named("es-AR")
        };
        assert_eq!(strange.coordinates(place), "-40,6512; -71,4087");
    }

    #[test]
    fn dates_are_written_as_in_each_place() {
        let at = DateTime::new([2026, 7, 11, 6, 12, 5]).unwrap();
        let write = |name| Regional::named(name).date_time(at).unwrap();
        assert_eq!(write("en-US"), "7/11/2026 6:12 AM");
        assert_eq!(write("es-ES"), "11/07/2026 6:12");
        assert!(Regional::of_user().date_time(at).unwrap().contains("12"));
    }

    #[test]
    fn a_universal_moment_is_written_in_the_time_of_this_computer() {
        let regional = Regional::named("en-US");
        let at = DateTime::new([2026, 7, 11, 6, 12, 0]).unwrap();
        let time = UNIX_EPOCH + Duration::from_secs(1_783_750_320);
        assert_eq!(
            regional.recorded(Moment::Universal(at)),
            regional.file_time(time)
        );
        assert_eq!(regional.recorded(Moment::There(at)), regional.date_time(at));
        assert!(
            regional
                .file_time(UNIX_EPOCH - Duration::from_secs(86_400 * 2))
                .unwrap()
                .contains("1969")
        );
    }

    #[test]
    fn languages_have_their_name_in_the_language_of_the_texts() {
        for (code, of, name) in [
            ("eng", "en", Some("English")),
            ("eng", "es", Some("Inglés")),
            ("spa", "es", Some("Español")),
            ("es-419", "en", Some("Spanish")),
            ("ger", "en", Some("German")),
            ("jpn", "es", Some("Japonés")),
            ("qaa", "en", Some("Qaa")),
            ("und", "en", None),
            ("", "en", None),
            ("a\0b", "en", None),
            ("english", "en", None),
        ] {
            assert_eq!(language_name(code, of).as_deref(), name, "{code}");
        }
    }

    #[test]
    fn windows_reports_at_least_one_language() {
        let languages = display_languages();
        assert!(!languages.is_empty());
        assert!(
            languages
                .iter()
                .all(|name| name.len() >= 2 && !name.contains('\0'))
        );
    }
}
