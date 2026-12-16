use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::process::{Command, Stdio};
use std::sync::{Mutex, MutexGuard};

use chrono::{DateTime, Datelike};
use serde_json::Value;
use shelfmark_library::Library;
use shelfmark_model::ListQuery;
use tempfile::TempDir;

pub const DOCUMENTED_EXTRAS: &[&str] = &["Audiobooks", "shelfmark.db"];

const INSPECT: &str = r#"
import json, os
from calibre.db.legacy import LibraryDatabase
from calibre.ebooks.metadata import authors_to_sort_string, title_sort
db = LibraryDatabase(os.environ["SM_LIB"])
api = db.new_api
be = api.backend
books = {}
for i in sorted(api.all_book_ids()):
    title = api.field_for("title", i)
    authors = api.field_for("authors", i) or ("Unknown",)
    author = authors[0]
    langs = api.field_for("languages", i)
    fmts = sorted(api.formats(i))
    extlen = max([len(f) for f in fmts] or [9]) + 1
    books[i] = {
        "title": title,
        "title_sort": api.field_for("sort", i),
        "expected_title_sort": title_sort(title, lang=langs[0] if langs else None),
        "expected_author_sort": authors_to_sort_string(authors),
        "path": api.field_for("path", i),
        "expected_path": be.construct_path_name(i, title, author),
        "expected_name": be.construct_file_name(i, title, author, extlen),
        "files": {f: (api.format_abspath(i, f) or "") for f in fmts},
    }
trash = [
    {"id": e.book_id, "title": e.title, "author": e.author, "restorable": e.restorable}
    for e in api.list_trash_entries()[0]
]
db.close()
print("JSON:" + json.dumps({"books": books, "trash": trash}))
"#;

static ONE_AT_A_TIME: Mutex<()> = Mutex::new(());

pub struct Calibre {
    bin: PathBuf,
    state: TempDir,
    _turn: MutexGuard<'static, ()>,
}

impl Calibre {
    pub fn find() -> Option<Calibre> {
        let bin = match std::env::var_os("CALIBRE_BIN") {
            Some(dir) => Some(PathBuf::from(dir)),
            None => std::env::split_paths(&std::env::var_os("PATH").unwrap_or_default())
                .find(|d| d.join("calibredb").is_file()),
        };
        let Some(bin) = bin.filter(|b| b.join("calibredb").is_file()) else {
            assert!(
                std::env::var_os("SHELFMARK_REQUIRE_CALIBRE").is_none(),
                "calibredb not found but SHELFMARK_REQUIRE_CALIBRE is set"
            );
            eprintln!("calibredb not found (set CALIBRE_BIN to the folder holding it), skipping");
            return None;
        };
        let state = TempDir::new().unwrap();
        for d in ["home", "config", "cache", "tmp"] {
            std::fs::create_dir(state.path().join(d)).unwrap();
        }
        let cal = Calibre {
            bin,
            state,
            _turn: ONE_AT_A_TIME.lock().unwrap_or_else(|e| e.into_inner()),
        };
        eprintln!(
            "testing against {}",
            cal.run("calibredb", &["--version"]).trim()
        );
        Some(cal)
    }

    fn command(&self, tool: &str) -> Command {
        let s = self.state.path();
        let mut c = Command::new(self.bin.join(tool));
        c.env("HOME", s.join("home"))
            .env("CALIBRE_CONFIG_DIRECTORY", s.join("config"))
            .env("CALIBRE_CACHE_DIRECTORY", s.join("cache"))
            .env("CALIBRE_TEMP_DIR", s.join("tmp"))
            .env("QT_QPA_PLATFORM", "offscreen")
            .env("LANG", "C.UTF-8")
            .stdin(Stdio::null());
        c
    }

    fn output(&self, mut c: Command) -> String {
        let out = c.output().unwrap();
        let text = |b: &[u8]| String::from_utf8_lossy(b).into_owned();
        assert!(
            out.status.success(),
            "{c:?} failed with {}\nstdout: {}\nstderr: {}",
            out.status,
            text(&out.stdout),
            text(&out.stderr)
        );
        text(&out.stdout)
    }

    pub fn run(&self, tool: &str, args: &[&str]) -> String {
        let mut c = self.command(tool);
        c.args(args);
        self.output(c)
    }

    pub fn db(&self, lib: &Path, args: &[&str]) -> String {
        let mut c = self.command("calibredb");
        c.arg("--library-path").arg(lib).args(args);
        self.output(c)
    }

    pub fn create_library(&self, lib: &Path) {
        self.db(lib, &["list"]);
        assert!(lib.join("metadata.db").is_file());
    }

    pub fn add(&self, lib: &Path, args: &[&str]) -> i64 {
        let mut a = vec!["add", "--duplicates"];
        a.extend(args);
        let out = self.db(lib, &a);
        out.lines()
            .find_map(|l| l.strip_prefix("Added book ids: "))
            .and_then(|s| s.trim().parse().ok())
            .unwrap_or_else(|| panic!("calibredb add {args:?} printed no book id: {out}"))
    }

    pub fn set(&self, lib: &Path, id: i64, fields: &[(&str, &str)]) {
        let id = id.to_string();
        let pairs: Vec<String> = fields.iter().map(|(k, v)| format!("{k}:{v}")).collect();
        let mut a = vec!["set_metadata", id.as_str()];
        for p in &pairs {
            a.extend(["--field", p.as_str()]);
        }
        self.db(lib, &a);
    }

    pub fn list(&self, lib: &Path) -> BTreeMap<i64, Value> {
        let out = self.db(lib, &["list", "--for-machine", "--fields", "all"]);
        let rows: Vec<Value> = serde_json::from_str(&out)
            .unwrap_or_else(|e| panic!("calibredb list --for-machine is not JSON ({e}): {out}"));
        rows.into_iter()
            .map(|r| (r["id"].as_i64().unwrap(), r))
            .collect()
    }

    pub fn show(&self, lib: &Path, id: i64) -> BTreeMap<String, String> {
        parse_pairs(&self.db(lib, &["show_metadata", &id.to_string()]))
    }

    pub fn ebook_meta(&self, file: &Path) -> BTreeMap<String, String> {
        parse_pairs(&self.run("ebook-meta", &[file.to_str().unwrap()]))
    }

    pub fn check_library(&self, lib: &Path) -> Vec<Vec<String>> {
        self.db(lib, &["check_library", "--csv"])
            .lines()
            .map(csv_row)
            .filter(|r| r.len() == 3)
            .collect()
    }

    pub fn inspect(&self, lib: &Path) -> Value {
        let mut c = self.command("calibre-debug");
        c.arg("-c").arg(INSPECT).env("SM_LIB", lib);
        let out = self.output(c);
        let json = out
            .lines()
            .find_map(|l| l.strip_prefix("JSON:"))
            .unwrap_or_else(|| panic!("calibre-debug printed no JSON: {out}"));
        serde_json::from_str(json).unwrap()
    }

    pub fn debug(&self, lib: &Path, script: &str) -> String {
        let mut c = self.command("calibre-debug");
        c.arg("-c").arg(script).env("SM_LIB", lib);
        self.output(c)
    }
}

fn parse_pairs(text: &str) -> BTreeMap<String, String> {
    let mut out = BTreeMap::new();
    let mut last: Option<String> = None;
    for line in text.lines() {
        match line.split_once(" : ") {
            Some((k, v)) if !k.starts_with(' ') && !k.is_empty() => {
                let k = k.trim_end().to_string();
                out.insert(k.clone(), v.to_string());
                last = Some(k);
            }
            _ => {
                if let Some(v) = last.as_ref().and_then(|k| out.get_mut(k)) {
                    v.push('\n');
                    v.push_str(line);
                }
            }
        }
    }
    out
}

fn csv_row(line: &str) -> Vec<String> {
    let mut fields = Vec::new();
    let mut cur = String::new();
    let mut quoted = false;
    let mut chars = line.chars().peekable();
    while let Some(c) = chars.next() {
        match (c, quoted) {
            ('"', true) if chars.peek() == Some(&'"') => {
                cur.push('"');
                chars.next();
            }
            ('"', _) => quoted = !quoted,
            (',', false) => fields.push(std::mem::take(&mut cur)),
            (c, _) => cur.push(c),
        }
    }
    fields.push(cur);
    fields
}

pub type Fields = BTreeMap<&'static str, String>;

pub fn diff(what: &str, a: (&str, &Fields), b: (&str, &Fields)) -> Vec<String> {
    let keys: BTreeSet<_> = a.1.keys().chain(b.1.keys()).collect();
    keys.into_iter()
        .filter(|k| a.1.get(*k) != b.1.get(*k))
        .map(|k| {
            format!(
                "{what}: {k}: {}={} {}={}",
                a.0,
                a.1.get(k).map_or("-", |s| s.as_str()),
                b.0,
                b.1.get(k).map_or("-", |s| s.as_str())
            )
        })
        .collect()
}

fn seconds(s: &str) -> Option<i64> {
    let dt = DateTime::parse_from_rfc3339(s).ok()?;
    (dt.year() > 101).then(|| dt.timestamp())
}

fn rel(lib: &Path, p: &Path) -> String {
    p.strip_prefix(lib).unwrap_or(p).display().to_string()
}

fn text(v: &Value, key: &str) -> Option<String> {
    v.get(key).and_then(Value::as_str).map(str::to_string)
}

fn strings(v: &Value, key: &str) -> Vec<String> {
    v.get(key)
        .and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(|x| x.as_str().map(str::to_string))
                .collect()
        })
        .unwrap_or_default()
}

fn when(s: Option<&str>) -> String {
    format!("{:?}", s.and_then(seconds))
}

pub fn shelfmark_fields(lib: &Library, id: i64) -> Fields {
    let book = lib.get_book(id).unwrap();
    let s = &book.summary;
    let mut files: Vec<String> = book
        .files
        .iter()
        .map(|f| match lib.format_path(id, &f.format) {
            Ok(p) => rel(lib.dir(), &p),
            Err(e) => format!("{} ({e})", f.format),
        })
        .collect();
    files.sort();
    let cover = lib.cover_path(id).unwrap().map(|p| rel(lib.dir(), &p));
    let mut f = Fields::new();
    f.insert("title", s.title.clone());
    f.insert("title_sort", s.sort.clone());
    f.insert("authors", format!("{:?}", s.authors));
    f.insert("author_sort", s.author_sort.clone());
    f.insert("series", format!("{:?}", s.series));
    f.insert("series_index", format!("{:.4}", s.series_index));
    f.insert("tags", format!("{:?}", s.tags));
    f.insert("publisher", format!("{:?}", s.publisher));
    f.insert("languages", format!("{:?}", s.languages));
    f.insert("rating", s.rating.unwrap_or(0).to_string());
    f.insert("identifiers", format!("{:?}", s.identifiers));
    f.insert("comments", format!("{:?}", book.comments));
    f.insert("uuid", book.uuid.clone());
    f.insert("size", s.size.to_string());
    f.insert("timestamp", when(Some(&s.timestamp)));
    f.insert("pubdate", when(s.pubdate.as_deref()));
    f.insert("last_modified", when(Some(&s.last_modified)));
    f.insert("files", format!("{files:?}"));
    f.insert("cover", format!("{cover:?}"));
    f
}

pub fn calibre_fields(lib: &Path, v: &Value, title_sort: &str) -> Fields {
    let authors: Vec<String> = text(v, "authors")
        .map(|a| a.split(" & ").map(str::to_string).collect())
        .unwrap_or_default();
    let identifiers: BTreeMap<String, String> = v
        .get("identifiers")
        .and_then(Value::as_object)
        .map(|o| {
            o.iter()
                .filter_map(|(k, v)| Some((k.clone(), v.as_str()?.to_string())))
                .collect()
        })
        .unwrap_or_default();
    let mut files: Vec<String> = strings(v, "formats")
        .iter()
        .map(|p| rel(lib, Path::new(p)))
        .collect();
    files.sort();
    let cover = text(v, "cover").map(|p| rel(lib, Path::new(&p)));
    let mut f = Fields::new();
    f.insert("title", text(v, "title").unwrap_or_default());
    f.insert("title_sort", title_sort.to_string());
    f.insert("authors", format!("{authors:?}"));
    f.insert("author_sort", text(v, "author_sort").unwrap_or_default());
    f.insert("series", format!("{:?}", text(v, "series")));
    f.insert(
        "series_index",
        format!("{:.4}", v["series_index"].as_f64().unwrap_or(1.0)),
    );
    f.insert("tags", format!("{:?}", strings(v, "tags")));
    f.insert("publisher", format!("{:?}", text(v, "publisher")));
    f.insert("languages", format!("{:?}", strings(v, "languages")));
    f.insert("rating", v["rating"].as_u64().unwrap_or(0).to_string());
    f.insert("identifiers", format!("{identifiers:?}"));
    f.insert("comments", format!("{:?}", text(v, "comments")));
    f.insert("uuid", text(v, "uuid").unwrap_or_default());
    f.insert("size", v["size"].as_u64().unwrap_or(0).to_string());
    f.insert("timestamp", when(text(v, "timestamp").as_deref()));
    f.insert("pubdate", when(text(v, "pubdate").as_deref()));
    f.insert("last_modified", when(text(v, "last_modified").as_deref()));
    f.insert("files", format!("{files:?}"));
    f.insert("cover", format!("{cover:?}"));
    f
}

pub fn disagreements(cal: &Calibre, lib: &Library) -> Vec<String> {
    let dir = lib.dir();
    let listed = cal.list(dir);
    let inspected = cal.inspect(dir);
    let mut problems = Vec::new();

    let mine: BTreeSet<i64> = lib
        .list_books(&ListQuery::default())
        .unwrap()
        .iter()
        .map(|b| b.id)
        .collect();
    let theirs: BTreeSet<i64> = listed.keys().copied().collect();
    if mine != theirs {
        problems.push(format!("book ids: shelfmark={mine:?} calibre={theirs:?}"));
    }

    for id in mine.intersection(&theirs) {
        let info = &inspected["books"][id.to_string()];
        let sort = info["title_sort"].as_str().unwrap_or_default();
        let a = shelfmark_fields(lib, *id);
        let b = calibre_fields(dir, &listed[id], sort);
        let what = format!("book {id} {:?}", a["title"]);
        problems.extend(diff(&what, ("shelfmark", &a), ("calibre", &b)));

        for (field, stored, expected) in [
            ("title_sort", &a["title_sort"], &info["expected_title_sort"]),
            (
                "author_sort",
                &a["author_sort"],
                &info["expected_author_sort"],
            ),
        ] {
            let expected = expected.as_str().unwrap_or_default();
            if stored != expected {
                problems.push(format!(
                    "{what}: {field}: stored={stored:?} calibre would generate={expected:?}"
                ));
            }
        }

        let path = info["path"].as_str().unwrap_or_default();
        let want_path = info["expected_path"].as_str().unwrap_or_default();
        if path != want_path {
            problems.push(format!(
                "{what}: folder: stored={path:?} calibre would use={want_path:?}"
            ));
        }
        let want_name = info["expected_name"].as_str().unwrap_or_default();
        for (format, file) in info["files"].as_object().into_iter().flatten() {
            let file = file.as_str().unwrap_or_default();
            let want = format!("{want_name}.{}", format.to_lowercase());
            let have = Path::new(file)
                .file_name()
                .map(|n| n.to_string_lossy().into_owned())
                .unwrap_or_default();
            if have != want {
                problems.push(format!(
                    "{what}: {format} file: stored={have:?} calibre would use={want:?}"
                ));
            }
        }
    }

    for row in cal.check_library(dir) {
        let top = row[2].split('/').next().unwrap_or_default();
        if !DOCUMENTED_EXTRAS.contains(&top) {
            problems.push(format!(
                "check_library: {}: {:?} ({:?})",
                row[0], row[1], row[2]
            ));
        }
    }
    problems
}

pub fn assert_agree(step: &str, cal: &Calibre, lib: &Library) {
    let problems = disagreements(cal, lib);
    assert!(
        problems.is_empty(),
        "after {step}, calibre and shelfmark disagree:\n{}",
        problems.join("\n")
    );
}
