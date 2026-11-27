use std::cell::Cell;
use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, Instant};

use shelfmark_audible::{
    Account, Error, License, Product, Quality, download, fetch_cover, fetch_product,
    request_license,
};
use tauri::async_runtime::block_on;

const PAUSE: Duration = Duration::from_secs(3);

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

#[derive(Default)]
pub struct Pace(Cell<Option<Instant>>);

impl Pace {
    fn mark(&self) {
        self.0.set(Some(Instant::now()));
    }

    fn wait(&self, cancel: &AtomicBool) -> shelfmark_audible::Result<()> {
        let Some(last) = self.0.get() else {
            return Ok(());
        };
        while last.elapsed() < PAUSE {
            if cancel.load(Ordering::Relaxed) {
                return Err(Error::Cancelled);
            }
            std::thread::sleep(Duration::from_millis(100));
        }
        Ok(())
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
}

impl Source for Live<'_> {
    fn license(&self, asin: &str) -> shelfmark_audible::Result<License> {
        self.pace.wait(self.cancel)?;
        let license = block_on(request_license(&self.account, asin, Quality::High));
        self.pace.mark();
        license
    }

    fn product(&self, asin: &str) -> Option<Product> {
        block_on(fetch_product(&self.account, asin)).ok()
    }

    fn image(&self, url: &str) -> Option<Vec<u8>> {
        block_on(fetch_cover(url))
    }

    fn fetch(
        &self,
        url: &str,
        dest: &Path,
        progress: &(dyn Fn(u64, u64) + Sync),
    ) -> shelfmark_audible::Result<()> {
        let result = block_on(download(url, dest, self.cancel, progress));
        self.pace.mark();
        result
    }
}
