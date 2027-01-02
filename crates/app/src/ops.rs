use std::any::TypeId;
use std::collections::{BTreeMap, HashMap};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, LazyLock};

use schemars::JsonSchema;
use serde::Serialize;
use serde::de::DeserializeOwned;
use serde_json::value::RawValue;
use serde_json::{Map, Value};

use crate::jobs::{End, Job, Started};
use crate::openapi::{Body, Route, Spec};
use crate::state::AppState;
use crate::{
    Caller, PrefsStore, R, audible, audio, audio_import, device_files, devices, discover, e, highlights, kindle,
    library, naming, passages, policy, reading, reflow, send_rules, sync,
};

pub(crate) struct Args {
    op: String,
    pub(crate) map: Map<String, Value>,
}

impl Args {
    pub(crate) fn new(op: &str, args: Value) -> R<Self> {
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

    pub(crate) fn get<T: DeserializeOwned>(&mut self, key: &str) -> R<T> {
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

    pub(crate) fn done(&self) {
        debug_assert!(
            self.map.is_empty(),
            "unread args for command `{}`: {:?}",
            self.op,
            self.map.keys().collect::<Vec<_>>()
        );
    }
}

struct Given<T>(T);

trait Arg: Sized {
    fn read(a: &mut Args, key: &str) -> R<Self>;
    fn describe(body: Body, key: &str, spec: &mut Spec) -> Body;
}

impl<T: DeserializeOwned + JsonSchema> Arg for T {
    fn read(a: &mut Args, key: &str) -> R<Self> {
        a.get(key)
    }

    fn describe(body: Body, key: &str, spec: &mut Spec) -> Body {
        let optional = serde_json::from_value::<T>(Value::Null).is_ok();
        body.field(key, spec.taken::<T>(), !optional)
    }
}

impl<T: DeserializeOwned + JsonSchema> Arg for Given<T> {
    fn read(a: &mut Args, key: &str) -> R<Self> {
        a.given(key).map(Given)
    }

    fn describe(body: Body, key: &str, spec: &mut Spec) -> Body {
        body.field(key, spec.taken::<T>(), true)
    }
}

trait Params<const N: usize>: Sized {
    fn read(a: &mut Args, keys: [&str; N]) -> R<Self>;
    fn describe(keys: [&str; N], spec: &mut Spec) -> Body;
}

macro_rules! params {
    ($n:literal $($arg:ident $key:ident)*) => {
        impl<$($arg: Arg),*> Params<$n> for ($($arg,)*) {
            fn read(_a: &mut Args, [$($key),*]: [&str; $n]) -> R<Self> {
                Ok(($($arg::read(_a, $key)?,)*))
            }

            fn describe([$($key),*]: [&str; $n], _spec: &mut Spec) -> Body {
                let body = Body::default();
                $(let body = $arg::describe(body, $key, _spec);)*
                body
            }
        }
    };
}

params!(0);
params!(1 A a);
params!(2 A a B b);
params!(3 A a B b C c);
params!(4 A a B b C c D d);
params!(5 A a B b C c D d E e);

type Answer = R<Box<RawValue>>;
type Soon = Pin<Box<dyn Future<Output = Answer> + Send>>;
type Now = Box<dyn Fn(&AppState, &Caller, &mut Args) -> Answer + Send + Sync>;
type Later = Box<dyn Fn(Arc<AppState>, Caller, &mut Args) -> R<Soon> + Send + Sync>;
type Start = Box<dyn Fn(&Arc<AppState>, &Caller, &mut Args) -> R<Job<Value>> + Send + Sync>;
type Describe = Box<dyn Fn(&mut Spec) + Send + Sync>;

pub(crate) enum Run {
    Now(Now),
    Later(Later),
    Job(Start),
}

pub(crate) struct Op {
    pub(crate) run: Run,
    describe: Describe,
}

type Named = (&'static str, Op);

fn out<T: Serialize>(result: R<T>) -> Answer {
    serde_json::value::to_raw_value(&result?).map_err(e)
}

pub(crate) fn unknown(op: &str) -> String {
    format!("Command {op} not found")
}

fn prefs(state: &AppState) -> R<&Arc<dyn PrefsStore>> {
    state
        .prefs
        .as_ref()
        .ok_or_else(|| "Preferences are only available on a Shelfmark server".to_string())
}

fn title(name: &str) -> String {
    let words = name.split('_');
    words
        .map(|word| word[..1].to_ascii_uppercase() + &word[1..])
        .collect()
}

fn camel(name: &str) -> String {
    let title = title(name);
    title[..1].to_ascii_lowercase() + &title[1..]
}

fn request(name: &str) -> String {
    title(name) + "Request"
}

fn rpc<'a>(name: &str, spec: &'a mut Spec) -> Route<'a> {
    spec.route("post", &format!("/api/v1/rpc/{name}"), &camel(name))
}

fn answers<T: JsonSchema + 'static>(name: &str, mut route: Route) {
    if policy::needs_admin(name) {
        route = route.admin();
    }
    route = route.header("If-None-Match").nothing(304);
    if TypeId::of::<T>() == TypeId::of::<()>() {
        route.nothing(200);
    } else {
        route.gives::<T>(200);
    }
}

fn op<const N: usize, P: Params<N>, T: Serialize + JsonSchema + 'static>(
    name: &'static str,
    keys: [&'static str; N],
    run: impl Fn(&AppState, &Caller, P) -> R<T> + Send + Sync + 'static,
) -> Named {
    let op = Op {
        run: Run::Now(Box::new(move |state, caller, a| {
            let args = P::read(a, keys)?;
            a.done();
            out(run(state, caller, args))
        })),
        describe: Box::new(move |spec| {
            let body = P::describe(keys, spec);
            answers::<T>(name, rpc(name, spec).asks(&request(name), body));
        }),
    };
    (name, op)
}

fn whole<P: DeserializeOwned + JsonSchema, T: Serialize + JsonSchema + 'static>(
    name: &'static str,
    run: impl Fn(&AppState, &Caller, P) -> R<T> + Send + Sync + 'static,
) -> Named {
    let op = Op {
        run: Run::Now(Box::new(move |state, caller, a| {
            out(run(state, caller, a.all()?))
        })),
        describe: Box::new(move |spec| {
            answers::<T>(name, rpc(name, spec).takes::<P>());
        }),
    };
    (name, op)
}

fn later<const N: usize, P: Params<N>, T: Serialize + JsonSchema + 'static, F>(
    name: &'static str,
    keys: [&'static str; N],
    run: impl Fn(Arc<AppState>, Caller, P) -> F + Send + Sync + 'static,
) -> Named
where
    F: Future<Output = R<T>> + Send + 'static,
{
    let op = Op {
        run: Run::Later(Box::new(move |state, caller, a| {
            let args = P::read(a, keys)?;
            a.done();
            let work = run(state, caller, args);
            Ok(Box::pin(async move { out(work.await) }))
        })),
        describe: Box::new(move |spec| {
            let body = P::describe(keys, spec);
            answers::<T>(name, rpc(name, spec).asks(&request(name), body));
        }),
    };
    (name, op)
}

fn job<const N: usize, P: Params<N>, T: Serialize + JsonSchema + 'static>(
    name: &'static str,
    keys: [&'static str; N],
    run: impl Fn(&Arc<AppState>, &Caller, P) -> R<Job<T>> + Send + Sync + 'static,
) -> Named {
    let op = Op {
        run: Run::Job(Box::new(move |state, caller, a| {
            let args = P::read(a, keys)?;
            a.done();
            let work = run(state, caller, args)?;
            Ok(Box::new(move |reporter, cancel| {
                match work(reporter, cancel) {
                    End::Done(result) => match serde_json::to_value(result) {
                        Ok(result) => End::Done(result),
                        Err(err) => End::Failed(err.to_string()),
                    },
                    End::Failed(message) => End::Failed(message),
                    End::Cancelled => End::Cancelled,
                }
            }))
        })),
        describe: Box::new(move |spec| {
            let body = P::describe(keys, spec);
            let id = format!("start_{name}");
            let route = spec.route("post", &format!("/api/v1/jobs/{name}"), &camel(&id));
            let mut route = route.asks(&request(&id), body);
            if policy::needs_admin(name) {
                route = route.admin();
            }
            route.gives::<Started>(200);
            spec.given::<T>();
        }),
    };
    (name, op)
}

pub(crate) static OPS: LazyLock<HashMap<&'static str, Op>> = LazyLock::new(|| all().into());

pub fn describe(spec: &mut Spec) {
    let served = OPS.iter().filter(|(name, _)| !policy::refused(name));
    let ordered: BTreeMap<_, _> = served.collect();
    ordered.values().for_each(|op| (op.describe)(spec));
}

fn all() -> [Named; 118] {
    [
        op("current_library", [], |s, _, ()| {
            Ok(library::current_library(s))
        }),
        op("recent_libraries", [], |s, _, ()| {
            Ok(library::recent_libraries(s))
        }),
        op("open_library", ["path"], |s, _, (path,)| {
            library::open_library(s, path)
        }),
        op("create_library", ["path"], |s, _, (path,)| {
            library::create_library(s, path)
        }),
        op("list_books", ["query"], |s, caller, (query,)| {
            passages::refresh(s);
            library::list_books(s, caller.user, query)
        }),
        op("search_inside", ["query", "limit"], |s, _, (query, limit)| {
            passages::search_inside(s, query, limit)
        }),
        op(
            "passage_cfi",
            ["book", "format", "locator"],
            |s, _, (book, format, locator)| passages::passage_cfi(s, book, format, locator),
        ),
        op("get_book", ["id"], |s, caller, (id,)| {
            library::get_book(s, caller.user, id)
        }),
        op(
            "get_categories",
            ["search", "scope"],
            |s, caller, (search, scope)| library::get_categories(s, caller.user, search, scope),
        ),
        op("completions", ["field"], |s, _, (field,)| {
            library::completions(s, field)
        }),
        op("saved_searches", [], |s, _, ()| library::saved_searches(s)),
        op("set_saved_searches", ["searches"], |s, _, (searches,)| {
            library::set_saved_searches(s, searches)
        }),
        op("update_book", ["id", "patch"], |s, caller, (id, patch)| {
            library::update_book(s, caller.user, id, patch)
        }),
        op("bulk_update", ["ids", "patch"], |s, _, (ids, patch)| {
            library::bulk_update(s, ids, patch)
        }),
        op("set_cover_from_file", ["id", "path"], |s, _, (id, path)| {
            library::set_cover_from_file(s, id, path)
        }),
        op("remove_cover", ["id"], |s, _, (id,)| {
            library::remove_cover(s, id)
        }),
        op("embed_metadata", ["ids"], |s, _, (ids,)| {
            library::embed_metadata(s, ids)
        }),
        op("add_books", ["paths"], |s, _, (paths,)| {
            library::add_books(s, paths)
        }),
        op("add_format", ["id", "path"], |s, caller, (id, path)| {
            library::add_format(s, caller.user, id, path)
        }),
        op(
            "remove_format",
            ["id", "format"],
            |s, caller, (id, format)| library::remove_format(s, caller.user, id, format),
        ),
        op("converter_status", [], |s, _, ()| Ok(reflow::status(s))),
        op("claude_ready", [], |s, _, ()| Ok(reflow::claude::ready(s))),
        op("vision_status", [], |s, _, ()| {
            Ok(reflow::reread::status(s))
        }),
        op("vision_remove", [], |s, _, ()| reflow::vision::remove(s)),
        op("review_spots", ["id"], |s, _, (id,)| {
            reflow::review_spots(s, id)
        }),
        op("review", ["id"], |s, _, (id,)| reflow::review(s, id)),
        op(
            "save_review",
            ["id", "changes"],
            |s, caller, (id, changes)| reflow::save_review(s, caller.user, id, changes),
        ),
        op("delete_books", ["ids"], |s, _, (ids,)| {
            library::delete_books(s, ids)
        }),
        op("detect_devices", [], |s, _, ()| {
            Ok(devices::detect_devices(s))
        }),
        op("add_folder_device", ["path"], |s, _, (path,)| {
            devices::add_folder_device(s, path)
        }),
        op("device_books", ["deviceId"], |s, _, (device_id,)| {
            devices::device_books(s, device_id)
        }),
        op(
            "send_to_device",
            ["deviceId", "ids"],
            |s, _, (device_id, ids)| devices::send_to_device(s, device_id, ids),
        ),
        op(
            "import_from_device",
            ["deviceId", "paths"],
            |s, _, (device_id, paths)| devices::import_from_device(s, device_id, paths),
        ),
        op(
            "delete_device_book",
            ["deviceId", "path"],
            |s, _, (device_id, path)| devices::delete_device_book(s, device_id, path),
        ),
        op("reading_progress", [], |s, caller, ()| {
            library::reading_progress(s, caller.user)
        }),
        op("reading_recent", [], |s, caller, ()| {
            library::reading_recent(s, caller.user)
        }),
        op("reading_state", ["id"], |s, caller, (id,)| {
            library::reading_state(s, caller.user, id)
        }),
        op("set_reading_state", ["state"], |s, caller, (state,)| {
            library::set_reading_state(s, caller.user, state)
        }),
        op("reading_position", ["id"], |s, caller, (id,)| {
            sync::reading_position(s, caller.user, id)
        }),
        whole("sync", |s, caller, sent| sync::sync(s, caller.user, sent)),
        op("annotations", ["id"], |s, caller, (id,)| {
            library::annotations(s, caller.user, id)
        }),
        op("highlights", ["offset"], |s, caller, (offset,)| {
            highlights::highlights(s, caller.user, offset)
        }),
        op(
            "save_annotation",
            ["annotation"],
            |s, caller, (annotation,)| library::save_annotation(s, caller.user, annotation),
        ),
        op("delete_annotation", ["id"], |s, caller, (id,)| {
            library::delete_annotation(s, caller.user, id)
        }),
        op("book_status", ["id"], |s, caller, (id,)| {
            library::book_status(s, caller.user, id)
        }),
        op(
            "set_book_status",
            ["id", "status", "rating"],
            |s, caller, (id, Given(status), Given(rating))| {
                library::set_book_status(s, caller.user, id, status, rating)
            },
        ),
        op("audio_status", [], |s, _, ()| audio::audio_status(s)),
        op(
            "audio_add_root",
            ["path", "inLibrary"],
            |s, _, (path, in_library)| audio::audio_add_root(s, path, in_library),
        ),
        op("audio_update_root", ["id", "patch"], |s, _, (id, patch)| {
            audio::audio_update_root(s, id, patch)
        }),
        op("audio_locate_root", ["id", "path"], |s, _, (id, path)| {
            audio::audio_locate_root(s, id, path)
        }),
        op("audio_remove_root", ["id"], |s, _, (id,)| {
            audio::audio_remove_root(s, id)
        }),
        op("audio_forget_missing", ["id"], |s, _, (id,)| {
            audio::audio_forget_missing(s, id)
        }),
        op(
            "audio_issue_copies",
            ["rootId", "path"],
            |s, _, (root_id, path)| audio::audio_issue_copies(s, root_id, path),
        ),
        op(
            "audio_issue_pick",
            ["rootId", "path"],
            |s, _, (root_id, path)| audio::audio_issue_pick(s, root_id, path),
        ),
        op(
            "audio_issue_ignore",
            ["rootId", "paths"],
            |s, _, (root_id, paths)| audio::audio_issue_ignore(s, root_id, paths),
        ),
        op(
            "audio_issue_delete",
            ["rootId", "path"],
            |s, _, (root_id, path)| audio::audio_issue_delete(s, root_id, path),
        ),
        op("job_cancel", ["id"], |s, caller, (id,)| {
            s.jobs.cancel(id, caller);
            Ok(())
        }),
        op("audiobook", ["id"], |s, caller, (id,)| {
            audio::audiobook(s, caller.user, id)
        }),
        op(
            "audio_link",
            ["audiobookId", "bookId"],
            |s, _, (audiobook_id, book_id)| audio::audio_link(s, audiobook_id, book_id),
        ),
        op(
            "audio_unlink",
            ["audiobookId", "bookId"],
            |s, _, (audiobook_id, book_id)| audio::audio_unlink(s, audiobook_id, book_id),
        ),
        op(
            "audio_reset_link",
            ["audiobookId"],
            |s, _, (audiobook_id,)| audio::audio_reset_link(s, audiobook_id),
        ),
        op(
            "audio_transfer_plan",
            ["ids", "destRootId", "destFolder"],
            |s, _, (ids, dest_root_id, dest_folder)| {
                audio::audio_transfer_plan(s, ids, dest_root_id, dest_folder)
            },
        ),
        op("audible_status", [], |s, caller, ()| {
            audible::audible_status(s, caller.user)
        }),
        op("audible_connect", ["path"], |s, caller, (path,)| {
            audible::audible_connect(s, caller.user, path)
        }),
        op("audible_disconnect", [], |s, caller, ()| {
            audible::audible_disconnect(s, caller.user)
        }),
        op("audible_remove_account", ["key"], |s, caller, (key,)| {
            audible::audible_remove_account(s, caller.user, key)
        }),
        op("audible_login_start", ["locale"], |s, caller, (locale,)| {
            audible::audible_login_start(s, caller.user, locale)
        }),
        op("audible_login_cancel", ["id"], |s, caller, (id,)| {
            audible::audible_login_cancel(s, caller.user, id);
            Ok(())
        }),
        op("audible_download_target", [], |s, _, ()| {
            audible::audible_download_target(s)
        }),
        op(
            "audible_set_download_target",
            ["rootId"],
            |s, _, (root_id,)| audible::audible_set_download_target(s, root_id),
        ),
        op("discover_countries", [], |_, _, ()| {
            Ok(discover::discover_countries())
        }),
        op(
            "discover_shelves",
            ["scope", "country"],
            |s, caller, (scope, country)| {
                Ok(discover::discover_shelves(s, caller.user, scope, country))
            },
        ),
        op("wishlist", ["country"], |s, caller, (country,)| {
            discover::wishlist(s, caller.user, country)
        }),
        op(
            "wishlist_set",
            ["item", "mark"],
            |s, caller, (item, Given(mark))| discover::wishlist_set(s, caller.user, item, mark),
        ),
        op("get_prefs", [], |s, caller, ()| prefs(s)?.get(caller.user)),
        op(
            "set_prefs",
            ["key", "value"],
            |s, caller, (key, value): (String, Value)| prefs(s)?.set(caller.user, &key, value),
        ),
        op("kindle_status", [], |s, caller, ()| {
            kindle::status(s, caller.user)
        }),
        op(
            "kindle_set_auto",
            ["target", "auto"],
            |s, caller, (target, auto)| kindle::set_auto(s, caller.user, target, auto),
        ),
        op(
            "kindle_set_rules",
            ["target", "rules"],
            |s, caller, (target, Given(rules))| send_rules::set(s, caller.user, target, rules),
        ),
        op(
            "kindle_set_email",
            ["address", "auto"],
            |s, caller, (address, auto)| kindle::set_email(s, caller.user, address, auto),
        ),
        op("kindle_test_email", [], |s, caller, ()| {
            kindle::test_email(s, caller.user)
        }),
        op(
            "kindle_send",
            ["ids", "target"],
            |s, caller, (ids, target)| kindle::send(s, caller.user, ids, target),
        ),
        op("reading_stats", ["offset"], |s, caller, (offset,)| {
            reading::reading_stats(s, caller.user, offset)
        }),
        op("set_reading_goals", ["goals"], |s, caller, (goals,)| {
            reading::set_reading_goals(s, caller.user, goals)
        }),
        op(
            "kindle_set_remove_finished",
            ["target", "on"],
            |s, caller, (target, on)| kindle::set_remove_finished(s, caller.user, target, on),
        ),
        op(
            "kindle_remove_from_device",
            ["target", "bookId"],
            |s, caller, (target, book_id)| {
                kindle::remove_from_device(s, caller.user, target, book_id)
            },
        ),
        op(
            "kindle_remove",
            ["target", "bookId"],
            |s, caller, (target, book_id)| kindle::remove(s, caller.user, target, book_id),
        ),
        op("kindle_device_files", ["target"], |s, caller, (target,)| {
            device_files::list(s, caller.user, target)
        }),
        op(
            "kindle_remove_files",
            ["target", "paths", "remove"],
            |s, caller, (target, paths, remove)| {
                device_files::remove(s, caller.user, target, paths, remove)
            },
        ),
        op(
            "kindle_link_file",
            ["target", "path", "link"],
            |s, caller, (target, path, link)| {
                device_files::link(s, caller.user, target, path, link)
            },
        ),
        op("naming", [], |s, _, ()| naming::naming(s)),
        op(
            "naming_preview",
            ["kind", "template"],
            |s, _, (kind, template)| naming::naming_preview(s, kind, template),
        ),
        op(
            "naming_set",
            ["kind", "template"],
            |s, _, (kind, Given(template))| naming::naming_set(s, kind, template),
        ),
        op("browse_dirs", ["path"], |s, _, (path,)| match &s.hosted {
            Some(policy) => policy.browse(path),
            None => Err(unknown("browse_dirs")),
        }),
        later(
            "set_cover_from_url",
            ["id", "url"],
            |s, _, (id, url)| async move { library::set_cover_from_url(&s, id, url).await },
        ),
        later("identify", ["query"], |_, _, (query,)| {
            library::identify(query)
        }),
        later("best_metadata", ["id"], |s, _, (id,)| async move {
            library::best_metadata(&s, id).await
        }),
        later("claude_set_key", ["key"], |s, _, (key,)| async move {
            reflow::claude::set_key(&s, key).await
        }),
        later(
            "ask_claude",
            ["id", "sheet"],
            |s, _, (id, sheet)| async move {
                reflow::reread::ask(&s, reflow::reread::Reader::Claude, id, sheet).await
            },
        ),
        later(
            "vision_models",
            ["url", "key"],
            |s, _, (url, key)| async move { reflow::vision::models(&s, url, key).await },
        ),
        later(
            "discover_shelf",
            ["id", "scope", "country"],
            |s, caller, (id, scope, country)| async move {
                discover::discover_shelf(&s, caller.user, id, scope, country).await
            },
        ),
        later(
            "discover_search",
            ["text", "scope", "country"],
            |s, caller, (text, scope, country)| async move {
                discover::discover_search(&s, caller.user, text, scope, country).await
            },
        ),
        later(
            "discover_add",
            ["gutenbergId"],
            |s, _, (gutenberg_id,)| async move { discover::discover_add(&s, gutenberg_id).await },
        ),
        later("discover_description", ["key"], |s, _, (key,)| async move {
            discover::discover_description(&s, key).await
        }),
        later(
            "audible_login_finish",
            ["id", "redirect"],
            |s, caller, (id, redirect)| async move {
                audible::audible_login_finish(&s, caller.user, id, redirect).await
            },
        ),
        job("audio_scan", ["rootIds"], |s, _, (root_ids,)| {
            audio::audio_scan(s, root_ids)
        }),
        job(
            "audio_transfer",
            ["ids", "destRootId", "destFolder", "mode", "verify"],
            |s, _, (ids, root, folder, mode, verify)| {
                audio::audio_transfer(s, ids, root, folder, mode, verify)
            },
        ),
        job("rename_files", ["kind", "check"], |s, _, (kind, check)| {
            naming::rename_files(s, kind, check)
        }),
        job("audible_sync", [], |s, caller, ()| {
            audible::audible_sync(s, caller.user)
        }),
        job("audible_download", ["ids"], |s, caller, (ids,)| {
            audible::audible_download(s, caller.user, ids)
        }),
        op("audio_import_status", [], |s, _, ()| audio_import::status(s)),
        op(
            "audio_set_chapters",
            ["id", "chapters"],
            |s, _, (id, chapters)| audio_import::audio_set_chapters(s, id, chapters),
        ),
        job(
            "audio_import",
            ["paths", "title", "authors", "bookId"],
            |s, caller, (paths, title, authors, book)| {
                audio_import::audio_import(s, caller.user, paths, title, authors, book)
            },
        ),
        job(
            "audio_convert",
            ["id", "deleteOriginals"],
            |s, caller, (id, delete)| audio_import::audio_convert(s, caller.user, id, delete),
        ),
        job("audio_find_chapters", ["id"], |s, caller, (id,)| {
            audio_import::audio_find_chapters(s, caller.user, id)
        }),
        job("pdf_to_epub", ["id", "replace"], |s, _, (id, replace)| {
            reflow::pdf_to_epub(s, id, replace)
        }),
        job(
            "read_again",
            ["reader", "id", "sheet"],
            |s, _, (reader, id, sheet)| Ok(reflow::reread::read_again(s, reader, id, sheet)),
        ),
        job("vision_connect", ["server"], |s, _, (server,)| {
            Ok(reflow::reread::connect(s, server))
        }),
    ]
}
