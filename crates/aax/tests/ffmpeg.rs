mod common;

use std::path::Path;
use std::process::Command;
use std::sync::atomic::AtomicBool;

use common::*;
use shelfmark_aax::decrypt;

fn ffmpeg(args: &[&str]) -> Option<Vec<u8>> {
    let out = Command::new("ffmpeg").args(args).output().ok()?;
    out.status.success().then_some(out.stdout)
}

fn hex(bytes: &[u8]) -> String {
    bytes.iter().map(|b| format!("{b:02x}")).collect()
}

fn adts_frames(bytes: &[u8]) -> Vec<Vec<u8>> {
    let mut frames = Vec::new();
    let mut pos = 0;
    while pos + 7 <= bytes.len() {
        let len = (usize::from(bytes[pos + 3] & 3) << 11)
            | usize::from(bytes[pos + 4]) << 3
            | usize::from(bytes[pos + 5] >> 5);
        let head = if bytes[pos + 1] & 1 == 1 { 7 } else { 9 };
        frames.push(bytes[pos + head..pos + len].to_vec());
        pos += len;
    }
    frames
}

fn decoded_md5(args: &[&str], input: &Path) -> String {
    let mut all = vec!["-v", "error"];
    all.extend_from_slice(args);
    all.extend_from_slice(&["-i", input.to_str().unwrap(), "-f", "md5", "-"]);
    let out = ffmpeg(&all).expect("ffmpeg could not decode the file");
    String::from_utf8(out).unwrap().trim().to_string()
}

#[test]
#[ignore]
fn the_decrypted_audio_decodes_like_ffmpegs_own_decryption() {
    if ffmpeg(&["-version"]).is_none() {
        eprintln!("ffmpeg is not installed, nothing to compare against");
        return;
    }
    let dir = tempfile::tempdir().unwrap();
    let cases = [
        (1u8, 7u8, 22050, "64k"),
        (2, 7, 22050, "96k"),
        (1, 4, 44100, "128k"),
        (2, 3, 48000, "192k"),
        (2, 11, 8000, "32k"),
        (6, 3, 48000, "256k"),
    ];
    for (channels, rate_index, rate, bitrate) in cases {
        let label = format!("{channels} channels at {rate} Hz, {bitrate}");
        let adts = dir.path().join("source.adts");
        let (rate_arg, channel_arg) = (rate.to_string(), channels.to_string());
        let made = ffmpeg(&[
            "-v",
            "error",
            "-y",
            "-f",
            "lavfi",
            "-i",
            "sine=f=330:d=5",
            "-f",
            "lavfi",
            "-i",
            "anoisesrc=d=5:c=pink:a=0.2",
            "-filter_complex",
            "amix=inputs=2:duration=first",
            "-ar",
            &rate_arg,
            "-ac",
            &channel_arg,
            "-c:a",
            "aac",
            "-profile:a",
            "aac_low",
            "-b:a",
            bitrate,
            "-f",
            "adts",
            adts.to_str().unwrap(),
        ]);
        assert!(made.is_some(), "{label}: ffmpeg could not encode");
        let frames = adts_frames(&std::fs::read(&adts).unwrap());
        assert!(frames.len() > 30, "{label}");
        let built = build(&Spec {
            frames: Some(frames),
            channels,
            rate_index,
            text_track: false,
            ..Spec::default()
        });
        let src = write_file(dir.path(), "book.aaxc", &built.bytes);
        let dest = dir.path().join("book.m4b");
        let cancel = AtomicBool::new(false);
        decrypt(&src, &dest, &KEY, &IV, &cancel, &|_, _| {}).expect(&label);
        let key = ["-audible_key", &hex(&KEY), "-audible_iv", &hex(&IV)];
        let reference = decoded_md5(&key, &src);
        let ours = decoded_md5(&[], &dest);
        assert!(reference.starts_with("MD5="), "{label}: {reference}");
        assert_eq!(ours, reference, "{label}");
        std::fs::remove_file(&dest).unwrap();
        std::fs::remove_file(&src).unwrap();
    }
}
