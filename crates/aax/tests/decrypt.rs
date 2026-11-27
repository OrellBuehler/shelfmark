mod common;

use std::sync::atomic::{AtomicBool, AtomicU32, Ordering};

use common::*;
use shelfmark_aax::{Error, decrypt, read_chapters};

fn run(src: &std::path::Path, dest: &std::path::Path) -> shelfmark_aax::Result<()> {
    decrypt(src, dest, &KEY, &IV, &AtomicBool::new(false), &|_, _| {})
}

fn has(haystack: &[u8], needle: &[u8]) -> bool {
    haystack.windows(needle.len()).any(|w| w == needle)
}

fn check_chapters(path: &std::path::Path, built: &Built) {
    let chapters = read_chapters(path).unwrap();
    assert_eq!(chapters.len(), built.chapters.len());
    for (got, want) in chapters.iter().zip(&built.chapters) {
        assert_eq!(got.title, want.0);
        assert!(
            got.start_ms.abs_diff(want.1) <= 2,
            "{} {}",
            got.start_ms,
            want.1
        );
        assert!(got.length_ms.abs_diff(want.2) <= 2);
    }
}

#[test]
fn decrypts_every_layout() {
    for moov_first in [true, false] {
        for wide in [false, true] {
            for big_mdat in [false, true] {
                let spec = Spec {
                    moov_first,
                    wide,
                    big_mdat,
                    ..Spec::default()
                };
                let (_dir, out, built) = decrypt_built(&spec);
                let label = format!("moov_first={moov_first} wide={wide} big_mdat={big_mdat}");
                let bytes = std::fs::read(&out).unwrap();
                assert_eq!(samples(&bytes, b"soun"), built.plain, "{label}");
                assert_eq!(samples(&bytes, b"text"), built.text, "{label}");
                let names: Vec<[u8; 4]> = boxes(&bytes).iter().map(|b| b.name).collect();
                assert_eq!(names, [*b"ftyp", *b"moov", *b"free", *b"mdat"], "{label}");
                assert!(lofty_ms(&out).abs_diff(built.duration_ms) <= 1, "{label}");
                check_chapters(&out, &built);
            }
        }
    }
}

#[test]
fn rewrites_the_headers_like_aaxclean() {
    let (_dir, out, built) = decrypt_built(&Spec::default());
    let bytes = std::fs::read(&out).unwrap();
    let ftyp = boxes(&bytes)[0].end;
    assert_eq!(&bytes[8..12], b"isom");
    assert_eq!(&bytes[12..16], &0x200u32.to_be_bytes());
    assert_eq!(&bytes[16..ftyp], b"iso2mp41M4A M4B ");
    let stsd = path(
        track(moov_of(&bytes), b"soun").unwrap(),
        &[b"mdia", b"minf", b"stbl", b"stsd"],
    )
    .unwrap();
    assert!(has(stsd, b"mp4a"));
    assert!(!has(stsd, b"aavd"));
    assert!(!has(stsd, b"free"));
    assert!(has(stsd, &[5, 2, 0x13, 0x90]));
    let at = stsd
        .windows(5)
        .position(|w| w == [0x40, 0x15, 0, 0, 0])
        .unwrap();
    let total: usize = built.plain.iter().map(Vec::len).sum();
    let media = (built.plain.len() as u64 - 1) * 1024 + 512;
    let avg = (total as u64 * 8 * u64::from(SCALE) / media) as u32;
    assert_eq!(
        u32::from_be_bytes(stsd[at + 9..at + 13].try_into().unwrap()),
        avg
    );
    assert!(u32::from_be_bytes(stsd[at + 5..at + 9].try_into().unwrap()) >= avg);
    let ilst = read_ilst(&bytes);
    assert!(ilst.iter().any(|(n, _)| n == b"\xa9nam"));
}

#[test]
fn keeps_the_source_untouched() {
    let built = build(&Spec::default());
    let dir = tempfile::tempdir().unwrap();
    let src = write_file(dir.path(), "a.aaxc", &built.bytes);
    run(&src, &dir.path().join("a.m4b")).unwrap();
    assert_eq!(std::fs::read(&src).unwrap(), built.bytes);
}

#[test]
fn fixes_a_wrong_media_duration() {
    let spec = Spec {
        mdhd_duration: Some(1000),
        ..Spec::default()
    };
    let (_dir, out, built) = decrypt_built(&spec);
    assert!(lofty_ms(&out).abs_diff(built.duration_ms) <= 1);
}

#[test]
fn reports_progress() {
    let built = build(&Spec {
        samples: 3000,
        ..Spec::default()
    });
    let dir = tempfile::tempdir().unwrap();
    let src = write_file(dir.path(), "a.aaxc", &built.bytes);
    let calls = std::sync::Mutex::new(Vec::new());
    decrypt(
        &src,
        &dir.path().join("a.m4b"),
        &KEY,
        &IV,
        &AtomicBool::new(false),
        &|done, total| calls.lock().unwrap().push((done, total)),
    )
    .unwrap();
    let calls = calls.into_inner().unwrap();
    assert!(calls.len() >= 3);
    assert!(calls.windows(2).all(|w| w[0].0 <= w[1].0));
    let last = calls.last().unwrap();
    assert_eq!(last.0, last.1);
}

#[test]
fn cancel_before_start_leaves_nothing() {
    let built = build(&Spec::default());
    let dir = tempfile::tempdir().unwrap();
    let src = write_file(dir.path(), "a.aaxc", &built.bytes);
    let dest = dir.path().join("a.m4b");
    let err = decrypt(&src, &dest, &KEY, &IV, &AtomicBool::new(true), &|_, _| {}).unwrap_err();
    assert!(matches!(err, Error::Cancelled));
    assert!(!dest.exists());
}

#[test]
fn cancel_midway_removes_the_partial_file() {
    let built = build(&Spec {
        samples: 3000,
        ..Spec::default()
    });
    let dir = tempfile::tempdir().unwrap();
    let src = write_file(dir.path(), "a.aaxc", &built.bytes);
    let dest = dir.path().join("a.m4b");
    let cancel = AtomicBool::new(false);
    let calls = AtomicU32::new(0);
    let err = decrypt(&src, &dest, &KEY, &IV, &cancel, &|_, _| {
        calls.fetch_add(1, Ordering::SeqCst);
        cancel.store(true, Ordering::SeqCst);
    })
    .unwrap_err();
    assert!(matches!(err, Error::Cancelled));
    assert_eq!(calls.load(Ordering::SeqCst), 1);
    assert!(!dest.exists());
}

#[test]
fn a_wrong_key_or_iv_is_detected() {
    let built = build(&Spec::default());
    let dir = tempfile::tempdir().unwrap();
    let src = write_file(dir.path(), "a.aaxc", &built.bytes);
    let dest = dir.path().join("a.m4b");
    let mut key = KEY;
    key[3] ^= 1;
    let err = decrypt(&src, &dest, &key, &IV, &AtomicBool::new(false), &|_, _| {}).unwrap_err();
    assert!(matches!(err, Error::WrongKey));
    assert!(!dest.exists());
    let mut iv = IV;
    iv[0] ^= 0x80;
    let err = decrypt(&src, &dest, &KEY, &iv, &AtomicBool::new(false), &|_, _| {}).unwrap_err();
    assert!(matches!(err, Error::WrongKey));
    assert!(!dest.exists());
}

#[test]
fn rejects_other_files_without_touching_dest() {
    let dir = tempfile::tempdir().unwrap();
    let dest = dir.path().join("out.m4b");
    std::fs::write(&dest, b"keep").unwrap();
    let plain = build(&Spec {
        encrypted: false,
        brand: *b"M4B ",
        ..Spec::default()
    });
    let src = write_file(dir.path(), "plain.m4b", &plain.bytes);
    assert!(matches!(run(&src, &dest), Err(Error::NotAaxc(_))));
    let old = build(&Spec {
        brand: *b"aax ",
        adrm: true,
        ..Spec::default()
    });
    let src = write_file(dir.path(), "old.aax", &old.bytes);
    assert!(matches!(run(&src, &dest), Err(Error::OldAax)));
    let hidden = build(&Spec {
        adrm: true,
        ..Spec::default()
    });
    let src = write_file(dir.path(), "hidden.aaxc", &hidden.bytes);
    assert!(matches!(run(&src, &dest), Err(Error::OldAax)));
    let src = write_file(dir.path(), "text.txt", b"this is not an mp4 file at all");
    assert!(matches!(run(&src, &dest), Err(Error::NotAaxc(_))));
    let src = write_file(dir.path(), "empty.aaxc", b"");
    assert!(matches!(run(&src, &dest), Err(Error::NotAaxc(_))));
    let good = build(&Spec::default());
    let cut = &good.bytes[..good.bytes.len() / 2];
    let src = write_file(dir.path(), "cut.aaxc", cut);
    assert!(matches!(run(&src, &dest), Err(Error::Corrupt(_))));
    assert!(matches!(
        run(&dir.path().join("missing.aaxc"), &dest),
        Err(Error::Io(_))
    ));
    assert_eq!(std::fs::read(&dest).unwrap(), b"keep");
}

#[test]
fn refuses_to_overwrite_the_source() {
    let built = build(&Spec::default());
    let dir = tempfile::tempdir().unwrap();
    let src = write_file(dir.path(), "a.aaxc", &built.bytes);
    assert!(matches!(run(&src, &src), Err(Error::Invalid(_))));
    assert_eq!(std::fs::read(&src).unwrap(), built.bytes);
}

#[test]
fn removes_a_partial_file_when_the_audio_is_corrupt() {
    let mut built = build(&Spec::default());
    let at = built.bytes.len() - 5;
    built.bytes.truncate(at);
    let dir = tempfile::tempdir().unwrap();
    let src = write_file(dir.path(), "a.aaxc", &built.bytes);
    let dest = dir.path().join("a.m4b");
    assert!(run(&src, &dest).is_err());
    assert!(!dest.exists());
}

#[test]
fn chapter_names_do_not_leak_into_the_file_tags() {
    let (_dir, out, _built) = decrypt_built(&Spec::default());
    let file = open(&out);
    let ilst = file.ilst().unwrap();
    assert_eq!(
        fourcc_text(ilst, b"\xa9nam").as_deref(),
        Some("Broken Angels (Unabridged)")
    );
    assert_eq!(
        fourcc_text(ilst, b"\xa9cmt").as_deref(),
        Some("Original description")
    );
    assert_eq!(
        ilst.get(&lofty::mp4::AtomIdent::Fourcc(*b"\xa9nam"))
            .unwrap()
            .data()
            .count(),
        1
    );
}
