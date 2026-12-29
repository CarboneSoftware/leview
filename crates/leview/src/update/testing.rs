//! Updates without any network, for the tests of the windows.

use std::cell::RefCell;
use std::rc::Rc;
use std::sync::Arc;

use futures_channel::mpsc::{UnboundedReceiver, UnboundedSender, unbounded};
use futures_channel::oneshot;
use gpui::App;
use leview_core::reopen::Reopened;
use leview_core::update::Version;

use super::{Answer, News, Package, Source, Trouble, Updates};

/// What was asked for, and who waits for an answer.
pub struct FakeUpdates {
    pub now: u64,
    pub is_automatic: bool,
    pub asked: usize,
    checks: Vec<oneshot::Sender<Result<Version, Trouble>>>,
    pub fetched: Vec<Version>,
    news: Vec<UnboundedSender<News>>,
    /// The windows that were given to each installer.
    pub installed: Vec<Vec<Reopened>>,
    /// How the start of the installer ends.
    pub start: Result<(), Trouble>,
    /// It does not start until `start_now`.
    pub hold: bool,
    waiting: Option<oneshot::Sender<Result<(), Trouble>>>,
}

impl FakeUpdates {
    pub fn answer(&mut self, answer: Result<&str, Trouble>) {
        let answer = answer.map(|version| Version::parse(version).unwrap());
        self.checks.remove(0).send(answer).unwrap();
    }

    pub fn tell(&self, percent: u8) {
        let news = self.news.last().unwrap();
        news.unbounded_send(News::Percent(percent)).unwrap();
    }

    pub fn start_now(&mut self) {
        let sender = self.waiting.take().unwrap();
        sender.send(self.start).unwrap();
    }

    /// The last download ends.
    pub fn end(&mut self, trouble: Option<Trouble>) {
        let version = *self.fetched.last().unwrap();
        let package = Package {
            version,
            path: version.installer().into(),
            _file: None,
        };
        let done = trouble.map_or(Ok(Arc::new(package)), Err);
        let news = self.news.pop().unwrap();
        news.unbounded_send(News::Done(done)).unwrap();
    }
}

struct Shared(Rc<RefCell<FakeUpdates>>);

impl Source for Shared {
    fn is_automatic(&self) -> bool {
        self.0.borrow().is_automatic
    }

    fn latest(&self) -> Answer<Version> {
        let mut updates = self.0.borrow_mut();
        let (sender, answer) = oneshot::channel();
        updates.asked += 1;
        updates.checks.push(sender);
        answer
    }

    fn fetch(&self, version: Version) -> UnboundedReceiver<News> {
        let mut updates = self.0.borrow_mut();
        let (sender, news) = unbounded();
        updates.fetched.push(version);
        updates.news.push(sender);
        news
    }

    fn install(&self, package: Arc<Package>, windows: Vec<Reopened>) -> Answer<()> {
        let mut updates = self.0.borrow_mut();
        assert_eq!(updates.fetched.last(), Some(&package.version));
        updates.installed.push(windows);
        let (sender, answer) = oneshot::channel();
        if updates.hold {
            updates.waiting = Some(sender);
        } else {
            sender.send(updates.start).unwrap();
        }
        answer
    }

    fn remember(&self, windows: Vec<Reopened>) -> Answer<()> {
        self.0.borrow_mut().installed.push(windows);
        let (sender, answer) = oneshot::channel();
        sender.send(Ok(())).unwrap();
        answer
    }

    fn now(&self) -> u64 {
        self.0.borrow().now
    }
}

pub fn use_fake_updates(cx: &mut App) -> Rc<RefCell<FakeUpdates>> {
    let updates = Rc::new(RefCell::new(FakeUpdates {
        now: 1_798_000_000_000,
        is_automatic: true,
        asked: 0,
        checks: Vec::new(),
        fetched: Vec::new(),
        news: Vec::new(),
        installed: Vec::new(),
        start: Ok(()),
        hold: false,
        waiting: None,
    }));
    cx.set_global(Updates::new(Rc::new(Shared(updates.clone()))));
    updates
}
