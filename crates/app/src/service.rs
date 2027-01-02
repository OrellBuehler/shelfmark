use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde_json::Value;
use serde_json::value::RawValue;
use shelfmark_model::{AudiobookId, BookId};

use crate::jobs::{End, JobEvent, JobSnapshot, Reporter};
use crate::kindle::{self, DeviceCall, DeviceFile, DeviceStore, Pending, Smtp};
use crate::ops::{Args, OPS, Run, unknown};
use crate::policy::{Hosted, Policy, Staged};
use crate::state::AppState;
use crate::{Caller, PrefsStore, R, audible, audio, device_files, e, library, media, passages, reflow};

#[derive(Clone)]
pub struct Service {
    state: Arc<AppState>,
}

impl Service {
    pub(crate) fn state(&self) -> &AppState {
        &self.state
    }

    pub fn new(config_dir: &Path, cache_dir: &Path) -> Self {
        let state = Arc::new(AppState::load(config_dir, cache_dir));
        passages::refresh(&state);
        Service { state }
    }

    pub fn hosted(
        config_dir: &Path,
        cache_dir: &Path,
        hosted: Hosted,
        prefs: Option<Arc<dyn PrefsStore>>,
    ) -> R<Self> {
        let policy = Policy::new(&hosted)?;
        let state = Arc::new(AppState::hosted(config_dir, cache_dir, policy, prefs)?);
        passages::refresh(&state);
        Ok(Service { state })
    }

    fn admit(&self, caller: &Caller, op: &str, a: &mut Args) -> R<Staged> {
        match &self.state.hosted {
            Some(policy) => policy.admit(caller, op, &mut a.map),
            None => Ok(Staged::default()),
        }
    }

    pub async fn call(
        &self,
        caller: &Caller,
        op: &str,
        args: Value,
    ) -> Result<Box<RawValue>, String> {
        let mut a = Args::new(op, args)?;
        if let Some(Run::Later(run)) = OPS.get(op).map(|op| &op.run) {
            self.admit(caller, op, &mut a)?;
            return run(self.state.clone(), *caller, &mut a)?.await;
        }
        let service = self.clone();
        let caller = *caller;
        let op = op.to_string();
        tokio::task::spawn_blocking(move || {
            let _staged = service.admit(&caller, &op, &mut a)?;
            match OPS.get(op.as_str()).map(|op| &op.run) {
                Some(Run::Now(run)) => run(&service.state, &caller, &mut a),
                _ => Err(unknown(&op)),
            }
        })
        .await
        .map_err(e)?
    }

    pub fn start(
        &self,
        caller: &Caller,
        op: &str,
        args: Value,
        sink: impl Fn(JobEvent) + Send + Sync + 'static,
    ) -> Result<u64, String> {
        let mut a = Args::new(op, args)?;
        let staged = self.admit(caller, op, &mut a)?;
        let s = &self.state;
        let Some(Run::Job(run)) = OPS.get(op).map(|op| &op.run) else {
            return Err(unknown(op));
        };
        let work = run(s, caller, &mut a)?;
        let (job, cancel) = s.jobs.start(op, caller.user);
        let state = s.clone();
        std::thread::spawn(move || {
            let _staged = staged;
            let log = state.clone();
            let reporter = Reporter::new(move |event| {
                log.jobs.record(job, &event);
                sink(event);
            });
            let end = panic::catch_unwind(AssertUnwindSafe(|| work(&reporter, &cancel)))
                .unwrap_or_else(|_| End::Failed("The job stopped unexpectedly".into()));
            reporter.end(end.into());
            state.jobs.finish(job);
        });
        Ok(job)
    }

    pub fn reassign(&self, from: i64, to: i64) -> R<()> {
        let open = self.state.current()?;
        open.reading.reassign(from, to).map_err(e)?;
        audible::reassign(&self.state, &open.audio, from, to)
    }

    pub fn forget_user(&self, user: i64) -> R<()> {
        self.state.forget_user(user)
    }

    pub fn cancel_jobs(&self, user: i64) {
        self.state.jobs.cancel_owned(user);
    }

    pub fn jobs(&self, caller: &Caller) -> Vec<JobSnapshot> {
        self.state.jobs.snapshots(caller)
    }

    pub fn job(&self, caller: &Caller, id: u64) -> Option<JobSnapshot> {
        self.state.jobs.snapshot(id, caller)
    }

    pub fn upload(&self, name: &str) -> R<(String, PathBuf)> {
        match &self.state.hosted {
            Some(policy) => policy.upload(name),
            None => Err("Uploads are only accepted by a Shelfmark server".into()),
        }
    }

    pub fn uploaded(&self, token: &str) -> R<PathBuf> {
        match &self.state.hosted {
            Some(policy) => policy.uploaded(token),
            None => Err("Uploads are only accepted by a Shelfmark server".into()),
        }
    }

    pub fn book_cover(&self, id: BookId, width: Option<u32>) -> Option<(Vec<u8>, &'static str)> {
        media::book_cover(&self.state, id, width)
    }

    pub fn audiobook_cover(
        &self,
        caller: &Caller,
        id: AudiobookId,
        width: Option<u32>,
    ) -> Option<(Vec<u8>, &'static str)> {
        media::audiobook_cover(&self.state, caller.user, id, width)
    }

    pub fn book_file(&self, id: BookId, format: &str) -> Result<(PathBuf, &'static str), String> {
        media::book_file(&self.state, id, format)
    }

    pub fn review_image(&self, id: BookId, kind: &str, index: usize) -> Option<Vec<u8>> {
        reflow::review_image(&self.state, id, kind, index)
            .ok()
            .flatten()
    }

    pub fn book_location(&self, id: BookId) -> Result<PathBuf, String> {
        library::book_location(&self.state, id)
    }

    pub fn audio_issue_file(&self, root_id: i64, path: &str) -> Result<PathBuf, String> {
        audio::audio_issue_file(&self.state, root_id, path)
    }

    pub fn audiobook_files(&self, id: AudiobookId) -> Result<Vec<PathBuf>, String> {
        audio::audiobook_files(&self.state, id)
    }

    pub fn audiobook_file(
        &self,
        caller: &Caller,
        id: AudiobookId,
        n: usize,
    ) -> Result<PathBuf, String> {
        audio::audiobook_file(&self.state, caller.user, id, n)
    }

    pub fn link_devices(&self, store: Arc<dyn DeviceStore>) {
        let _ = self.state.kindle.devices.set(store);
    }

    pub fn set_smtp(&self, smtp: Smtp) -> R<()> {
        let from = kindle::sender(&smtp)?;
        let _ = self.state.kindle.smtp.set((smtp, from));
        Ok(())
    }

    pub fn kindle_sweep(&self) -> R<()> {
        kindle::sweep(&self.state)
    }

    pub async fn kindle_wake(&self) {
        self.state.kindle.wake.notified().await
    }

    pub fn device_pending(&self, user: i64, device: i64, kindle: bool) -> R<Vec<Pending>> {
        kindle::device_pending(&self.state, user, device, kindle)
    }

    pub fn device_queue(&self, user: i64, device: i64) -> R<Vec<BookId>> {
        kindle::device_queue(&self.state, user, device)
    }

    pub fn device_file(&self, id: BookId, kindle: bool) -> R<Option<DeviceFile>> {
        kindle::device_file(&self.state, id, kindle)
    }

    pub fn device_failed(&self, user: i64, device: i64, book: BookId, error: &str) -> R<()> {
        kindle::device_failed(&self.state, user, device, book, error)
    }

    pub fn device_thumbnail(&self, id: BookId) -> Option<Vec<u8>> {
        kindle::device_thumbnail(&self.state, id)
    }

    pub fn device_done(&self, user: i64, device: i64, book: BookId) -> R<bool> {
        kindle::device_done(&self.state, user, device, book)
    }

    pub fn device_books(&self, user: i64, device: i64) -> R<Vec<BookId>> {
        kindle::device_books(&self.state, user, device)
    }

    pub fn device_name(&self, id: BookId, format: &str) -> R<String> {
        kindle::device_name(&self.state, id, format)
    }

    pub fn device_call(&self, user: i64, device: i64, call: DeviceCall) -> R<Option<Value>> {
        kindle::device_call(&self.state, user, device, call)
    }

    pub fn forget_device(&self, user: i64, device: i64) -> R<()> {
        kindle::forget_device(&self.state, user, device)
    }

    pub fn device_shelf(&self, user: i64, device: i64) -> R<Value> {
        device_files::shelf(&self.state, user, device)
    }

    pub fn unavailable_locations(&self) -> Vec<String> {
        audio::unavailable(&self.state)
    }

    pub fn cache_dir(&self) -> &Path {
        &self.state.cache_dir
    }
}

#[cfg(test)]
mod tests;
