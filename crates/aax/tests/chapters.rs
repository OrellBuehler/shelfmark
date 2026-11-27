mod common;

use common::*;
use shelfmark_aax::{Chapter, Error, Tags, read_chapters, write_chapters, write_tags};

fn chapters() -> Vec<Chapter> {
    [
        ("Opening Credits", 0, 15_000),
        ("Part One: Beginnings", 15_000, 20_000),
        ("Chapter 1 \u{2014} \u{e9}", 35_000, 30_000),
        ("Chapter 2", 65_000, 40_000),
        ("End Credits", 105_000, 5_000),
    ]
    .iter()
    .map(|&(title, start_ms, length_ms)| Chapter {
        title: title.into(),
        start_ms,
        length_ms,
    })
    .collect()
}

fn assert_chapters(path: &std::path::Path, want: &[Chapter], duration_ms: u64) {
    let got = read_chapters(path).unwrap();
    assert_eq!(got.len(), want.len());
    for (g, w) in got.iter().zip(want) {
        assert_eq!(g.title, w.title);
        assert!(
            g.start_ms.abs_diff(w.start_ms) <= 1,
            "{} vs {}",
            g.start_ms,
            w.start_ms
        );
    }
    let end = got.last().map(|c| c.start_ms + c.length_ms).unwrap();
    assert!(end.abs_diff(duration_ms) <= 2, "{end} vs {duration_ms}");
    assert!(
        got.windows(2)
            .all(|w| w[0].start_ms + w[0].length_ms.min(w[1].start_ms) <= w[1].start_ms + 1)
    );
}

fn assert_intact(path: &std::path::Path, built: &Built) {
    let bytes = std::fs::read(path).unwrap();
    assert_eq!(samples(&bytes, b"soun"), built.plain);
    assert!(lofty_ms(path).abs_diff(built.duration_ms) <= 1);
}

fn long_spec() -> Spec {
    Spec {
        samples: 4500,
        ..Spec::default()
    }
}

#[test]
fn replaces_the_existing_chapter_track() {
    let (_dir, out, built) = decrypt_built(&long_spec());
    assert!(built.duration_ms > 100_000);
    write_chapters(&out, &chapters()).unwrap();
    assert_chapters(&out, &chapters(), built.duration_ms);
    assert_intact(&out, &built);
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(
        boxes(&bytes).iter().filter(|b| &b.name == b"mdat").count(),
        2
    );
    let text = track(moov_of(&bytes), b"text").unwrap();
    let ilst = path(text, &[b"udta", b"meta"])
        .and_then(|m| child(&m[4..], b"ilst"))
        .unwrap();
    assert_eq!(boxes(ilst).len(), chapters().len() * 2);
    let file = open(&out);
    assert_eq!(
        file.ilst()
            .unwrap()
            .get(&lofty::mp4::AtomIdent::Fourcc(*b"\xa9nam"))
            .unwrap()
            .data()
            .count(),
        1
    );
}

#[test]
fn rewriting_chapters_reuses_the_trailing_data() {
    let (_dir, out, built) = decrypt_built(&long_spec());
    write_chapters(&out, &chapters()).unwrap();
    let first = std::fs::metadata(&out).unwrap().len();
    let mut other = chapters();
    other[1].title = "Part Two: Beginnings".into();
    write_chapters(&out, &other).unwrap();
    assert_eq!(std::fs::metadata(&out).unwrap().len(), first);
    assert_chapters(&out, &other, built.duration_ms);
    write_chapters(&out, &other).unwrap();
    assert_eq!(std::fs::metadata(&out).unwrap().len(), first);
    assert_intact(&out, &built);
}

#[test]
fn creates_a_chapter_track_when_there_is_none() {
    let spec = Spec {
        text_track: false,
        ..long_spec()
    };
    let (_dir, out, built) = decrypt_built(&spec);
    assert!(read_chapters(&out).unwrap().is_empty());
    write_chapters(&out, &chapters()).unwrap();
    assert_chapters(&out, &chapters(), built.duration_ms);
    assert_intact(&out, &built);
    let bytes = std::fs::read(&out).unwrap();
    let moov = moov_of(&bytes);
    let audio = track(moov, b"soun").unwrap();
    let chap = path(audio, &[b"tref", b"chap"]).unwrap();
    let id = u32::from_be_bytes(chap[..4].try_into().unwrap());
    let text = track(moov, b"text").unwrap();
    let tkhd = child(text, b"tkhd").unwrap();
    assert_eq!(u32::from_be_bytes(tkhd[12..16].try_into().unwrap()), id);
    assert_eq!(id, 3);
    let file = open(&out);
    assert_eq!(
        file.ilst()
            .unwrap()
            .get(&lofty::mp4::AtomIdent::Fourcc(*b"\xa9nam"))
            .unwrap()
            .data()
            .count(),
        1
    );
}

#[test]
fn the_first_chapter_starts_at_zero_and_late_chapters_are_dropped() {
    let (_dir, out, built) = decrypt_built(&long_spec());
    let list = vec![
        Chapter {
            title: "One".into(),
            start_ms: 2_000,
            length_ms: 0,
        },
        Chapter {
            title: "Two".into(),
            start_ms: 50_000,
            length_ms: 0,
        },
        Chapter {
            title: "Beyond".into(),
            start_ms: built.duration_ms + 60_000,
            length_ms: 0,
        },
    ];
    write_chapters(&out, &list).unwrap();
    let got = read_chapters(&out).unwrap();
    assert_eq!(
        got.iter().map(|c| c.title.as_str()).collect::<Vec<_>>(),
        ["One", "Two"]
    );
    assert_eq!(got[0].start_ms, 0);
    assert!(got[1].start_ms.abs_diff(50_000) <= 1);
    assert!((got[1].start_ms + got[1].length_ms).abs_diff(built.duration_ms) <= 2);
}

#[test]
fn rejects_bad_chapter_lists() {
    let (_dir, out, _built) = decrypt_built(&long_spec());
    let before = std::fs::read(&out).unwrap();
    assert!(matches!(write_chapters(&out, &[]), Err(Error::Invalid(_))));
    let mut unsorted = chapters();
    unsorted.swap(1, 2);
    assert!(matches!(
        write_chapters(&out, &unsorted),
        Err(Error::Invalid(_))
    ));
    let huge = vec![Chapter {
        title: "x".repeat(70_000),
        start_ms: 0,
        length_ms: 1,
    }];
    assert!(matches!(
        write_chapters(&out, &huge),
        Err(Error::Invalid(_))
    ));
    assert_eq!(std::fs::read(&out).unwrap(), before);
}

#[test]
fn chapters_survive_a_tag_write_that_moves_the_audio() {
    let (_dir, out, built) = decrypt_built(&long_spec());
    write_chapters(&out, &chapters()).unwrap();
    let tags = Tags {
        title: "Dune".into(),
        cover: Some(jpeg(700_000)),
        ..Tags::default()
    };
    let before = std::fs::metadata(&out).unwrap().len();
    write_tags(&out, &tags).unwrap();
    assert!(std::fs::metadata(&out).unwrap().len() > before + 300_000);
    assert_chapters(&out, &chapters(), built.duration_ms);
    assert_intact(&out, &built);
    let mut other = chapters();
    other[0].title = "Renamed".into();
    write_chapters(&out, &other).unwrap();
    assert_chapters(&out, &other, built.duration_ms);
    assert_intact(&out, &built);
    let file = open(&out);
    assert_eq!(
        fourcc_text(file.ilst().unwrap(), b"\xa9nam").as_deref(),
        Some("Dune")
    );
}

#[test]
fn works_on_a_file_with_the_moov_at_the_end() {
    for wide in [false, true] {
        let spec = Spec {
            moov_first: false,
            wide,
            encrypted: false,
            brand: *b"M4B ",
            ..long_spec()
        };
        let built = build(&spec);
        let dir = tempfile::tempdir().unwrap();
        let path = write_file(dir.path(), "plain.m4b", &built.bytes);
        write_chapters(&path, &chapters()).unwrap();
        assert_chapters(&path, &chapters(), built.duration_ms);
        assert_intact(&path, &built);
        write_chapters(&path, &chapters()).unwrap();
        assert_chapters(&path, &chapters(), built.duration_ms);
        let names: Vec<[u8; 4]> = boxes(&std::fs::read(&path).unwrap())
            .iter()
            .map(|b| b.name)
            .collect();
        assert_eq!(names, [*b"ftyp", *b"mdat", *b"moov", *b"mdat"]);
    }
}

#[test]
fn removes_stale_nero_chapters() {
    let spec = Spec {
        chpl: true,
        ..long_spec()
    };
    let (_dir, out, built) = decrypt_built(&spec);
    let has_chpl = |path: &std::path::Path| {
        let bytes = std::fs::read(path).unwrap();
        path_of_udta(&bytes).windows(4).any(|w| w == b"chpl")
    };
    assert!(has_chpl(&out));
    write_chapters(&out, &chapters()).unwrap();
    assert!(!has_chpl(&out));
    assert_chapters(&out, &chapters(), built.duration_ms);
}

fn path_of_udta(bytes: &[u8]) -> Vec<u8> {
    child(moov_of(bytes), b"udta").unwrap().to_vec()
}
