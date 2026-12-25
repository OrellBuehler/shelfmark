use std::fs::{self, File};
use std::io::Read;
use std::path::{Path, PathBuf};

use sha1::{Digest, Sha1};

use crate::container::Container;
use crate::error::{Error, Result};

const MAX_SIZE: u64 = 2 << 30;
const MAX_CONVERTED: u64 = 256 << 20;
const EXTENSIONS: &[&str] = &["mp3", "m4a", "aac", "ogg", "wav", "caf"];

fn extension(head: &[u8], path: &str) -> Option<&'static str> {
    let named = path.rsplit('.').next().unwrap_or_default().to_ascii_lowercase();
    match head {
        [b'O', b'g', b'g', b'S', ..] => Some("ogg"),
        [b'I', b'D', b'3', ..] => Some("mp3"),
        [b'R', b'I', b'F', b'F', ..] => Some("wav"),
        [b'c', b'a', b'f', b'f', ..] => Some("caf"),
        [_, _, _, _, b'f', b't', b'y', b'p', ..] => Some("m4a"),
        [0xff, second, ..] if second & 0xf6 == 0xf0 => Some("aac"),
        [0xff, second, ..] if second & 0xe0 == 0xe0 => Some("mp3"),
        _ => EXTENSIONS.iter().find(|known| **known == named).copied(),
    }
}

pub fn save(container: &Container, path: &str, folder: &Path, caf: bool) -> Result<PathBuf> {
    let name: String = Sha1::digest(path).iter().map(|byte| format!("{byte:02x}")).collect();
    let known = EXTENSIONS
        .iter()
        .map(|extension| folder.join(format!("{name}.{extension}")));
    if let Some(known) = known.into_iter().find(|path| path.is_file()) {
        return Ok(known);
    }
    fs::create_dir_all(folder)?;
    let part = folder.join(format!("{name}.part"));
    let saved = store(container, path, &part, caf).and_then(|extension| {
        let whole = part.with_extension(extension);
        fs::rename(&part, &whole)?;
        Ok(whole)
    });
    if saved.is_err() {
        let _ = fs::remove_file(&part);
    }
    saved
}

fn store(container: &Container, path: &str, to: &Path, caf: bool) -> Result<&'static str> {
    container.copy(path, &mut File::create(to)?, MAX_SIZE)?;
    let mut head = Vec::new();
    File::open(to)?.take(64).read_to_end(&mut head)?;
    let extension = extension(&head, path).ok_or_else(|| Error::NoSound(path.to_string()))?;
    let is_opus = extension == "ogg" && head.windows(8).any(|bytes| bytes == b"OpusHead");
    if !caf || !is_opus || fs::metadata(to)?.len() > MAX_CONVERTED {
        return Ok(extension);
    }
    let converted = convert(&fs::read(to)?).ok_or_else(|| Error::NoSound(path.to_string()))?;
    fs::write(to, converted)?;
    Ok("caf")
}

fn packets(ogg: &[u8]) -> (Vec<Vec<u8>>, u64) {
    let mut packets = vec![Vec::new()];
    let mut stream = None;
    let mut samples = 0;
    let mut rest = ogg;
    while let Some((header, after)) = rest.split_at_checked(27)
        && header.starts_with(b"OggS")
        && let Some((lengths, mut body)) = after.split_at_checked(header[26] as usize)
    {
        let is_own = *stream.get_or_insert(&header[14..18]) == &header[14..18];
        let position = u64::from_le_bytes(header[6..14].try_into().expect("eight bytes"));
        if is_own && position != u64::MAX {
            samples = position;
        }
        for length in lengths {
            let (piece, next) = body.split_at(body.len().min(*length as usize));
            body = next;
            if !is_own {
                continue;
            }
            if let Some(packet) = packets.last_mut() {
                packet.extend_from_slice(piece);
            }
            if *length < 255 {
                packets.push(Vec::new());
            }
        }
        rest = body;
    }
    packets.pop();
    (packets, samples)
}

fn frames(packet: &[u8]) -> u32 {
    let Some(first) = packet.first() else {
        return 0;
    };
    let kind = (first >> 3) as usize;
    let length = match kind {
        0..12 => [480, 960, 1920, 2880][kind & 3],
        12..16 => [480, 960][kind & 1],
        _ => [120, 240, 480, 960][kind & 3],
    };
    let count = match first & 3 {
        0 => 1,
        1 | 2 => 2,
        _ => packet.get(1).map_or(0, |count| count & 0x3f) as u32,
    };
    length * count
}

fn chunk(out: &mut Vec<u8>, name: &[u8; 4], content: &[u8]) {
    out.extend_from_slice(name);
    out.extend_from_slice(&(content.len() as u64).to_be_bytes());
    out.extend_from_slice(content);
}

fn count(out: &mut Vec<u8>, number: u32) {
    for shift in [28, 21, 14, 7] {
        if number >> shift > 0 {
            out.push(0x80 | (number >> shift & 0x7f) as u8);
        }
    }
    out.push((number & 0x7f) as u8);
}

fn convert(ogg: &[u8]) -> Option<Vec<u8>> {
    let (packets, samples) = packets(ogg);
    let head = packets.first().filter(|head| head.starts_with(b"OpusHead"))?;
    let channels = *head.get(9)? as u32;
    let skipped = u16::from_le_bytes([*head.get(10)?, *head.get(11)?]) as u64;
    let packets: Vec<&Vec<u8>> = packets.iter().skip(2).filter(|packet| frames(packet) > 0).collect();
    let length = frames(packets.first()?);
    let is_even = packets.iter().all(|packet| frames(packet) == length);
    let all: u64 = packets.iter().map(|packet| frames(packet) as u64).sum();
    let heard = samples.clamp(skipped.min(all), all) - skipped.min(all);

    let mut description = 48000f64.to_be_bytes().to_vec();
    description.extend_from_slice(b"opus");
    for value in [0, 0, if is_even { length } else { 0 }, channels, 0] {
        description.extend_from_slice(&value.to_be_bytes());
    }
    let mut table = (packets.len() as u64).to_be_bytes().to_vec();
    table.extend_from_slice(&heard.to_be_bytes());
    table.extend_from_slice(&(skipped as u32).to_be_bytes());
    table.extend_from_slice(&(all.saturating_sub(skipped + heard) as u32).to_be_bytes());
    let mut data = 0u32.to_be_bytes().to_vec();
    for packet in packets {
        count(&mut table, packet.len() as u32);
        if !is_even {
            count(&mut table, frames(packet));
        }
        data.extend_from_slice(packet);
    }
    let mut out = b"caff\0\x01\0\0".to_vec();
    chunk(&mut out, b"desc", &description);
    if let 1 | 2 = channels {
        let layout = (99 + channels) << 16 | channels;
        let layout: Vec<u8> = [layout, 0, 0].iter().flat_map(|value| value.to_be_bytes()).collect();
        chunk(&mut out, b"chan", &layout);
    }
    chunk(&mut out, b"pakt", &table);
    chunk(&mut out, b"data", &data);
    Some(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn page(serial: u32, position: u64, packets: &[&[u8]]) -> Vec<u8> {
        let mut lengths = Vec::new();
        for packet in packets {
            lengths.extend(std::iter::repeat_n(255, packet.len() / 255));
            lengths.push((packet.len() % 255) as u8);
        }
        let mut page = b"OggS\0\0".to_vec();
        page.extend_from_slice(&position.to_le_bytes());
        page.extend_from_slice(&serial.to_le_bytes());
        page.extend_from_slice(&[0; 8]);
        page.push(lengths.len() as u8);
        page.extend(lengths);
        page.extend(packets.concat());
        page
    }

    #[test]
    fn packs_opus_for_the_iphone() {
        let head = b"OpusHead\x01\x02\x38\x01\x80\xbb\0\0\0\0\0";
        let long = [&[0xfc][..], &[7; 299]].concat();
        let ogg = [
            page(1, 0, &[head]),
            page(1, 0, &[b"OpusTags"]),
            page(2, 9, &[b"other"]),
            page(1, 2000, &[&long, &[0xfc, 8, 9], &[0xfc]]),
        ]
        .concat();
        let caf = convert(&ogg).unwrap();
        let mut expected = b"caff\0\x01\0\0desc\0\0\0\0\0\0\0\x20\x40\xe7\x70\0\0\0\0\0opus".to_vec();
        for value in [0, 0, 960, 2, 0] {
            expected.extend_from_slice(&u32::to_be_bytes(value));
        }
        expected.extend_from_slice(b"chan\0\0\0\0\0\0\0\x0c\0\x65\0\x02\0\0\0\0\0\0\0\0");
        expected.extend_from_slice(b"pakt\0\0\0\0\0\0\0\x1c");
        expected.extend_from_slice(&3u64.to_be_bytes());
        expected.extend_from_slice(&(2000u64 - 312).to_be_bytes());
        expected.extend_from_slice(&312u32.to_be_bytes());
        expected.extend_from_slice(&880u32.to_be_bytes());
        expected.extend_from_slice(&[0x82, 0x2c, 3, 1]);
        expected.extend_from_slice(b"data\0\0\0\0\0\0\x01\x34\0\0\0\0");
        expected.extend_from_slice(&long);
        expected.extend_from_slice(&[0xfc, 8, 9, 0xfc]);
        assert_eq!(caf, expected);
    }

    #[test]
    fn knows_formats_by_their_first_bytes() {
        assert_eq!(extension(b"ID3\x04", "a.bin"), Some("mp3"));
        assert_eq!(extension(&[0xff, 0xfb, 0x90], "a"), Some("mp3"));
        assert_eq!(extension(&[0xff, 0xf1, 0x50], "a"), Some("aac"));
        assert_eq!(extension(b"\0\0\0\x20ftypM4A ", "a.mp3"), Some("m4a"));
        assert_eq!(extension(b"\0\0\0", "a.MP3"), Some("mp3"));
        assert_eq!(extension(b"<html>", "a.html"), None);
    }
}
