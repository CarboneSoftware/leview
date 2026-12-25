//! Which windows open when the user opens several files together (FR-02).

use crate::formats::Family;

/// More windows than these for images and videos are only opened if the user says so.
pub const MAX_WINDOWS: usize = 10;

/// `T` is a file, however who uses this has it.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct OpenPlan<T> {
    /// Images, videos and what is of no known kind, which has a window to say so. One window for each.
    pub media: Vec<T>,
    /// They share one window, with a queue of exactly these.
    pub songs: Vec<T>,
}

impl<T> OpenPlan<T> {
    /// `files` keep their order.
    pub fn new(files: impl IntoIterator<Item = (Option<Family>, T)>) -> Self {
        let mut plan = Self {
            media: Vec::new(),
            songs: Vec::new(),
        };
        for (family, file) in files {
            match family {
                Some(Family::Audio) => plan.songs.push(file),
                Some(Family::Image | Family::Video) | None => plan.media.push(file),
            }
        }
        plan
    }

    /// How many windows it opens.
    pub fn windows(&self) -> usize {
        self.media.len() + usize::from(!self.songs.is_empty())
    }

    /// Whether the user has to agree first.
    pub fn needs_confirmation(&self) -> bool {
        self.media.len() > MAX_WINDOWS
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn plan(kinds: &str) -> OpenPlan<usize> {
        OpenPlan::new(kinds.chars().enumerate().map(|(place, kind)| {
            let family = match kind {
                'i' => Some(Family::Image),
                'v' => Some(Family::Video),
                's' => Some(Family::Audio),
                _ => None,
            };
            (family, place)
        }))
    }

    #[test]
    fn songs_share_a_window_and_the_rest_have_their_own() {
        for (kinds, media, songs, windows) in [
            ("ssssssssss", vec![], (0..10).collect(), 1),
            ("iii", vec![0, 1, 2], vec![], 3),
            ("sisvss", vec![1, 3], vec![0, 2, 4, 5], 3),
            ("x", vec![0], vec![], 1),
            ("", vec![], vec![], 0),
        ] {
            let plan = plan(kinds);
            assert_eq!((&plan.media, &plan.songs), (&media, &songs), "{kinds}");
            assert_eq!(plan.windows(), windows);
            assert!(!plan.needs_confirmation());
        }
    }

    #[test]
    fn many_windows_need_the_user_to_agree() {
        assert!(!plan("iiiiiiiiiv").needs_confirmation());
        assert!(plan("iiiiiiiiivv").needs_confirmation());
        // A song more is not a window more.
        assert!(!plan(&"s".repeat(500)).needs_confirmation());
        let both = plan("iiiiiiiiiiiiiiss");
        assert!(both.needs_confirmation());
        assert_eq!(both.windows(), 15);
    }
}
