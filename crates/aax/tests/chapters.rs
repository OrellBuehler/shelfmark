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

#[test]
fn reads_nero_chapters_when_there_is_no_chapter_track() {
    let spec = Spec {
        chpl: true,
        text_track: false,
        ..long_spec()
    };
    let (_dir, out, built) = decrypt_built(&spec);
    let got = read_chapters(&out).unwrap();
    assert_eq!(got.len(), 1);
    assert_eq!((got[0].title.as_str(), got[0].start_ms), ("Stale", 0));
    assert!(got[0].length_ms.abs_diff(built.duration_ms) <= 2);
}

fn path_of_udta(bytes: &[u8]) -> Vec<u8> {
    child(moov_of(bytes), b"udta").unwrap().to_vec()
}

fn be32(bytes: &[u8]) -> u32 {
    u32::from_be_bytes(bytes[..4].try_into().unwrap())
}

fn plain_spec() -> Spec {
    Spec {
        moov_first: false,
        encrypted: false,
        brand: *b"M4B ",
        ..long_spec()
    }
}

fn track_id(trak: &[u8]) -> u32 {
    let tkhd = child(trak, b"tkhd").unwrap();
    be32(&tkhd[if tkhd[0] == 1 { 20 } else { 12 }..])
}

fn next_track_id(moov: &[u8]) -> u32 {
    let mvhd = child(moov, b"mvhd").unwrap();
    be32(&mvhd[mvhd.len() - 4..])
}

#[test]
fn forty_chapters_of_a_55_hour_book_are_all_kept() {
    let spec = Spec {
        delta: Some(22_000_000),
        ..Spec::default()
    };
    let (_dir, out, built) = decrypt_built(&spec);
    assert!(built.duration_ms > 55 * 3600 * 1000);
    let list: Vec<Chapter> = (0..40)
        .map(|i| Chapter {
            title: format!("Chapter {i}"),
            start_ms: i * 4_900_000,
            length_ms: 4_900_000,
        })
        .collect();
    write_chapters(&out, &list).unwrap();
    assert_chapters(&out, &list, built.duration_ms);
    let bytes = std::fs::read(&out).unwrap();
    assert_eq!(samples(&bytes, b"soun"), built.plain);
    let text = track(moov_of(&bytes), b"text").unwrap();
    let mdhd = path(text, &[b"mdia", b"mdhd"]).unwrap();
    assert_eq!(mdhd[0], 1);
    assert!(lofty_ms(&out).abs_diff(built.duration_ms) <= 1);
}

#[test]
fn version_1_headers_work_with_chapters_and_tags() {
    let spec = Spec {
        v1: true,
        ..long_spec()
    };
    let (_dir, out, built) = decrypt_built(&spec);
    write_chapters(&out, &chapters()).unwrap();
    assert_chapters(&out, &chapters(), built.duration_ms);
    write_tags(
        &out,
        &Tags {
            title: "Dune".into(),
            ..Tags::default()
        },
    )
    .unwrap();
    assert_chapters(&out, &chapters(), built.duration_ms);
    assert_intact(&out, &built);
}

#[test]
fn a_chapter_track_without_a_reference_is_linked() {
    let spec = Spec {
        tref: false,
        ..long_spec()
    };
    let (_dir, out, built) = decrypt_built(&spec);
    assert!(path_of_tref(&std::fs::read(&out).unwrap()).is_none());
    write_chapters(&out, &chapters()).unwrap();
    assert_chapters(&out, &chapters(), built.duration_ms);
    assert_intact(&out, &built);
    let bytes = std::fs::read(&out).unwrap();
    let moov = moov_of(&bytes);
    let chap = path_of_tref(&bytes).unwrap();
    assert_eq!(be32(&chap), track_id(track(moov, b"text").unwrap()));
    assert_eq!(boxes(moov).iter().filter(|b| &b.name == b"trak").count(), 2);
}

fn path_of_tref(bytes: &[u8]) -> Option<Vec<u8>> {
    let audio = track(moov_of(bytes), b"soun")?;
    path(audio, &[b"tref", b"chap"]).map(<[u8]>::to_vec)
}

#[test]
fn a_chapter_reference_to_the_wrong_track_is_repaired() {
    for wrong in [1u32, 9] {
        let built = build(&plain_spec());
        let mut bytes = built.bytes.clone();
        let chap = locate(&bytes, &[b"moov", b"trak", b"tref", b"chap"]).unwrap();
        bytes[chap.data..chap.data + 4].copy_from_slice(&wrong.to_be_bytes());
        let dir = tempfile::tempdir().unwrap();
        let path = write_file(dir.path(), "plain.m4b", &bytes);
        write_chapters(&path, &chapters()).unwrap();
        assert_chapters(&path, &chapters(), built.duration_ms);
        assert_intact(&path, &built);
        let bytes = std::fs::read(&path).unwrap();
        let chap = path_of_tref(&bytes).unwrap();
        assert_eq!(be32(&chap), 2, "wrong id {wrong}");
    }
}

#[test]
fn a_stale_next_track_id_does_not_duplicate_a_track_id() {
    for next in [0, 1, 2, 3, 7, u32::MAX] {
        let spec = Spec {
            text_track: false,
            next_track_id: next,
            ..plain_spec()
        };
        let built = build(&spec);
        let dir = tempfile::tempdir().unwrap();
        let path = write_file(dir.path(), "plain.m4b", &built.bytes);
        write_chapters(&path, &chapters()).unwrap();
        let bytes = std::fs::read(&path).unwrap();
        let moov = moov_of(&bytes);
        let audio = track_id(track(moov, b"soun").unwrap());
        let text = track_id(track(moov, b"text").unwrap());
        let want = match next {
            0..=2 => 2,
            n if n == u32::MAX => 2,
            n => n,
        };
        assert_eq!((audio, text), (1, want), "next_track_ID {next}");
        let after = next_track_id(moov);
        assert_eq!(after, text + 1, "next_track_ID {next}");
        assert_eq!(be32(&path_of_tref(&bytes).unwrap()), text);
        assert_chapters(&path, &chapters(), built.duration_ms);
    }
}

fn patch_text_stts(bytes: &mut [u8], deltas: [i32; 4]) {
    let text = locate_track(bytes, b"text").unwrap();
    let stts = locate_from(
        bytes,
        text.data,
        text.end,
        &[b"mdia", b"minf", b"stbl", b"stts"],
    )
    .unwrap();
    for (i, delta) in deltas.iter().enumerate() {
        let at = stts.data + 8 + i * 8 + 4;
        bytes[at..at + 4].copy_from_slice(&delta.to_be_bytes());
    }
}

fn text_ticks(built: &Built) -> [i32; 4] {
    let mut out = [0; 4];
    for (i, c) in built.chapters.iter().enumerate() {
        out[i] = (c.2 * u64::from(SCALE) / 1000) as i32;
    }
    out
}

#[test]
fn negative_chapter_durations_carry_into_the_next_chapter() {
    let k = 3000;
    for negative in [0usize, 1] {
        let built = build(&plain_spec());
        let mut bytes = built.bytes.clone();
        let mut ticks = text_ticks(&built);
        let real = ticks;
        ticks[negative] = -k;
        ticks[negative + 1] += k;
        patch_text_stts(&mut bytes, ticks);
        let dir = tempfile::tempdir().unwrap();
        let path = write_file(dir.path(), "plain.m4b", &bytes);
        let got = read_chapters(&path).unwrap();
        assert_eq!(got.len(), 4);
        let ms = |t: i32| (i64::from(t) * 1000 / i64::from(SCALE)) as u64;
        let mut lengths = real.map(ms);
        lengths[negative] = 0;
        let mut start = 0;
        for (i, chapter) in got.iter().enumerate() {
            assert!(
                chapter.start_ms.abs_diff(start) <= 2,
                "{negative}: {i} {chapter:?}"
            );
            assert!(
                chapter.length_ms.abs_diff(lengths[i]) <= 2,
                "{negative}: {i} {chapter:?} {lengths:?}"
            );
            start += lengths[i];
        }
        assert!(got.iter().all(|c| c.length_ms < 3_600_000));
    }
}

#[test]
fn chapter_samples_outside_the_file_are_corrupt_not_io() {
    let built = build(&plain_spec());
    let mut bytes = built.bytes.clone();
    let text = locate_track(&bytes, b"text").unwrap();
    let stco = locate_from(
        &bytes,
        text.data,
        text.end,
        &[b"mdia", b"minf", b"stbl", b"stco"],
    )
    .unwrap();
    let past = (bytes.len() as u32 + 1000).to_be_bytes();
    bytes[stco.data + 8..stco.data + 12].copy_from_slice(&past);
    let dir = tempfile::tempdir().unwrap();
    let path = write_file(dir.path(), "plain.m4b", &bytes);
    assert!(matches!(read_chapters(&path), Err(Error::Corrupt(_))));
}

#[test]
fn an_absurd_chapter_count_is_refused_quickly() {
    let built = build(&plain_spec());
    let mut bytes = built.bytes.clone();
    let text = locate_track(&bytes, b"text").unwrap();
    let stbl = |name: &'static [u8; 4]| {
        locate_from(
            &bytes,
            text.data,
            text.end,
            &[b"mdia", b"minf", b"stbl", name],
        )
        .unwrap()
    };
    let (stsz, stsc) = (stbl(b"stsz"), stbl(b"stsc"));
    bytes[stsz.data + 4..stsz.data + 8].copy_from_slice(&4u32.to_be_bytes());
    bytes[stsz.data + 8..stsz.data + 12].copy_from_slice(&40_000_000u32.to_be_bytes());
    bytes[stsc.data + 12..stsc.data + 16].copy_from_slice(&10_000_000u32.to_be_bytes());
    let dir = tempfile::tempdir().unwrap();
    let path = write_file(dir.path(), "plain.m4b", &bytes);
    let started = std::time::Instant::now();
    assert!(matches!(
        read_chapters(&path),
        Err(Error::Corrupt(_) | Error::Unsupported(_))
    ));
    assert!(started.elapsed() < std::time::Duration::from_secs(5));
}

#[test]
fn bytes_after_the_last_box_do_not_break_updates() {
    for moov_first in [true, false] {
        let spec = Spec {
            moov_first,
            ..plain_spec()
        };
        let built = build(&spec);
        let mut bytes = built.bytes.clone();
        bytes.extend_from_slice(&[0x11; 5]);
        let dir = tempfile::tempdir().unwrap();
        let path = write_file(dir.path(), "plain.m4b", &bytes);
        write_chapters(&path, &chapters()).unwrap();
        assert_chapters(&path, &chapters(), built.duration_ms);
        write_tags(
            &path,
            &Tags {
                title: "Dune".into(),
                cover: Some(jpeg(300_000)),
                ..Tags::default()
            },
        )
        .unwrap();
        write_chapters(&path, &chapters()).unwrap();
        assert_chapters(&path, &chapters(), built.duration_ms);
        assert_intact(&path, &built);
    }
}
