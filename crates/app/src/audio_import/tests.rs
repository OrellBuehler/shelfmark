use std::process::Command;

use shelfmark_audio::{AudioStore, RootPatch, scan};
use shelfmark_model::naming::{NameKind, Template};
use tempfile::TempDir;

use super::*;
use crate::{Hosted, Service};

struct Setup {
    dir: TempDir,
    service: Service,
    root: AudioRoot,
}

struct Announcer(Vec<(u64, &'static str)>);

impl Ear for Announcer {
    fn hear(&mut self, from: u64, to: u64) -> shelfmark_chapters::Result<Vec<Piece>> {
        let here = self.0.iter().filter(|(ms, _)| (from..to).contains(ms));
        let pieces = here.map(|(ms, text)| Piece {
            start_ms: *ms,
            end_ms: ms + 900,
            text: text.to_string(),
        });
        Ok(pieces.collect())
    }
}

fn deaf(_: &Work, _: &Path) -> Result<Box<dyn Ear>, Stop> {
    Err(Stop::Failed("no speech recognition".into()))
}

fn three_chapters(_: &Work, _: &Path) -> Result<Box<dyn Ear>, Stop> {
    let said = vec![(300, "Chapter One. Arrival."), (12_300, "Chapter Two."), (24_300, "Chapter 3")];
    Ok(Box::new(Announcer(said)))
}

fn setup() -> Setup {
    let dir = tempfile::tempdir().unwrap();
    let hosted = Hosted {
        library: dir.path().join("library"),
        media_roots: Vec::new(),
        uploads: dir.path().join("uploads"),
    };
    let service = Service::hosted(&dir.path().join("config"), &dir.path().join("cache"), hosted, None).unwrap();
    let root = crate::audio::audio_add_root(service.state(), None, true).unwrap();
    Setup { dir, service, root }
}

fn sound_file(path: &Path, seconds: u32, tags: &[(&str, &str)]) {
    fs::create_dir_all(path.parent().unwrap()).unwrap();
    let mut command = Command::new("ffmpeg");
    command.args(["-loglevel", "error", "-y", "-f", "lavfi", "-i"]);
    command.arg(format!("sine=frequency=330:sample_rate=22050:duration={seconds}"));
    command.args(["-af", "volume='if(lt(mod(t,12),0.25)+gt(mod(t,12),10.5),0,1)':eval=frame", "-b:a", "48k"]);
    for (name, value) in tags {
        command.args(["-metadata", &format!("{name}={value}")]);
    }
    assert!(command.arg(path).status().unwrap().success());
}

impl Setup {
    fn work<T>(&self, hearing: Hearing, run: impl FnOnce(&Work) -> T) -> T {
        let open = self.service.state().current().unwrap();
        run(&Work {
            state: self.service.state(),
            open: &open,
            user: 0,
            dir: open.audio.root_dir(&self.root),
            root: self.root.clone(),
            ffmpeg: ffmpeg(),
            hearing,
            reporter: &Reporter::new(|_| {}),
            cancel: &AtomicBool::new(false),
        })
    }

    fn mp3s(&self, folder: &str) -> Vec<PathBuf> {
        let base = self.dir.path().join(folder);
        let file = |n: u32, title: &str| {
            let path = base.join(format!("Track {n}.mp3"));
            let track = n.to_string();
            sound_file(&path, 12, &[("album", "The Trip"), ("artist", "Ann Author"), ("title", title), ("track", &track)]);
            path
        };
        vec![file(10, "Home"), file(2, "Away"), file(1, "Arrival")]
    }

    fn detail(&self, id: AudiobookId) -> AudiobookDetail {
        self.service.state().current().unwrap().audio.detail(id).unwrap()
    }

    fn scan(&self) {
        let open = self.service.state().current().unwrap();
        let store: &AudioStore = &open.audio;
        scan(store, self.root.id, &LoftyReader, &AtomicBool::new(false), &|_| {}).unwrap();
    }

    fn folder(&self) -> PathBuf {
        self.dir.path().join("library/Audiobooks")
    }
}

fn done(result: Result<Imported, Stop>) -> Imported {
    match result {
        Ok(imported) => imported,
        Err(Stop::Failed(message)) => panic!("{message}"),
        Err(Stop::Cancelled) => panic!("cancelled"),
    }
}

fn failure(result: Result<Imported, Stop>) -> String {
    match result {
        Err(Stop::Failed(message)) => message,
        _ => panic!("this should fail"),
    }
}

fn marks(chapters: &[AudioChapter]) -> Vec<(&str, u64)> {
    chapters.iter().map(|chapter| (chapter.title.as_str(), chapter.start_ms)).collect()
}

fn close(chapters: &[AudioChapter], wanted: &[(&str, u64)]) {
    assert_eq!(chapters.len(), wanted.len(), "{chapters:?}");
    for (chapter, (title, ms)) in chapters.iter().zip(wanted) {
        assert_eq!(chapter.title, *title);
        assert!(chapter.start_ms.abs_diff(*ms) < 150, "{chapters:?}");
    }
}

#[test]
fn files_are_joined_by_the_numbers_in_their_names_or_their_track_numbers() {
    let named = |names: &[&str]| in_order(names.iter().map(PathBuf::from).collect());
    let list = |names: &[&str]| names.iter().map(PathBuf::from).collect::<Vec<_>>();
    assert_eq!(named(&["b 10.mp3", "b 2.mp3", "B 1.mp3"]), list(&["B 1.mp3", "b 2.mp3", "b 10.mp3"]));
    assert_eq!(
        named(&["CD2 - 01.mp3", "CD1 - 02.mp3", "CD1 - 01.mp3"]),
        list(&["CD1 - 01.mp3", "CD1 - 02.mp3", "CD2 - 01.mp3"])
    );
    let dir = tempfile::tempdir().unwrap();
    let file = |name: &str, track: &str| {
        let path = dir.path().join(name);
        sound_file(&path, 1, &[("track", track)]);
        path
    };
    let (two, one) = (file("Ankunft.mp3", "2"), file("Zug.mp3", "1"));
    assert_eq!(in_order(vec![two.clone(), one.clone()]), [one, two]);
}

#[test]
fn mp3_files_become_one_m4b_with_a_chapter_for_each_file() {
    let setup = setup();
    let files = setup.mp3s("in");
    let made = done(setup.work(deaf, |work| work.import(Upload::Tracks(files), None, None, None)));
    assert_eq!((made.title.as_str(), made.chapters, made.source), ("The Trip", 3, Source::Tracks));
    assert_eq!(made.problem.as_deref(), Some("no speech recognition"));
    let path = setup.folder().join("Ann Author/The Trip/The Trip.m4b");
    let wanted = [("Arrival", 0), ("Away", 12_000), ("Home", 24_000)];
    close(&embedded_chapters(&path), &wanted);
    let detail = setup.detail(made.audiobook_id);
    close(&detail.chapters, &wanted);
    assert_eq!(detail.row.authors, ["Ann Author"]);
    assert_eq!((detail.row.format.as_str(), detail.row.file_count), ("M4B", 1));
    assert!(detail.row.duration_ms.abs_diff(36_000) < 400, "{}", detail.row.duration_ms);
    let again = setup.mp3s("again");
    let twice = setup.work(deaf, |work| work.import(Upload::Tracks(again), None, None, None));
    assert!(failure(twice).contains("already an audiobook"));
}

#[test]
fn old_tags_at_the_end_of_an_mp3_are_used() {
    let setup = setup();
    let file = setup.mp3s("in").remove(0);
    let old = setup.dir.path().join("01.mp3");
    let mut command = Command::new("ffmpeg");
    command.args(["-loglevel", "error", "-i"]).arg(&file);
    command.args(["-c", "copy", "-metadata", "artist=Zoë Author", "-write_id3v2", "0", "-write_id3v1", "1"]);
    assert!(command.arg(&old).status().unwrap().success());
    let found = tags_of(&old, false).unwrap();
    assert_eq!((found.title.as_deref(), found.album.as_deref()), (Some("Home"), Some("The Trip")));
    assert_eq!(found.authors, ["Zoë Author"]);
}

#[test]
fn spoken_headings_become_chapters_when_there_is_no_ebook() {
    let setup = setup();
    let file = setup.dir.path().join("in/whole.mp3");
    sound_file(&file, 36, &[("title", "The Trip")]);
    let title = Some("A Trip".to_string());
    let authors = Some(vec!["Ann Author".to_string()]);
    let made = done(setup.work(three_chapters, |work| {
        work.import(Upload::Tracks(vec![file]), title, authors, None)
    }));
    assert_eq!((made.title.as_str(), made.chapters, made.source), ("A Trip", 3, Source::Speech));
    let detail = setup.detail(made.audiobook_id);
    close(&detail.chapters, &[("Chapter 1", 0), ("Chapter 2", 12_000), ("Chapter 3", 24_000)]);
}

#[test]
fn an_m4b_keeps_the_chapters_it_came_with() {
    let setup = setup();
    let file = setup.dir.path().join("in/Some Book.m4b");
    sound_file(&file, 8, &[("title", "Some Book"), ("artist", "Ann Author")]);
    let own = |title: &str, start_ms| AudioChapter {
        title: title.into(),
        start_ms,
        unsure: false,
    };
    save(&file, &[own("One", 0), own("Two", 3_000)]).unwrap();
    let made = done(setup.work(three_chapters, |work| {
        work.import(Upload::Whole(file.clone()), None, None, None)
    }));
    assert_eq!(made.source, Source::File);
    assert_eq!(marks(&setup.detail(made.audiobook_id).chapters), [("One", 0), ("Two", 3_000)]);
    assert!(!setup.folder().join(WORK_DIR).join("book.m4b").exists());
}

#[test]
fn an_mp3_audiobook_is_converted_in_place_and_keeps_its_id() {
    let setup = setup();
    let folder = setup.folder().join("Ann Author/The Trip");
    for file in setup.mp3s("in") {
        fs::create_dir_all(&folder).unwrap();
        let there = folder.join(file.file_name().unwrap());
        fs::rename(&file, &there).unwrap();
        shelfmark_audio::settle(&there).unwrap();
    }
    setup.scan();
    let open = setup.service.state().current().unwrap();
    let id = open.audio.list(0).unwrap()[0].id;
    let detail = setup.detail(id);
    assert_eq!((detail.row.format.as_str(), detail.row.file_count), ("MP3", 3));
    let made = done(setup.work(three_chapters, |work| work.convert(detail, false)));
    assert_eq!((made.audiobook_id, made.source), (id, Source::Speech));
    setup.scan();
    assert_eq!(open.audio.list(0).unwrap().len(), 1);
    let detail = setup.detail(id);
    assert_eq!((detail.row.format.as_str(), detail.row.file_count), ("M4B", 1));
    assert_eq!((detail.row.title.as_str(), detail.chapters.len()), ("The Trip", 3));
    assert!(folder.join("The Trip.m4b").exists());
    assert_eq!(fs::read_dir(folder.join(ORIGINALS)).unwrap().count(), 3);
}

#[test]
fn a_file_name_template_places_a_new_audiobook() {
    let mut setup = setup();
    let open = setup.service.state().current().unwrap();
    let template = Template::parse("{title}/{author} - {title}", NameKind::Audiobooks).unwrap();
    open.audio.set_template(Some(&template)).unwrap();
    let patch = RootPatch {
        rename: Some(true),
        ..Default::default()
    };
    setup.root = open.audio.update_root(setup.root.id, &patch).unwrap();
    let files = setup.mp3s("in");
    done(setup.work(deaf, |work| work.import(Upload::Tracks(files), None, None, None)));
    assert!(setup.folder().join("The Trip/Ann Author - The Trip.m4b").exists());
}

#[test]
fn edited_chapters_are_written_into_the_file_and_stay_after_a_scan() {
    let setup = setup();
    let files = setup.mp3s("in");
    let made = done(setup.work(deaf, |work| work.import(Upload::Tracks(files), None, None, None)));
    let (state, id) = (setup.service.state(), made.audiobook_id);
    let chapter = |title: &str, start_ms| AudioChapter {
        title: title.into(),
        start_ms,
        unsure: false,
    };
    let edited = vec![chapter("Start", 0), chapter("End", 9_000)];
    audio_set_chapters(state, id, edited.clone()).unwrap();
    setup.scan();
    assert_eq!(setup.detail(id).chapters, edited);
    let path = setup.folder().join("Ann Author/The Trip/The Trip.m4b");
    assert_eq!(embedded_chapters(&path), edited);
    for wrong in [
        Vec::new(),
        vec![chapter("Start", 0), chapter(" ", 5_000)],
        vec![chapter("Start", 0), chapter("End", 9_000), chapter("Back", 5_000)],
        vec![chapter("Start", 0), chapter("Beyond", 90_000)],
    ] {
        assert!(audio_set_chapters(state, id, wrong).is_err());
    }
    assert_eq!(setup.detail(id).chapters, edited);
}

#[test]
fn only_one_m4b_or_mp3_files_are_taken() {
    let sort = |names: &[&str]| sorted(names.iter().map(|name| name.to_string()).collect());
    assert!(matches!(sort(&["a.M4B"]), Ok(Upload::Whole(_))));
    assert!(matches!(sort(&["a.mp3", "b.MP3"]), Ok(Upload::Tracks(_))));
    for wrong in [&[][..], &["a.m4b", "b.m4b"], &["a.m4b", "b.mp3"], &["a.flac"]] {
        assert!(sort(wrong).is_err());
    }
}
