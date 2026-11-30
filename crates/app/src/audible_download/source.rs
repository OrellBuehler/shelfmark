use std::path::Path;
use std::sync::Mutex;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use shelfmark_audible::{
    Account, Error, License, Product, Quality, cancellable, download, fetch_cover, fetch_product,
    request_license,
};

use crate::lock;

const PAUSE: Duration = Duration::from_secs(3);
const CHECK: Duration = Duration::from_millis(100);

pub(crate) fn block_on<T>(
    request: impl Future<Output = shelfmark_audible::Result<T>>,
) -> shelfmark_audible::Result<T> {
    let runtime = tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()?;
    let answer = runtime.block_on(request);
    runtime.shutdown_background();
    answer
}

pub trait Source {
    fn license(&self, asin: &str) -> shelfmark_audible::Result<License>;
    fn product(&self, asin: &str) -> Option<Product>;
    fn image(&self, url: &str) -> Option<Vec<u8>>;
    fn fetch(
        &self,
        url: &str,
        dest: &Path,
        progress: &(dyn Fn(u64, u64) + Sync),
    ) -> shelfmark_audible::Result<()>;
}

pub struct Pace {
    pause: Duration,
    last: Mutex<Option<Instant>>,
}

impl Default for Pace {
    fn default() -> Self {
        Pace::new(PAUSE)
    }
}

impl Pace {
    pub fn new(pause: Duration) -> Self {
        Pace {
            pause,
            last: Mutex::new(None),
        }
    }

    pub fn mark(&self) {
        *lock(&self.last) = Some(Instant::now());
    }

    pub fn wait(&self, cancel: &AtomicBool) -> shelfmark_audible::Result<()> {
        loop {
            let last = *lock(&self.last);
            let Some(rest) = last.and_then(|last| self.pause.checked_sub(last.elapsed())) else {
                return Ok(());
            };
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            std::thread::sleep(rest.min(CHECK));
        }
    }
}

pub struct Live<'a> {
    account: Account,
    cancel: &'a AtomicBool,
    pace: &'a Pace,
}

impl<'a> Live<'a> {
    pub fn new(account: &Account, cancel: &'a AtomicBool, pace: &'a Pace) -> Self {
        Live {
            account: account.clone(),
            cancel,
            pace,
        }
    }

    fn call<T>(
        &self,
        request: impl Future<Output = shelfmark_audible::Result<T>>,
    ) -> shelfmark_audible::Result<T> {
        let answer = block_on(cancellable(self.cancel, request));
        self.pace.mark();
        answer?
    }
}

impl Source for Live<'_> {
    fn license(&self, asin: &str) -> shelfmark_audible::Result<License> {
        self.pace.wait(self.cancel)?;
        self.call(request_license(&self.account, asin, Quality::High))
    }

    fn product(&self, asin: &str) -> Option<Product> {
        self.pace.wait(self.cancel).ok()?;
        self.call(fetch_product(&self.account, asin)).ok()
    }

    fn image(&self, url: &str) -> Option<Vec<u8>> {
        block_on(cancellable(self.cancel, fetch_cover(url)))
            .ok()
            .flatten()
    }

    fn fetch(
        &self,
        url: &str,
        dest: &Path,
        progress: &(dyn Fn(u64, u64) + Sync),
    ) -> shelfmark_audible::Result<()> {
        block_on(download(url, dest, self.cancel, progress))
    }
}
