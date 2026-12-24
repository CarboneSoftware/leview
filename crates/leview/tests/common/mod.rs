//! What the tests with real workers share.

#[path = "../../src/workers.rs"]
#[allow(dead_code, reason = "not every test uses all of it")]
pub mod workers;

use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::pin;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};
use std::thread::{self, Thread};
use std::time::{Duration, Instant};

use leview_core::Error;

use workers::{ImageWorker, Opened, Pending};

pub const STAGE: [u32; 2] = [1280, 756];
/// More than any request can take, also without optimisation and with every processor busy.
const LIMIT: Duration = Duration::from_secs(60);

pub fn worker() -> ImageWorker {
    ImageWorker::start(env!("CARGO_BIN_EXE_leview").into())
}

pub fn fixture(name: &str) -> PathBuf {
    let path = Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("../../target/fixtures/image")
        .join(name);
    assert!(
        path.exists(),
        "{name} is missing: run `cargo xtask fixtures`"
    );
    path
}

/// Waits for an answer. One that does not come makes the test fail.
pub fn wait<T>(pending: Pending<T>) -> Result<T, Error> {
    struct Unpark(Thread);
    impl Wake for Unpark {
        fn wake(self: Arc<Self>) {
            self.0.unpark();
        }
    }
    let waker = Waker::from(Arc::new(Unpark(thread::current())));
    let mut context = Context::from_waker(&waker);
    let mut pending = pin!(pending);
    let start = Instant::now();
    loop {
        if let Poll::Ready(answer) = pending.as_mut().poll(&mut context) {
            return answer.expect("a request without an answer");
        }
        let left = LIMIT.checked_sub(start.elapsed());
        thread::park_timeout(left.expect("a request without an answer in a minute"));
    }
}

pub fn open(worker: &ImageWorker, name: &str) -> Result<Opened, Error> {
    wait(worker.open(fixture(name), STAGE))
}
