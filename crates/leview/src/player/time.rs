//! The times of a player, as the user reads them (FR-22, FR-23).

const HOUR: u64 = 3600;

/// `h:mm:ss` in a file of one hour or more, and `m:ss` in the others.
pub fn clock(seconds: u64, total: u64) -> String {
    let (minutes, rest) = (seconds / 60, seconds % 60);
    if has_hours(total) {
        format!("{}:{:02}:{rest:02}", minutes / 60, minutes % 60)
    } else {
        format!("{minutes}:{rest:02}")
    }
}

/// The same with tenths of a second, from thousandths. `mark` goes before them.
pub fn precise(ms: u64, total_ms: u64, mark: &str) -> String {
    let tenth = ms / 100 % 10;
    format!("{}{mark}{tenth}", clock(ms / 1000, total_ms / 1000))
}

/// Whether the times of a file of that many seconds have hours.
pub fn has_hours(total: u64) -> bool {
    total >= HOUR
}

/// The time that is left, which goes down as the elapsed one goes up.
pub fn remaining(elapsed: u64, total: u64) -> String {
    format!("-{}", clock(total.saturating_sub(elapsed), total))
}

/// Whole seconds of the length of a file.
pub fn total(duration_ms: u64) -> u64 {
    duration_ms.saturating_add(500) / 1000
}

/// Whole seconds that have passed, never more than the total.
pub fn elapsed(position_ms: u64, total: u64) -> u64 {
    (position_ms / 1000).min(total)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn hours_appear_only_in_files_that_have_them() {
        assert_eq!(clock(0, 600), "0:00");
        assert_eq!(clock(61, 600), "1:01");
        assert_eq!(clock(3599, 3599), "59:59");
        assert_eq!(clock(61, 3600), "0:01:01");
        assert_eq!(clock(36_061, 40_000), "10:01:01");
    }

    #[test]
    fn a_cut_is_said_with_tenths() {
        assert_eq!(precise(127_290, 600_000, "."), "2:07.2");
        assert_eq!(precise(0, 600_000, ","), "0:00,0");
        assert_eq!(precise(127_290, 3_600_000, ","), "0:02:07,2");
    }

    #[test]
    fn both_times_always_add_up_to_the_total() {
        let total = total(600_020);
        assert_eq!(clock(total, total), "10:00");
        let elapsed = elapsed(240_900, total);
        assert_eq!(clock(elapsed, total), "4:00");
        assert_eq!(remaining(elapsed, total), "-6:00");
        assert_eq!(remaining(self::elapsed(600_400, total), total), "-0:00");
        assert_eq!(self::total(599_980), 600);
        assert_eq!(self::total(400), 0);
    }
}
