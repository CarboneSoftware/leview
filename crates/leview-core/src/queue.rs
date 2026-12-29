//! The songs of a music window: which one plays, and which one is next (FR-34, FR-35).

use std::path::{Path, PathBuf};

use serde::{Deserialize, Serialize};

/// Before this point of a song, Previous goes to the song before it. After it, the song starts again.
pub const RESTART_MS: u64 = 3_000;

/// What happens when a song ends.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Repeat {
    /// The next one plays, and after the last one there is silence.
    #[default]
    Off,
    /// After the last one comes the first one.
    All,
    /// The same one plays again.
    One,
}

impl Repeat {
    /// The one that the button of the player goes to.
    pub fn next(self) -> Self {
        match self {
            Self::Off => Self::All,
            Self::All => Self::One,
            Self::One => Self::Off,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct Song {
    path: PathBuf,
    /// It was its turn and it could not be played.
    failed: bool,
}

/// What happens to a queue when one of its songs is taken out.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub enum Removed {
    /// The current song goes on.
    Other,
    /// Another song is the current one, and it has to play.
    Current,
    /// It was the only one, so it is still there.
    Everything,
}

/// It always has a current song. It knows nothing about disks nor players: who uses it says when a song has
/// ended or cannot be played, and plays [`Queue::current`] when a function says that there is something to play.
#[derive(Clone, Debug)]
pub struct Queue {
    /// In the order in which they were given.
    songs: Vec<Song>,
    /// The number in `songs` of what plays in each place.
    order: Vec<usize>,
    /// The place of the current song.
    place: usize,
    shuffled: bool,
    repeat: Repeat,
    /// The user went back to reach the current song.
    backwards: bool,
    /// Some song has really played.
    heard: bool,
    random: Random,
}

impl Queue {
    /// These songs, in this order, from the first one. `seed` makes each shuffle different.
    pub fn new(first: PathBuf, others: impl IntoIterator<Item = PathBuf>, seed: u64) -> Self {
        let songs: Vec<_> = std::iter::once(first).chain(others).map(song).collect();
        Self {
            order: (0..songs.len()).collect(),
            songs,
            place: 0,
            shuffled: false,
            repeat: Repeat::Off,
            backwards: false,
            heard: false,
            random: Random(seed),
        }
    }

    /// The one that [`Queue::songs`], [`Queue::current_song`] and [`Queue::order`] say, as it was. Nothing if they do not
    /// go together.
    pub fn restore(
        songs: Vec<PathBuf>,
        current: usize,
        order: Option<Vec<usize>>,
        repeat: Repeat,
        seed: u64,
    ) -> Option<Self> {
        let shuffled = order.is_some();
        let order = order.unwrap_or_else(|| (0..songs.len()).collect());
        if order.len() != songs.len() {
            return None;
        }
        let mut is_there = vec![false; songs.len()];
        for song in &order {
            // Each one, and only once.
            if std::mem::replace(is_there.get_mut(*song)?, true) {
                return None;
            }
        }
        Some(Self {
            place: order.iter().position(|song| *song == current)?,
            songs: songs.into_iter().map(song).collect(),
            order,
            shuffled,
            repeat,
            backwards: false,
            heard: false,
            random: Random(seed),
        })
    }

    /// The songs in the order in which they were given.
    pub fn songs(&self) -> impl Iterator<Item = &Path> {
        self.songs.iter().map(|song| song.path.as_path())
    }

    /// The number of the current one in [`Queue::songs`].
    pub fn current_song(&self) -> usize {
        self.order[self.place]
    }

    /// The numbers in [`Queue::songs`] of what plays in each place, if it is not in their order.
    pub fn order(&self) -> Option<&[usize]> {
        self.shuffled.then_some(&self.order)
    }

    /// Puts other songs around the current one, which goes on: `songs` in their order, where it is in the place
    /// `current`. Nothing happens if there is no such place.
    pub fn surround(&mut self, songs: Vec<PathBuf>, current: usize) {
        if current >= songs.len() {
            return;
        }
        let failed = self.is_failed(self.place);
        self.songs = songs.into_iter().map(song).collect();
        self.songs[current].failed = failed;
        self.order = (0..self.songs.len()).collect();
        self.place = current;
        if self.shuffled {
            self.shuffle_rest();
        }
    }

    pub fn len(&self) -> usize {
        self.order.len()
    }

    /// Never: there is always a current song.
    pub fn is_empty(&self) -> bool {
        self.order.is_empty()
    }

    /// The song that plays in a place, counted from 0.
    pub fn song(&self, place: usize) -> Option<&Path> {
        Some(&self.songs[*self.order.get(place)?].path)
    }

    pub fn is_failed(&self, place: usize) -> bool {
        self.order
            .get(place)
            .is_some_and(|song| self.songs[*song].failed)
    }

    pub fn place(&self) -> usize {
        self.place
    }

    pub fn current(&self) -> &Path {
        &self.songs[self.order[self.place]].path
    }

    pub fn is_shuffled(&self) -> bool {
        self.shuffled
    }

    pub fn repeat(&self) -> Repeat {
        self.repeat
    }

    pub fn set_repeat(&mut self, repeat: Repeat) {
        self.repeat = repeat;
    }

    /// Puts all the other songs after the current one, in any order, or returns them to theirs.
    pub fn set_shuffled(&mut self, shuffled: bool) {
        if self.shuffled == shuffled {
            return;
        }
        self.shuffled = shuffled;
        if shuffled {
            self.shuffle_rest();
        } else {
            self.place = self.order[self.place];
            self.order = (0..self.songs.len()).collect();
        }
    }

    fn shuffle_rest(&mut self) {
        self.order.swap(0, self.place);
        self.place = 0;
        self.random.shuffle(&mut self.order[1..]);
    }

    /// Whether [`Queue::forward`] has where to go.
    pub fn has_next(&self) -> bool {
        self.after().is_some() || self.repeat == Repeat::All && self.before().is_some()
    }

    /// Whether [`Queue::back`] has where to go from the beginning of the current song.
    pub fn has_previous(&self) -> bool {
        self.before().is_some() || self.repeat == Repeat::All && self.after().is_some()
    }

    /// Goes to the next song because the user asks for it. It says whether there is one.
    pub fn forward(&mut self) -> bool {
        self.backwards = false;
        self.has_next() && self.go_on()
    }

    /// The current song has ended. It says whether there is something to play, which can be the same one.
    pub fn advance(&mut self) -> bool {
        self.backwards = false;
        if self.repeat == Repeat::One && !self.is_failed(self.place) {
            return true;
        }
        self.go_on()
    }

    /// Goes back because the user asks for it, with the current song at that point. It says whether there is
    /// another song to play. If not, the current one starts again.
    pub fn back(&mut self, position_ms: u64) -> bool {
        if position_ms >= RESTART_MS {
            return false;
        }
        let last = || self.last_playable().filter(|last| *last > self.place);
        let previous = match self.before() {
            None if self.repeat == Repeat::All => last(),
            previous => previous,
        };
        let Some(previous) = previous else {
            return false;
        };
        self.place = previous;
        self.backwards = true;
        true
    }

    /// The current song has really played, and not only been opened.
    pub fn sounded(&mut self) {
        self.heard = true;
    }

    /// The current song cannot be played. It goes to another one, on the side to which the user was going. If there is
    /// none and nothing has played yet, it tries those before the first one that was opened. It says whether there is
    /// one: each song fails once at most, so this ends.
    pub fn skip(&mut self) -> bool {
        let song = self.order[self.place];
        self.songs[song].failed = true;
        if self.backwards
            && let Some(previous) = self.before()
        {
            self.place = previous;
            return true;
        }
        self.backwards = false;
        if self.go_on() {
            return true;
        }
        let first = self.playable().next().filter(|_| !self.heard);
        self.place = first.unwrap_or(self.place);
        first.is_some()
    }

    /// Whether every song has failed.
    pub fn is_hopeless(&self) -> bool {
        self.songs.iter().all(|song| song.failed)
    }

    /// Goes to the song of a place because the user has picked it. One that failed has another chance.
    pub fn pick(&mut self, place: usize) {
        let Some(song) = self.order.get(place).copied() else {
            return;
        };
        self.backwards = false;
        self.songs[song].failed = false;
        if !self.shuffled || place == self.place {
            self.place = place;
            return;
        }
        // It comes after the current one, so that those between them still have their turn, and those before
        // them have no other.
        self.order.remove(place);
        if place > self.place {
            self.place += 1;
        }
        self.order.insert(self.place, song);
    }

    /// The user has made another song from the current one, and it is its turn: it goes after it. If it was already there,
    /// it is as if the user had picked it.
    pub fn play_after(&mut self, path: PathBuf) {
        let has_it = |place: &usize| self.song(*place) == Some(&path);
        if let Some(place) = (0..self.len()).find(has_it) {
            return self.pick(place);
        }
        self.backwards = false;
        let new = self.order[self.place] + 1;
        for other in self.order.iter_mut().filter(|other| **other >= new) {
            *other += 1;
        }
        self.songs.insert(new, song(path));
        self.place += 1;
        self.order.insert(self.place, new);
    }

    /// Takes out a song that has been deleted. If it was the current one, the next one takes its place, or the one
    /// before it if there are no more.
    pub fn remove(&mut self, path: &Path) -> Removed {
        if self.songs.iter().all(|song| song.path == path) {
            return Removed::Everything;
        }
        let mut removed = Removed::Other;
        while let Some(song) = self.songs.iter().position(|song| song.path == path) {
            self.songs.remove(song);
            let place = self.order.iter().position(|other| *other == song);
            self.order.retain(|other| *other != song);
            for other in self.order.iter_mut().filter(|other| **other > song) {
                *other -= 1;
            }
            match place {
                Some(place) if place < self.place => self.place -= 1,
                Some(place) if place == self.place => {
                    removed = Removed::Current;
                    self.backwards = false;
                    self.place = self.instead_of(place);
                }
                _ => {}
            }
        }
        removed
    }

    /// The song that plays after the one that was in a place, which is now that of the next one.
    fn instead_of(&self, place: usize) -> usize {
        let next = self.playable().find(|other| *other >= place);
        let first = || self.playable().next();
        let previous = || self.playable().rfind(|other| *other < place);
        let other = match self.repeat {
            Repeat::All => next.or_else(first),
            Repeat::Off | Repeat::One => next.or_else(previous),
        };
        // If none of them can be played, it is the turn of the nearest one to fail.
        other.unwrap_or(place.min(self.order.len().saturating_sub(1)))
    }

    /// Goes to the next song that can be played, or to the first one of another round.
    fn go_on(&mut self) -> bool {
        if let Some(next) = self.after() {
            self.place = next;
            return true;
        }
        if self.repeat != Repeat::All || self.is_hopeless() {
            return false;
        }
        if self.shuffled {
            self.shuffle_all();
        }
        let first = self.playable().next();
        self.place = first.unwrap_or(self.place);
        true
    }

    /// Another order for another round. The song that has just ended does not come first, if there are others.
    fn shuffle_all(&mut self) {
        let last = self.order[self.place];
        self.random.shuffle(&mut self.order);
        let [first, second] = {
            let mut playable = self.playable();
            [playable.next(), playable.next()]
        };
        if let (Some(first), Some(second)) = (first, second)
            && self.order[first] == last
        {
            self.order.swap(first, second);
        }
    }

    /// The places of the songs that have not failed.
    fn playable(&self) -> impl DoubleEndedIterator<Item = usize> {
        (0..self.order.len()).filter(|place| !self.songs[self.order[*place]].failed)
    }

    fn last_playable(&self) -> Option<usize> {
        self.playable().next_back()
    }

    fn after(&self) -> Option<usize> {
        (self.place + 1..self.order.len()).find(|place| !self.is_failed(*place))
    }

    fn before(&self) -> Option<usize> {
        (0..self.place).rev().find(|place| !self.is_failed(*place))
    }
}

fn song(path: PathBuf) -> Song {
    Song {
        path,
        failed: false,
    }
}

/// Numbers that look random, which is enough to shuffle songs (SplitMix64).
#[derive(Clone, Debug)]
struct Random(u64);

impl Random {
    fn next(&mut self) -> u64 {
        self.0 = self.0.wrapping_add(0x9E37_79B9_7F4A_7C15);
        let mut mixed = self.0;
        mixed = (mixed ^ (mixed >> 30)).wrapping_mul(0xBF58_476D_1CE4_E5B9);
        mixed = (mixed ^ (mixed >> 27)).wrapping_mul(0x94D0_49BB_1331_11EB);
        mixed ^ (mixed >> 31)
    }

    /// Every order is as likely as any other (Fisher and Yates).
    fn shuffle(&mut self, songs: &mut [usize]) {
        for last in (1..songs.len()).rev() {
            let other = self.next() % (last as u64 + 1);
            songs.swap(last, other as usize);
        }
    }
}

#[cfg(test)]
mod tests {
    use std::collections::BTreeSet;

    use super::*;

    fn paths(count: usize) -> Vec<PathBuf> {
        (1..=count).map(|n| n.to_string().into()).collect()
    }

    fn queue(count: usize) -> Queue {
        let mut songs = paths(count).into_iter();
        Queue::new(songs.next().unwrap(), songs, 7)
    }

    fn name(queue: &Queue) -> String {
        queue.current().to_str().unwrap().to_owned()
    }

    /// In playing order.
    fn names(queue: &Queue) -> Vec<String> {
        (0..queue.len())
            .map(|place| queue.song(place).unwrap().to_str().unwrap().to_owned())
            .collect()
    }

    /// What plays by itself from the current song until the end, or until that many songs.
    fn listen(queue: &mut Queue, most: usize) -> Vec<String> {
        let mut heard = vec![name(queue)];
        while heard.len() < most && queue.advance() {
            heard.push(name(queue));
        }
        heard
    }

    #[test]
    fn songs_follow_each_other_and_stop_at_the_end() {
        let mut queue = queue(4);
        assert_eq!(listen(&mut queue, 10), ["1", "2", "3", "4"]);
        assert_eq!(name(&queue), "4", "it stays at the last one");
        assert!(!queue.has_next() && !queue.forward());
    }

    #[test]
    fn a_folder_is_put_around_the_song_that_already_plays() {
        let mut queue = Queue::new("4".into(), [], 7);
        assert!(!queue.has_next());
        queue.surround(paths(12), 3);
        assert_eq!((name(&queue).as_str(), queue.place()), ("4", 3));
        assert!(queue.advance());
        assert_eq!(name(&queue), "5");
        assert!(queue.back(0) && queue.back(0));
        assert_eq!(name(&queue), "3");

        queue.surround(paths(2), 2);
        assert_eq!(queue.len(), 12, "there is no such place");
    }

    #[test]
    fn if_nothing_plays_the_earlier_songs_are_tried_too() {
        let middle = || {
            let mut queue = Queue::new("3".into(), [], 7);
            queue.surround(paths(4), 2);
            queue
        };
        let mut hopeless = middle();
        let mut tried = vec![name(&hopeless)];
        while hopeless.skip() {
            tried.push(name(&hopeless));
        }
        assert_eq!(tried, ["3", "4", "1", "2"]);
        assert!(hopeless.is_hopeless());

        // One of them plays, and there is nothing after it that has not failed.
        let mut queue = middle();
        assert!(queue.skip() && queue.skip());
        queue.sounded();
        assert_eq!(listen(&mut queue, 10), ["1", "2"]);

        // Once something has played, the end is the end.
        let mut queue = middle();
        queue.sounded();
        assert!(queue.advance());
        assert!(!queue.skip());
        assert_eq!(name(&queue), "4");
    }

    #[test]
    fn a_folder_that_arrives_late_respects_what_the_user_chose() {
        let mut queue = Queue::new("4".into(), [], 7);
        queue.set_shuffled(true);
        queue.set_repeat(Repeat::All);
        queue.surround(paths(12), 3);
        assert_eq!((name(&queue).as_str(), queue.place()), ("4", 0));
        let heard: BTreeSet<_> = listen(&mut queue, 12).into_iter().collect();
        assert_eq!(heard.len(), 12);
        assert!(queue.is_shuffled() && queue.repeat() == Repeat::All);
    }

    #[test]
    fn previous_restarts_a_song_that_has_played_for_three_seconds() {
        let mut queue = queue(3);
        queue.advance();
        assert!(!queue.back(RESTART_MS));
        assert_eq!(name(&queue), "2");
        assert!(queue.back(RESTART_MS - 1));
        assert_eq!(name(&queue), "1");
        assert!(!queue.back(0), "there is nothing before the first one");
        assert_eq!(name(&queue), "1");
        queue.set_repeat(Repeat::All);
        assert!(queue.back(0));
        assert_eq!(name(&queue), "3");
    }

    #[test]
    fn repeating_one_song_does_not_keep_the_user_in_it() {
        let mut queue = queue(3);
        queue.set_repeat(Repeat::One);
        assert_eq!(listen(&mut queue, 4), ["1"; 4]);
        assert!(queue.forward());
        assert_eq!(listen(&mut queue, 3), ["2"; 3]);
        assert!(
            queue.forward() && !queue.forward(),
            "the last one is the last one"
        );
        assert_eq!(name(&queue), "3");
    }

    #[test]
    fn repeating_all_starts_again_after_the_last_one() {
        let mut queue = queue(3);
        queue.set_repeat(Repeat::All);
        assert_eq!(listen(&mut queue, 7), ["1", "2", "3", "1", "2", "3", "1"]);

        let mut alone = self::queue(1);
        alone.set_repeat(Repeat::All);
        assert!(!alone.has_next(), "there is no other one");
        assert_eq!(listen(&mut alone, 3), ["1"; 3]);
    }

    #[test]
    fn the_button_goes_through_the_three_ways_to_repeat() {
        let mut repeat = Repeat::default();
        let seen = [(); 4].map(|()| {
            repeat = repeat.next();
            repeat
        });
        assert_eq!(seen, [Repeat::All, Repeat::One, Repeat::Off, Repeat::All]);
    }

    #[test]
    fn shuffled_songs_play_once_each_before_any_repeats() {
        for seed in 0..50 {
            let mut songs = paths(9).into_iter();
            let mut queue = Queue::new(songs.next().unwrap(), songs, seed);
            queue.forward();
            queue.set_shuffled(true);
            assert_eq!(name(&queue), "2", "the current one goes on");
            queue.set_repeat(Repeat::All);
            let heard = listen(&mut queue, 9 * 4);
            for round in heard.chunks(9) {
                let different: BTreeSet<_> = round.iter().collect();
                assert_eq!(different.len(), 9, "{heard:?}");
            }
            assert!(heard.windows(2).all(|two| two[0] != two[1]), "{heard:?}");
            assert_ne!(heard[..9], heard[9..18], "each round has its order");
        }
    }

    #[test]
    fn without_shuffle_the_songs_return_to_their_order() {
        let mut queue = queue(8);
        queue.set_shuffled(true);
        assert_ne!(names(&queue), names(&self::queue(8)));
        queue.advance();
        let current = name(&queue);
        queue.set_shuffled(false);
        assert_eq!(names(&queue), names(&self::queue(8)));
        assert_eq!(name(&queue), current);
    }

    #[test]
    fn a_picked_song_plays_and_the_queue_goes_on_from_it() {
        let mut queue = queue(5);
        queue.pick(3);
        assert_eq!(listen(&mut queue, 9), ["4", "5"]);
        queue.pick(9);
        assert_eq!(name(&queue), "5", "there is no such place");
    }

    #[test]
    fn a_song_picked_during_a_shuffle_takes_no_turn_from_the_others() {
        for picked in 0..8 {
            let mut queue = queue(8);
            queue.set_shuffled(true);
            let before: Vec<_> = listen(&mut queue, 4);
            let song = queue.song(picked).unwrap().to_str().unwrap().to_owned();
            queue.pick(picked);
            assert_eq!(name(&queue), song);
            let after = listen(&mut queue, 20);
            let all: BTreeSet<_> = before.iter().chain(&after).collect();
            assert_eq!(all.len(), 8, "picked {picked}");
            let different: BTreeSet<_> = after[1..].iter().collect();
            assert_eq!(different.len(), after.len() - 1);
            assert!(after[1..].iter().all(|song| !before.contains(song)));
        }
    }

    #[test]
    fn songs_that_cannot_be_played_are_passed_over() {
        let mut queue = queue(5);
        queue.sounded();
        assert!(queue.forward() && queue.skip());
        assert_eq!(name(&queue), "3");
        assert!(queue.is_failed(1) && !queue.is_failed(2));
        // From now on, nobody meets it.
        assert!(queue.back(0));
        assert_eq!(name(&queue), "1");
        assert!(queue.forward());
        assert_eq!(name(&queue), "3");

        queue.pick(4);
        assert!(!queue.skip(), "it was the last one");
        assert!(!queue.is_hopeless() && !queue.has_next());
        queue.set_repeat(Repeat::All);
        assert_eq!(listen(&mut queue, 4), ["5", "1", "3", "4"]);
        // The user may have repaired it.
        queue.pick(1);
        assert!(!queue.is_failed(1));
    }

    #[test]
    fn a_song_that_fails_on_the_way_back_does_not_send_the_user_forward() {
        let mut queue = queue(4);
        queue.pick(3);
        assert!(queue.back(0) && queue.skip());
        assert_eq!(name(&queue), "2");
        assert!(queue.back(0) && queue.skip());
        assert_eq!(name(&queue), "2", "there is nothing before the first one");
    }

    #[test]
    fn a_queue_where_nothing_can_be_played_ends() {
        for repeat in [Repeat::Off, Repeat::All, Repeat::One] {
            for shuffled in [false, true] {
                let mut queue = queue(6);
                queue.set_repeat(repeat);
                queue.set_shuffled(shuffled);
                let mut tries = 1;
                while queue.skip() {
                    tries += 1;
                }
                assert_eq!(tries, 6);
                assert!(queue.is_hopeless() && !queue.has_next());
                assert!(!queue.forward() && !queue.advance() && !queue.back(0));
            }
        }
        let mut alone = queue(1);
        alone.set_repeat(Repeat::All);
        assert!(!alone.skip() && alone.is_hopeless());
    }

    #[test]
    fn a_deleted_song_leaves_its_turn_to_the_next_one() {
        let mut queue = queue(5);
        queue.pick(2);
        // One that is not playing.
        assert_eq!(queue.remove(Path::new("1")), Removed::Other);
        assert_eq!((name(&queue).as_str(), queue.place()), ("3", 1));
        assert_eq!(queue.remove(Path::new("nothing")), Removed::Other);
        // The next one, or the one before the last one.
        assert_eq!(queue.remove(Path::new("3")), Removed::Current);
        assert_eq!(name(&queue), "4");
        queue.pick(2);
        assert_eq!(name(&queue), "5");
        assert_eq!(queue.remove(Path::new("5")), Removed::Current);
        assert_eq!(name(&queue), "4");
        assert_eq!(queue.remove(Path::new("4")), Removed::Current);
        assert_eq!(name(&queue), "2");
        assert_eq!(queue.remove(Path::new("2")), Removed::Everything);
        assert_eq!((name(&queue).as_str(), queue.len()), ("2", 1));
    }

    #[test]
    fn a_deleted_song_passes_its_turn_over_those_that_fail_and_goes_round() {
        let mut queue = queue(4);
        queue.sounded();
        assert!(queue.forward() && queue.skip());
        assert!(queue.back(0));
        assert_eq!(name(&queue), "1");
        assert_eq!(queue.remove(Path::new("1")), Removed::Current);
        assert_eq!(name(&queue), "3", "the second one fails");
        queue.set_repeat(Repeat::All);
        queue.pick(2);
        assert_eq!(queue.remove(Path::new("4")), Removed::Current);
        assert_eq!(name(&queue), "3", "the first one that can be played");
    }

    #[test]
    fn a_shuffled_queue_loses_only_the_deleted_song() {
        for deleted in 1..=8 {
            let mut queue = queue(8);
            queue.pick(3);
            queue.set_shuffled(true);
            listen(&mut queue, 3);
            let (current, deleted) = (name(&queue), deleted.to_string());
            let next = queue.song(queue.place() + 1).unwrap().to_owned();
            let removed = queue.remove(Path::new(&deleted));
            if deleted == current {
                assert_eq!(removed, Removed::Current);
                assert_eq!(queue.current(), next);
            } else {
                assert_eq!(removed, Removed::Other);
                assert_eq!(name(&queue), current);
            }
            let all: BTreeSet<_> = (0..queue.len()).map(|place| queue.song(place)).collect();
            assert_eq!(all.len(), 7);
            assert!(!all.contains(&Some(Path::new(&deleted))));
        }
    }

    #[test]
    fn what_was_made_of_a_song_goes_after_it() {
        for is_shuffled in [false, true] {
            let mut queue = queue(5);
            queue.pick(2);
            queue.set_shuffled(is_shuffled);
            queue.set_repeat(Repeat::All);
            let songs = |queue: &Queue| {
                let songs = (0..queue.len()).filter_map(|place| queue.song(place));
                songs.map(Path::to_owned).collect::<Vec<_>>()
            };
            let mut expected = songs(&queue);
            let place = queue.place();
            queue.play_after("copy".into());
            expected.insert(place + 1, "copy".into());
            assert_eq!(songs(&queue), expected);
            assert_eq!((name(&queue).as_str(), queue.place()), ("copy", place + 1));
            assert_eq!(queue.is_shuffled(), is_shuffled);
            // It is there also in the order in which they were given.
            queue.set_shuffled(false);
            let all: Vec<_> = ["1", "2", "3", "copy", "4", "5"].map(PathBuf::from).into();
            assert_eq!(songs(&queue), all);
            assert!(queue.back(0));
            assert_eq!(name(&queue), "3");
            // The next time it is over that one.
            queue.play_after("copy".into());
            assert_eq!((name(&queue).as_str(), queue.len()), ("copy", 6));
        }
    }

    #[test]
    fn it_comes_back_as_it_was() {
        let again = |queue: &Queue| {
            let songs = queue.songs().map(Path::to_owned).collect();
            let order = queue.order().map(<[usize]>::to_vec);
            Queue::restore(songs, queue.current_song(), order, queue.repeat(), 1).unwrap()
        };
        let mut before = queue(5);
        before.pick(2);
        before.set_repeat(Repeat::All);
        let after = again(&before);
        assert_eq!((name(&after), after.place()), ("3".to_owned(), 2));
        assert_eq!(after.repeat(), Repeat::All);
        assert!(!after.is_shuffled());

        before.set_shuffled(true);
        assert!(before.forward());
        let mut after = again(&before);
        assert_eq!(names(&after), names(&before));
        assert_eq!(after.place(), before.place());
        after.set_shuffled(false);
        assert_eq!(names(&after), ["1", "2", "3", "4", "5"]);

        for (current, order) in [
            (5, None),
            (0, Some(vec![0, 1, 2])),
            (0, Some(vec![0, 1, 2, 3, 3])),
            (0, Some(vec![0, 1, 2, 3, 5])),
        ] {
            assert!(Queue::restore(paths(5), current, order, Repeat::Off, 1).is_none());
        }
        assert!(Queue::restore(Vec::new(), 0, None, Repeat::Off, 1).is_none());
    }
}
