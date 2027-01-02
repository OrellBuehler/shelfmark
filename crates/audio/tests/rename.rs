mod common;

use std::path::Path;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::{Duration, SystemTime};

use common::Dir;
use common::audio_gen::{M4b, Mp3, jpeg};
use shelfmark_audio::rename::{self, Pass, Renames};
use shelfmark_audio::transfer::{self, Dest, Mode, Verify};
use shelfmark_audio::{AudioStore, LoftyReader, NewRoot, RootPatch, ScanSummary, scan};
use shelfmark_model::naming::{NameKind, Template};
use shelfmark_model::{AudioState, AudiobookDetail, LinkState};

const SERIES: &str = "{author}/{series}/{series_index:00} - {title}/{title}";
const PLAIN: &str = "{author}/{title}/{title}";

struct Fixture {
    _lib: Dir,
    audio: Dir,
    store: AudioStore,
    root: i64,
}

fn template(source: &str) -> Template {
    Template::parse(source, NameKind::Audiobooks).unwrap()
}

fn fixture(source: &str) -> Fixture {
    let lib = Dir::new();
    let audio = Dir::new();
    let store = AudioStore::open(lib.path()).unwrap();
    let root = store
        .add_root(&NewRoot {
            path: audio.path().to_string_lossy().into_owned(),
            managed: true,
            ..Default::default()
        })
        .unwrap()
        .id;
    store.set_template(Some(&template(source))).unwrap();
    let patch = RootPatch {
        rename: Some(true),
        ..Default::default()
    };
    assert!(store.update_root(root, &patch).unwrap().rename);
    Fixture {
        _lib: lib,
        audio,
        store,
        root,
    }
}

impl Fixture {
    fn scan(&self) -> ScanSummary {
        scan(&self.store, self.root, &LoftyReader, &AtomicBool::new(false), &|_| {}).unwrap()
    }

    fn run(&self, pass: Pass) -> Renames {
        rename::run(
            &self.store,
            self.root,
            pass,
            &LoftyReader,
            &AtomicBool::new(false),
            &|_, _, _| {},
        )
        .unwrap()
    }

    fn rename(&self) -> Renames {
        let before = self.ids();
        let check = self.run(Pass::Check);
        let done = self.run(Pass::Rename);
        assert_eq!(check, done);
        let s = self.scan();
        assert_eq!((s.added, s.updated, s.missing), (0, 0, 0), "{:?}", self.files());
        assert_eq!(self.ids(), before);
        for detail in self.books() {
            for file in &detail.files {
                assert!(self.audio.path().join(&file.rel_path).is_file(), "{}", file.rel_path);
            }
        }
        done
    }

    fn ids(&self) -> Vec<i64> {
        let mut ids: Vec<i64> = self.store.list(0).unwrap().iter().map(|r| r.id).collect();
        ids.sort();
        ids
    }

    fn books(&self) -> Vec<AudiobookDetail> {
        self.ids().into_iter().map(|id| self.store.detail(id).unwrap()).collect()
    }

    fn files(&self) -> Vec<String> {
        let mut out = Vec::new();
        list(self.audio.path(), "", &mut out);
        out.sort();
        out
    }
}

fn list(dir: &Path, rel: &str, out: &mut Vec<String>) {
    let mut empty = true;
    for entry in std::fs::read_dir(dir).unwrap() {
        empty = false;
        let entry = entry.unwrap();
        let name = format!("{rel}{}", entry.file_name().to_string_lossy());
        if entry.path().is_dir() {
            list(&entry.path(), &format!("{name}/"), out);
        } else {
            out.push(name);
        }
    }
    if empty && !rel.is_empty() {
        out.push(rel.to_string());
    }
}

fn book(title: &str, author: &str) -> M4b {
    M4b::new(60_000).text(b"\xa9nam", title).text(b"\xa9ART", author)
}

fn track(title: &str, album: &str, n: u32) -> Vec<u8> {
    Mp3::new(10)
        .text(b"TIT2", title)
        .text(b"TALB", album)
        .text(b"TPE1", "Jane Austen")
        .text(b"TRCK", &n.to_string())
        .build()
}

fn problems(renames: &Renames) -> Vec<&str> {
    renames.renames.iter().filter_map(|r| r.problem.as_deref()).collect()
}

#[test]
fn a_book_moves_with_everything_in_its_folder() {
    let f = fixture(SERIES);
    let dune = book("Dune", "Frank Herbert")
        .free("com.apple.iTunes", "ASIN", "B002V1A0WE")
        .build();
    f.audio.old("Dune [B002V1A0WE]/Dune [B002V1A0WE].m4b", &dune);
    f.audio.old("Dune [B002V1A0WE]/Dune [B002V1A0WE].jpg", &jpeg(20, 20));
    f.audio.old(
        "Dune [B002V1A0WE]/Dune [B002V1A0WE].metadata.json",
        br#"{"asin":"B002V1A0WE","series":[{"title":"Dune Chronicles","sequence":"1"}]}"#,
    );
    f.audio.old("Dune [B002V1A0WE]/notes.txt", b"mine");
    f.audio.old("Dune [B002V1A0WE]/.originals/1.mp3", b"kept");
    f.audio.old("Emma/Emma.m4b", &book("Emma", "Jane Austen").build());
    f.scan();
    let dune = f.books().iter().find(|b| b.row.title == "Dune").unwrap().row.id;
    f.store.set_link(dune, 5, None, LinkState::Manual).unwrap();

    let check = f.run(Pass::Check);
    assert_eq!((check.total, check.renames.len()), (2, 2));
    assert!(f.audio.path().join("Emma/Emma.m4b").is_file());

    let done = f.rename();
    assert!(problems(&done).is_empty());
    let one = done.renames.iter().find(|r| r.title == "Dune").unwrap();
    assert_eq!(one.from, "Dune [B002V1A0WE]/Dune [B002V1A0WE].m4b");
    assert_eq!(one.to, "Frank Herbert/Dune Chronicles/01 - Dune/Dune.m4b");
    assert_eq!(one.files, 3);
    assert_eq!(
        f.files(),
        [
            "Frank Herbert/Dune Chronicles/01 - Dune/.originals/1.mp3",
            "Frank Herbert/Dune Chronicles/01 - Dune/Dune.jpg",
            "Frank Herbert/Dune Chronicles/01 - Dune/Dune.m4b",
            "Frank Herbert/Dune Chronicles/01 - Dune/Dune.metadata.json",
            "Frank Herbert/Dune Chronicles/01 - Dune/notes.txt",
            "Jane Austen/Emma/Emma.m4b",
        ]
    );
    assert_eq!(f.store.all_links().unwrap()[0].audiobook_id, dune);
    assert!(f.rename().renames.is_empty());
}

#[test]
fn tracks_are_numbered_and_stay_one_audiobook() {
    for (source, first, last) in [
        (PLAIN, "Emma - 01.mp3", "Emma - 11.mp3"),
        (
            "{author}/{title}/{track:000} - {title}",
            "001 - Emma.mp3",
            "011 - Emma.mp3",
        ),
        (
            "{author}/{title}/{title} {track:00} [{asin}]",
            "Emma 01.mp3",
            "Emma 11.mp3",
        ),
        (
            "{author}/{title}/{title} [{asin}]",
            "Emma [B00AAAAAA1] - 01.mp3",
            "Emma [B00AAAAAA1] - 11.mp3",
        ),
    ] {
        let f = fixture(source);
        for n in 1..=11 {
            f.audio.old(
                &format!("emma audio/Chapter {n}.mp3"),
                &track(&format!("Chapter {n}"), "Emma", n),
            );
        }
        f.audio.old("emma audio/cover.jpg", &jpeg(20, 20));
        f.audio.old("emma audio/info.metadata.json", br#"{"asin":"B00AAAAAA1"}"#);
        f.scan();
        assert_eq!(f.books()[0].row.asin.as_deref(), Some("B00AAAAAA1"));
        let done = f.rename();
        assert_eq!((done.renames.len(), done.renames[0].files), (1, 13));
        let files = f.files();
        assert!(files.contains(&format!("Jane Austen/Emma/{first}")), "{files:?}");
        assert!(files.contains(&format!("Jane Austen/Emma/{last}")), "{files:?}");
        assert!(files.contains(&"Jane Austen/Emma/cover.jpg".to_string()));
        assert_eq!(files.len(), 13);

        let store = AudioStore::open(Dir::new().path()).unwrap();
        let root = store
            .add_root(&NewRoot {
                path: f.audio.path().to_string_lossy().into_owned(),
                ..Default::default()
            })
            .unwrap();
        let fresh = scan(&store, root.id, &LoftyReader, &AtomicBool::new(false), &|_| {}).unwrap();
        assert_eq!((fresh.audiobooks, fresh.issues), (1, 0), "{files:?}");
        let row = &store.list(0).unwrap()[0];
        assert_eq!((row.file_count, row.title.as_str()), (11, "Emma"));
    }
}

#[test]
fn track_numbers_that_repeat_fall_back_to_the_order_of_the_names() {
    let f = fixture(PLAIN);
    for (name, n) in [("1-1", 1), ("1-2", 2), ("2-1", 1), ("10-1", 1)] {
        f.audio.old(
            &format!("Emma/Disc {name}.mp3"),
            &track(&format!("part {name}"), "Emma", n),
        );
    }
    f.scan();
    f.rename();
    let titles: Vec<(String, String)> = f.books()[0]
        .files
        .iter()
        .map(|x| (x.rel_path.clone(), x.title.clone().unwrap()))
        .collect();
    for (name, title) in [("01", "1-1"), ("02", "1-2"), ("03", "2-1"), ("04", "10-1")] {
        let wanted = (
            format!("Jane Austen/Emma/Emma - {name}.mp3"),
            format!("part {title}"),
        );
        assert!(titles.contains(&wanted), "{wanted:?} {titles:?}");
    }
}

#[test]
fn files_swap_their_names() {
    let f = fixture(PLAIN);
    f.audio.old("Jane Austen/Emma/Emma - 01.mp3", &track("Two", "Emma", 2));
    f.audio.old("Jane Austen/Emma/Emma - 02.mp3", &track("One", "Emma", 1));
    f.scan();
    let done = f.rename();
    assert!(problems(&done).is_empty(), "{done:?}");
    for file in &f.books()[0].files {
        let (name, n) = match file.title.as_deref() {
            Some("One") => ("Emma - 01.mp3", 1),
            _ => ("Emma - 02.mp3", 2),
        };
        assert!(file.rel_path.ends_with(name));
        assert_eq!(
            std::fs::read(f.audio.path().join(&file.rel_path)).unwrap(),
            track(file.title.as_deref().unwrap(), "Emma", n)
        );
    }
}

#[test]
fn two_books_with_one_name_stay_apart() {
    let f = fixture(PLAIN);
    for asin in ["B00AAAAAA1", "B00AAAAAA2"] {
        f.audio.old(
            &format!("x{asin}/a.m4b"),
            &book("Emma", "Jane Austen")
                .free("com.apple.iTunes", "ASIN", asin)
                .build(),
        );
    }
    f.audio.old("y1/a.m4b", &book("Dune", "Frank Herbert").build());
    f.audio.old("y2/a.m4b", &book("dune", "Frank Herbert").build());
    f.scan();
    let done = f.rename();
    assert!(problems(&done).is_empty(), "{done:?}");
    let files = f.files();
    assert_eq!(files.len(), 4);
    assert_eq!(files.iter().filter(|p| p.starts_with("Jane Austen/Emma/")).count(), 1);
    assert_eq!(files.iter().filter(|p| p.starts_with("Jane Austen/Emma [B00AAAAAA")).count(), 1);
    assert_eq!(files.iter().filter(|p| p.contains(" (2)/")).count(), 1);
    assert!(f.rename().renames.is_empty());
}

#[test]
fn an_asin_only_known_from_the_name_is_kept() {
    let f = fixture(PLAIN);
    f.audio.old(
        "Dune [B002V1A0WE]/Dune [B002V1A0WE].m4b",
        &book("Dune", "Frank Herbert").build(),
    );
    f.scan();
    f.rename();
    assert_eq!(f.files(), ["Frank Herbert/Dune [B002V1A0WE]/Dune.m4b"]);
    assert_eq!(f.books()[0].row.asin.as_deref(), Some("B002V1A0WE"));
    assert!(f.rename().renames.is_empty());
}

#[test]
fn books_that_would_lose_what_their_folder_says_are_left_alone() {
    let f = fixture(SERIES);
    f.audio.old("Jane Austen/Emma read by me/x.m4b", &M4b::new(60_000).no_tags().build());
    f.audio.old(
        "Frank Herbert/The Dune/x.m4b",
        &M4b::new(60_000).text(b"\xa9nam", "Dune").build(),
    );
    f.audio.old("old/Persuasion.m4b", &book("Persuasion", "Jane Austen").build());
    f.audio.old("old/.nomedia", b"");
    f.scan();
    f.audio.old("old/second.m4b", &book("Lady Susan", "Jane Austen").build());
    let done = f.run(Pass::Rename);
    let found = problems(&done);
    assert_eq!(found.len(), 2, "{done:?}");
    assert!(found.iter().any(|p| p.contains("no title")));
    assert!(found.iter().any(|p| p.contains("other audio files")));
    assert_eq!(
        f.files(),
        [
            "Frank Herbert/Dune/Dune.m4b",
            "Jane Austen/Emma read by me/x.m4b",
            "old/.nomedia",
            "old/Persuasion.m4b",
            "old/second.m4b",
        ]
    );
    let dune = f.books().into_iter().find(|b| b.row.title == "Dune").unwrap();
    assert_eq!(dune.row.authors, ["Frank Herbert"]);
}

#[test]
fn a_file_in_the_way_is_never_overwritten() {
    let f = fixture(PLAIN);
    f.audio.old("a/a.m4b", &book("Emma", "Jane Austen").build());
    f.audio.write("Jane Austen/Emma/Emma.txt", b"mine");
    f.audio.write("Jane Austen/Emma (2)/Emma.m4b", b"");
    f.scan();
    f.rename();
    assert_eq!(
        f.files(),
        [
            "Jane Austen/Emma (2)/Emma.m4b",
            "Jane Austen/Emma (3)/Emma.m4b",
            "Jane Austen/Emma/Emma.txt",
        ]
    );
}

#[test]
fn several_books_in_one_folder_get_folders_of_their_own() {
    let f = fixture(PLAIN);
    f.audio.old("Emma [B00AAAAAA1].m4b", &book("Emma", "Jane Austen").build());
    f.audio.old("Emma [B00AAAAAA1].jpg", &jpeg(20, 20));
    f.audio.old("Dune [B002V1A0WE].m4b", &book("Dune", "Frank Herbert").build());
    f.audio.old("readme.txt", b"mine");
    f.scan();
    f.rename();
    assert_eq!(
        f.files(),
        [
            "Frank Herbert/Dune [B002V1A0WE]/Dune.m4b",
            "Jane Austen/Emma [B00AAAAAA1]/Emma.jpg",
            "Jane Austen/Emma [B00AAAAAA1]/Emma.m4b",
            "readme.txt",
        ]
    );
}

#[test]
fn after_a_scan_only_quiet_folders_are_renamed() {
    let f = fixture(PLAIN);
    f.audio.old("a/a.m4b", &book("Emma", "Jane Austen").build());
    f.scan();
    assert!(f.run(Pass::AfterScan).renames.is_empty());
    assert_eq!(f.files(), ["a/a.m4b"]);
    let long_ago = SystemTime::now() - Duration::from_secs(600);
    std::fs::File::open(f.audio.path().join("a"))
        .unwrap()
        .set_modified(long_ago)
        .unwrap();
    assert_eq!(f.run(Pass::AfterScan).renames.len(), 1);
    assert_eq!(f.files(), ["Jane Austen/Emma/Emma.m4b"]);
}

#[test]
fn it_is_off_until_a_template_and_a_location_ask_for_it() {
    let f = fixture(PLAIN);
    f.audio.old("a/a.m4b", &book("Emma", "Jane Austen").build());
    f.scan();
    let run = || {
        rename::run(
            &f.store,
            f.root,
            Pass::Rename,
            &LoftyReader,
            &AtomicBool::new(false),
            &|_, _, _| {},
        )
    };
    f.store.set_template(None).unwrap();
    assert!(run().is_err());
    f.store.set_template(Some(&template(PLAIN))).unwrap();
    let off = RootPatch {
        rename: Some(false),
        ..Default::default()
    };
    f.store.update_root(f.root, &off).unwrap();
    assert!(run().is_err());
    assert_eq!(f.files(), ["a/a.m4b"]);
}

#[test]
fn cancelling_stops_between_books() {
    let f = fixture(PLAIN);
    for name in ["a", "b", "c"] {
        f.audio.old(&format!("{name}/x.m4b"), &book(name, "Jane Austen").build());
    }
    f.scan();
    let cancel = AtomicBool::new(false);
    let moved = AtomicBool::new(false);
    let done = rename::run(&f.store, f.root, Pass::Rename, &LoftyReader, &cancel, &|n, _, _| {
        if n == 1 && moved.swap(true, Ordering::SeqCst) {
            cancel.store(true, Ordering::SeqCst);
        }
    })
    .unwrap();
    assert!(done.cancelled);
    assert_eq!(done.renames.len(), 1);
    assert_eq!(f.scan().missing, 0);
}

#[test]
fn copies_and_moves_follow_the_template_of_the_destination() {
    let f = fixture(SERIES);
    let source = Dir::new();
    let from = f
        .store
        .add_root(&NewRoot {
            path: source.path().to_string_lossy().into_owned(),
            ..Default::default()
        })
        .unwrap()
        .id;
    source.old("e/emma.m4b", &book("Emma", "Jane Austen").build());
    source.old("e/emma.jpg", &jpeg(20, 20));
    source.old("p/p.m4b", &book("Persuasion", "Jane Austen").build());
    f.audio.old("Jane Austen/Emma/Letters/Letters.m4b", &book("Letters", "Jane Austen").build());
    let rescan = || scan(&f.store, from, &LoftyReader, &AtomicBool::new(false), &|_| {}).unwrap();
    rescan();
    f.scan();
    let id = |title: &str| f.books().iter().find(|b| b.row.title == title).unwrap().row.id;
    let go = |title: &str, mode| {
        let plan = transfer::plan(&f.store, &[id(title)], &Dest::Root(f.root)).unwrap();
        assert_eq!(plan.items[0].skip, None);
        let cancel = AtomicBool::new(false);
        let done = transfer::run(&f.store, &plan, mode, Verify::Full, &cancel, &|_| {}).unwrap();
        assert_eq!((done.done, done.failed.len()), (1, 0), "{done:?}");
    };
    go("Emma", Mode::Move);
    go("Persuasion", Mode::Copy);
    assert_eq!(
        f.files(),
        [
            "Jane Austen/Emma/Emma.jpg",
            "Jane Austen/Emma/Emma.m4b",
            "Jane Austen/Emma/Letters/Letters.m4b",
            "Jane Austen/Persuasion/Persuasion.m4b",
        ]
    );
    assert!(!source.path().join("e").exists());
    assert!(source.path().join("p/p.m4b").is_file());
    let s = f.scan();
    assert_eq!((s.unchanged, s.added, s.missing), (2, 1, 0));
    assert!(f.books().iter().all(|b| b.row.state == AudioState::Present));
}

#[test]
fn new_downloads_get_a_free_name() {
    let f = fixture(PLAIN);
    let asin = |asin: &str| shelfmark_model::AudiobookRow {
        title: "Emma".into(),
        authors: vec!["Jane Austen".into()],
        asin: Some(asin.into()),
        ..Default::default()
    };
    let spot = |row| rename::spot_for_new(&template(PLAIN), f.audio.path(), &row).unwrap();
    assert_eq!(spot(asin("B00AAAAAA1")), ("Jane Austen/Emma".into(), "Emma".into()));
    f.audio.old("Jane Austen/Emma/Emma.m4b", &book("Emma", "Jane Austen").build());
    assert_eq!(
        spot(asin("B00AAAAAA2")),
        ("Jane Austen/Emma [B00AAAAAA2]".into(), "Emma".into())
    );
}

#[test]
fn samples_show_real_books() {
    let f = fixture(PLAIN);
    f.audio.old("a/a.m4b", &book("Emma", "Jane Austen").build());
    f.audio.old("b/b.m4b", &book("Dune", "Frank Herbert").build());
    f.scan();
    let samples = rename::samples(&f.store, &template(PLAIN), 1).unwrap();
    assert_eq!(samples.len(), 1);
    let samples = rename::samples(&f.store, &template(PLAIN), 5).unwrap();
    let mut to: Vec<&str> = samples.iter().map(|s| s.to.as_str()).collect();
    to.sort();
    assert_eq!(to, ["Frank Herbert/Dune/Dune.m4b", "Jane Austen/Emma/Emma.m4b"]);
}

#[test]
fn a_rename_waits_for_a_scan_and_can_be_cancelled_meanwhile() {
    let f = fixture(PLAIN);
    f.audio.old("a/a.m4b", &book("Emma", "Jane Austen").build());
    let tried = AtomicBool::new(false);
    scan(&f.store, f.root, &LoftyReader, &AtomicBool::new(false), &|_| {
        if !tried.swap(true, Ordering::SeqCst) {
            let cancelled = AtomicBool::new(true);
            let result = rename::run(
                &f.store,
                f.root,
                Pass::Rename,
                &LoftyReader,
                &cancelled,
                &|_, _, _| {},
            );
            assert!(matches!(result, Err(shelfmark_audio::Error::Cancelled)));
        }
    })
    .unwrap();
    assert!(tried.load(Ordering::SeqCst));
    assert_eq!(f.rename().renames.len(), 1);
}
