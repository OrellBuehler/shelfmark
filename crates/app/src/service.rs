use std::panic::{self, AssertUnwindSafe};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::value::RawValue;
use serde_json::{Map, Value};
use shelfmark_model::{AudiobookId, BookId};

use crate::jobs::{JobEvent, JobSnapshot, Reporter};
use crate::kindle::{self, DeviceCall, DeviceFile, DeviceStore, Pending, Smtp};
use crate::policy::{Hosted, Policy, Staged};
use crate::state::AppState;
use crate::{
    Caller, PrefsStore, R, audible, audio, device_files, devices, discover, e, library, media,
    reflow, send_rules,
};

#[derive(Clone)]
pub struct Service {
    state: Arc<AppState>,
}

struct Args {
    op: String,
    map: Map<String, Value>,
}

impl Args {
    fn new(op: &str, args: Value) -> R<Self> {
        let map = match args {
            Value::Object(map) => map,
            Value::Null => Map::new(),
            _ => {
                return Err(format!(
                    "invalid args for command `{op}`: expected an object"
                ));
            }
        };
        Ok(Args {
            op: op.to_string(),
            map,
        })
    }

    fn all<T: DeserializeOwned>(&mut self) -> R<T> {
        serde_json::from_value(Value::Object(std::mem::take(&mut self.map)))
            .map_err(|err| format!("invalid args for command `{}`: {err}", self.op))
    }

    fn get<T: DeserializeOwned>(&mut self, key: &str) -> R<T> {
        let op = &self.op;
        match self.map.remove(key) {
            Some(value) => serde_json::from_value(value)
                .map_err(|err| format!("invalid args `{key}` for command `{op}`: {err}")),
            None => serde_json::from_value(Value::Null).map_err(|_| {
                format!("invalid args `{key}` for command `{op}`: command {op} missing required key {key}")
            }),
        }
    }

    fn given<T: DeserializeOwned>(&mut self, key: &str) -> R<T> {
        if !self.map.contains_key(key) {
            return Err(format!(
                "invalid args `{key}` for command `{}`: command {} missing required key {key}",
                self.op, self.op
            ));
        }
        self.get(key)
    }

    fn done(&self) {
        debug_assert!(
            self.map.is_empty(),
            "unread args for command `{}`: {:?}",
            self.op,
            self.map.keys().collect::<Vec<_>>()
        );
    }
}

fn out<T: Serialize>(result: R<T>) -> R<Box<RawValue>> {
    serde_json::value::to_raw_value(&result?).map_err(e)
}

fn unknown(op: &str) -> String {
    format!("Command {op} not found")
}

fn prefs(state: &AppState) -> R<&Arc<dyn PrefsStore>> {
    state
        .prefs
        .as_ref()
        .ok_or_else(|| "Preferences are only available on a Shelfmark server".to_string())
}

impl Service {
    pub(crate) fn state(&self) -> &AppState {
        &self.state
    }

    pub fn new(config_dir: &Path, cache_dir: &Path) -> Self {
        Service {
            state: Arc::new(AppState::load(config_dir, cache_dir)),
        }
    }

    pub fn hosted(
        config_dir: &Path,
        cache_dir: &Path,
        hosted: Hosted,
        prefs: Option<Arc<dyn PrefsStore>>,
    ) -> R<Self> {
        let policy = Policy::new(&hosted)?;
        Ok(Service {
            state: Arc::new(AppState::hosted(config_dir, cache_dir, policy, prefs)?),
        })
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
        let s = &*self.state;
        let result = match op {
            "set_cover_from_url" => {
                self.admit(caller, op, &mut a)?;
                out(library::set_cover_from_url(s, a.get("id")?, a.get("url")?).await)
            }
            "identify" => {
                self.admit(caller, op, &mut a)?;
                out(library::identify(a.get("query")?).await)
            }
            "best_metadata" => {
                self.admit(caller, op, &mut a)?;
                out(library::best_metadata(s, a.get("id")?).await)
            }
            "claude_set_key" => {
                self.admit(caller, op, &mut a)?;
                out(reflow::claude::set_key(s, a.get("key")?).await)
            }
            "ask_claude" => {
                self.admit(caller, op, &mut a)?;
                out(reflow::claude::ask(&self.state, a.get("id")?, a.get("sheet")?).await)
            }
            "discover_shelf" => {
                self.admit(caller, op, &mut a)?;
                let (id, scope, country) = (a.get("id")?, a.get("scope")?, a.get("country")?);
                let user = caller.user;
                out(discover::discover_shelf(&self.state, user, id, scope, country).await)
            }
            "discover_search" => {
                self.admit(caller, op, &mut a)?;
                let (text, scope, country) = (a.get("text")?, a.get("scope")?, a.get("country")?);
                let user = caller.user;
                out(discover::discover_search(&self.state, user, text, scope, country).await)
            }
            "discover_add" => {
                self.admit(caller, op, &mut a)?;
                out(discover::discover_add(&self.state, a.get("gutenbergId")?).await)
            }
            "discover_description" => {
                self.admit(caller, op, &mut a)?;
                out(discover::discover_description(s, a.get("key")?).await)
            }
            "audible_login_finish" => {
                self.admit(caller, op, &mut a)?;
                out(audible::audible_login_finish(s, caller.user, a.get("id")?, a.get("redirect")?).await)
            }
            _ => {
                let service = self.clone();
                let caller = *caller;
                let op = op.to_string();
                return tokio::task::spawn_blocking(move || service.dispatch(&caller, &op, a))
                    .await
                    .map_err(e)?;
            }
        };
        a.done();
        result
    }

    fn dispatch(&self, caller: &Caller, op: &str, mut a: Args) -> R<Box<RawValue>> {
        let _staged = self.admit(caller, op, &mut a)?;
        let s = &*self.state;
        let user = caller.user;
        let result = match op {
            "current_library" => out(Ok(library::current_library(s))),
            "recent_libraries" => out(Ok(library::recent_libraries(s))),
            "open_library" => out(library::open_library(s, a.get("path")?)),
            "create_library" => out(library::create_library(s, a.get("path")?)),
            "list_books" => out(library::list_books(s, user, a.get("query")?)),
            "get_book" => out(library::get_book(s, user, a.get("id")?)),
            "get_categories" => out(library::get_categories(
                s,
                user,
                a.get("search")?,
                a.get("scope")?,
            )),
            "completions" => out(library::completions(s, a.get("field")?)),
            "saved_searches" => out(library::saved_searches(s)),
            "set_saved_searches" => out(library::set_saved_searches(s, a.get("searches")?)),
            "update_book" => out(library::update_book(s, user, a.get("id")?, a.get("patch")?)),
            "bulk_update" => out(library::bulk_update(s, a.get("ids")?, a.get("patch")?)),
            "set_cover_from_file" => out(library::set_cover_from_file(
                s,
                a.get("id")?,
                a.get("path")?,
            )),
            "remove_cover" => out(library::remove_cover(s, a.get("id")?)),
            "embed_metadata" => out(library::embed_metadata(s, a.get("ids")?)),
            "add_books" => out(library::add_books(s, a.get("paths")?)),
            "add_format" => out(library::add_format(s, user, a.get("id")?, a.get("path")?)),
            "remove_format" => out(library::remove_format(
                s,
                user,
                a.get("id")?,
                a.get("format")?,
            )),
            "converter_status" => out(Ok(reflow::status(s))),
            "claude_ready" => out(Ok(reflow::claude::ready(s))),
            "review_spots" => out(reflow::review_spots(s, a.get("id")?)),
            "review" => out(reflow::review(s, a.get("id")?)),
            "save_review" => out(reflow::save_review(
                s,
                user,
                a.get("id")?,
                a.get("changes")?,
            )),
            "delete_books" => out(library::delete_books(s, a.get("ids")?)),
            "detect_devices" => out(Ok(devices::detect_devices(s))),
            "add_folder_device" => out(devices::add_folder_device(s, a.get("path")?)),
            "device_books" => out(devices::device_books(s, a.get("deviceId")?)),
            "send_to_device" => out(devices::send_to_device(
                s,
                a.get("deviceId")?,
                a.get("ids")?,
            )),
            "import_from_device" => out(devices::import_from_device(
                s,
                a.get("deviceId")?,
                a.get("paths")?,
            )),
            "delete_device_book" => out(devices::delete_device_book(
                s,
                a.get("deviceId")?,
                a.get("path")?,
            )),
            "reading_progress" => out(library::reading_progress(s, user)),
            "reading_recent" => out(library::reading_recent(s, user)),
            "reading_state" => out(library::reading_state(s, user, a.get("id")?)),
            "set_reading_state" => out(library::set_reading_state(s, user, a.get("state")?)),
            "reading_position" => out(crate::sync::reading_position(s, user, a.get("id")?)),
            "sync" => out(crate::sync::sync(s, user, a.all()?)),
            "annotations" => out(library::annotations(s, user, a.get("id")?)),
            "save_annotation" => out(library::save_annotation(s, user, a.get("annotation")?)),
            "delete_annotation" => out(library::delete_annotation(s, user, a.get("id")?)),
            "book_status" => out(library::book_status(s, user, a.get("id")?)),
            "set_book_status" => out(library::set_book_status(
                s,
                user,
                a.get("id")?,
                a.given("status")?,
                a.given("rating")?,
            )),
            "audio_status" => out(audio::audio_status(s)),
            "audio_add_root" => out(audio::audio_add_root(
                s,
                a.get("path")?,
                a.get("inLibrary")?,
            )),
            "audio_update_root" => out(audio::audio_update_root(s, a.get("id")?, a.get("patch")?)),
            "audio_locate_root" => out(audio::audio_locate_root(s, a.get("id")?, a.get("path")?)),
            "audio_remove_root" => out(audio::audio_remove_root(s, a.get("id")?)),
            "audio_forget_missing" => out(audio::audio_forget_missing(s, a.get("id")?)),
            "audio_issue_copies" => out(audio::audio_issue_copies(
                s,
                a.get("rootId")?,
                a.get("path")?,
            )),
            "audio_issue_pick" => out(audio::audio_issue_pick(s, a.get("rootId")?, a.get("path")?)),
            "audio_issue_ignore" => out(audio::audio_issue_ignore(
                s,
                a.get("rootId")?,
                a.get("paths")?,
            )),
            "audio_issue_delete" => out(audio::audio_issue_delete(
                s,
                a.get("rootId")?,
                a.get("path")?,
            )),
            "job_cancel" => {
                s.jobs.cancel(a.get("id")?, caller);
                out(Ok(()))
            }
            "audiobook" => out(audio::audiobook(s, user, a.get("id")?)),
            "audio_link" => out(audio::audio_link(
                s,
                a.get("audiobookId")?,
                a.get("bookId")?,
            )),
            "audio_unlink" => out(audio::audio_unlink(
                s,
                a.get("audiobookId")?,
                a.get("bookId")?,
            )),
            "audio_reset_link" => out(audio::audio_reset_link(s, a.get("audiobookId")?)),
            "audio_transfer_plan" => out(audio::audio_transfer_plan(
                s,
                a.get("ids")?,
                a.get("destRootId")?,
                a.get("destFolder")?,
            )),
            "audible_status" => out(audible::audible_status(s, user)),
            "audible_connect" => out(audible::audible_connect(s, user, a.get("path")?)),
            "audible_disconnect" => out(audible::audible_disconnect(s, user)),
            "audible_remove_account" => {
                out(audible::audible_remove_account(s, user, a.get("key")?))
            }
            "audible_login_start" => out(audible::audible_login_start(s, user, a.get("locale")?)),
            "audible_login_cancel" => {
                audible::audible_login_cancel(s, user, a.get("id")?);
                out(Ok(()))
            }
            "audible_download_target" => out(audible::audible_download_target(s)),
            "audible_set_download_target" => {
                out(audible::audible_set_download_target(s, a.get("rootId")?))
            }
            "discover_countries" => out(Ok(discover::discover_countries())),
            "discover_shelves" => out(Ok(discover::discover_shelves(
                s,
                user,
                a.get("scope")?,
                a.get("country")?,
            ))),
            "wishlist" => out(discover::wishlist(s, user, a.get("country")?)),
            "wishlist_set" => out(discover::wishlist_set(
                s,
                user,
                a.get("item")?,
                a.given("mark")?,
            )),
            "get_prefs" => out(prefs(s)?.get(user)),
            "set_prefs" => out(prefs(s)?.set(user, &a.get::<String>("key")?, a.get("value")?)),
            "kindle_status" => out(kindle::status(s, user)),
            "kindle_set_auto" => out(kindle::set_auto(s, user, a.get("target")?, a.get("auto")?)),
            "kindle_set_rules" => out(send_rules::set(
                s,
                user,
                a.get("target")?,
                a.given("rules")?,
            )),
            "kindle_set_email" => out(kindle::set_email(
                s,
                user,
                a.get("address")?,
                a.get("auto")?,
            )),
            "kindle_test_email" => out(kindle::test_email(s, user)),
            "kindle_send" => out(kindle::send(s, user, a.get("ids")?, a.get("target")?)),
            "reading_stats" => out(crate::reading::reading_stats(s, user, a.get("offset")?)),
            "set_reading_goals" => out(crate::reading::set_reading_goals(s, user, a.get("goals")?)),
            "kindle_set_remove_finished" => out(kindle::set_remove_finished(
                s,
                user,
                a.get("target")?,
                a.get("on")?,
            )),
            "kindle_remove_from_device" => out(kindle::remove_from_device(
                s,
                user,
                a.get("target")?,
                a.get("bookId")?,
            )),
            "kindle_remove" => out(kindle::remove(s, user, a.get("target")?, a.get("bookId")?)),
            "kindle_device_files" => out(device_files::list(s, user, a.get("target")?)),
            "kindle_remove_files" => out(device_files::remove(
                s,
                user,
                a.get("target")?,
                a.get("paths")?,
                a.get("remove")?,
            )),
            "kindle_link_file" => out(device_files::link(
                s,
                user,
                a.get("target")?,
                a.get("path")?,
                a.get("link")?,
            )),
            "browse_dirs" => match &s.hosted {
                Some(policy) => out(policy.browse(a.get("path")?)),
                None => return Err(unknown(op)),
            },
            _ => return Err(unknown(op)),
        };
        a.done();
        result
    }

    pub fn start(
        &self,
        caller: &Caller,
        op: &str,
        args: Value,
        sink: impl Fn(JobEvent) + Send + Sync + 'static,
    ) -> Result<u64, String> {
        let mut a = Args::new(op, args)?;
        let _staged = self.admit(caller, op, &mut a)?;
        let s = &self.state;
        let work = match op {
            "audio_scan" => audio::audio_scan(s, a.get("rootIds")?)?,
            "audio_transfer" => audio::audio_transfer(
                s,
                a.get("ids")?,
                a.get("destRootId")?,
                a.get("destFolder")?,
                a.get("mode")?,
                a.get("verify")?,
            )?,
            "audible_sync" => audible::audible_sync(s, caller.user)?,
            "audible_download" => audible::audible_download(s, caller.user, a.get("ids")?)?,
            "pdf_to_epub" => reflow::pdf_to_epub(s, a.get("id")?, a.get("replace")?)?,
            _ => return Err(unknown(op)),
        };
        a.done();
        let (job, cancel) = s.jobs.start(op, caller.user);
        let state = s.clone();
        std::thread::spawn(move || {
            let log = state.clone();
            let reporter = Reporter::new(move |event| {
                log.jobs.record(job, &event);
                sink(event);
            });
            let end = panic::catch_unwind(AssertUnwindSafe(|| work(&reporter, &cancel)))
                .unwrap_or_else(|_| JobEvent::Failed {
                    message: "The job stopped unexpectedly".into(),
                });
            reporter.end(end);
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
