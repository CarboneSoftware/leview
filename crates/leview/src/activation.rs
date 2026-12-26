//! The files that come from File Explorer, on their way to the windows (architecture, section 5.6).

use std::io;
use std::path::PathBuf;
use std::sync::mpsc::{self, Receiver};
use std::thread;
use std::time::{Duration, Instant};

use futures_channel::mpsc::{UnboundedReceiver, unbounded};
use gpui::{App, Global};
use leview_win::activation::{Request, Server};

use crate::app::{self, Origin};

/// How long a process that COM started waits for its first files, which come as soon as it is ready. It has to end in
/// 10 seconds, and Windows takes 2 of them to start a program that it has not seen before.
const FIRST: Duration = Duration::from_secs(5);
/// How long it waits after that, if File Explorer is still about to give them.
const NEXT: Duration = Duration::from_secs(10);
const STEP: Duration = Duration::from_millis(10);

/// What receives them, from before there is anyone to open them.
pub struct Activation {
    server: Server,
    requests: UnboundedReceiver<Request>,
    arrived: Receiver<()>,
}

/// The server while the program runs. There is none in an instance that does not serve File Explorer.
struct Serving(Server);

impl Global for Serving {}

impl Activation {
    pub fn start() -> io::Result<Self> {
        let (sender, requests) = unbounded();
        let (tell, arrived) = mpsc::channel();
        let server = Server::start(move |request| {
            // If nobody receives it, this process has given up and is ending.
            let _ = sender.unbounded_send(request);
            let _ = tell.send(());
        })?;
        Ok(Self {
            server,
            requests,
            arrived,
        })
    }

    /// Waits for the files that COM started this process for.
    pub fn first(&mut self) -> Option<Vec<PathBuf>> {
        let _ = self.arrived.recv_timeout(FIRST);
        self.next()
    }

    /// The next files, or nothing if there will not be any more: then this process can end.
    pub fn next(&mut self) -> Option<Vec<PathBuf>> {
        let start = Instant::now();
        loop {
            // In this order: a request that has not been taken keeps the server from being free.
            let is_free = self.server.release();
            if let Ok(request) = self.requests.try_recv() {
                self.server.hold();
                return Some(request.paths);
            }
            if is_free || start.elapsed() > NEXT {
                return None;
            }
            thread::sleep(STEP);
        }
    }

    /// From here on, opens what comes.
    pub fn follow(self, cx: &mut App) {
        let Self {
            server,
            mut requests,
            ..
        } = self;
        cx.set_global(Serving(server));
        cx.spawn(async move |cx| {
            while let Ok(request) = requests.recv().await {
                cx.update(|cx| {
                    Self::hold(cx);
                    app::open(request.paths, Origin::Outside, cx);
                });
            }
        })
        .detach();
    }

    /// There is going to be a window.
    pub fn hold(cx: &App) {
        if let Some(Serving(server)) = cx.try_global::<Serving>() {
            server.hold();
        }
    }

    /// There are no windows. Returns whether the program can end without losing any file.
    pub fn release(cx: &App) -> bool {
        cx.try_global::<Serving>()
            .is_none_or(|Serving(server)| server.release())
    }
}
