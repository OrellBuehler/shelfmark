use crate::error::{Error, Result};
use crate::mp4::{Node, be16, be32, need, parse};
use crate::tables;

const ENTRY_HEAD: usize = 28;
const GA_TYPES: [u32; 12] = [1, 2, 3, 4, 6, 7, 17, 19, 20, 21, 22, 23];

pub struct Bitrates {
    pub max: u32,
    pub avg: u32,
}

struct Esds {
    max_at: usize,
    asc_at: usize,
    asc_len: usize,
}

fn descriptor(buf: &[u8], pos: usize) -> Option<(u8, usize, usize)> {
    let tag = *buf.get(pos)?;
    let mut at = pos + 1;
    let mut len = 0usize;
    for _ in 0..4 {
        let b = *buf.get(at)?;
        at += 1;
        len = len << 7 | usize::from(b & 0x7f);
        if b & 0x80 == 0 {
            break;
        }
    }
    (at + len <= buf.len()).then_some((tag, at, len))
}

fn locate(esds: &[u8]) -> Option<Esds> {
    let (tag, es, es_len) = descriptor(esds, 4)?;
    if tag != 3 {
        return None;
    }
    let flags = *esds.get(es + 2)?;
    let mut at = es + 3;
    if flags & 0x80 != 0 {
        at += 2;
    }
    if flags & 0x40 != 0 {
        at += 1 + usize::from(*esds.get(at)?);
    }
    if flags & 0x20 != 0 {
        at += 2;
    }
    while at < es + es_len {
        let (tag, start, len) = descriptor(esds, at)?;
        if tag == 4 && len >= 13 {
            let (tag, asc_at, asc_len) = descriptor(esds, start + 13)?;
            return (tag == 5).then_some(Esds {
                max_at: start + 5,
                asc_at,
                asc_len,
            });
        }
        at = start + len;
    }
    None
}

fn read_bits(buf: &[u8], pos: &mut usize, n: usize) -> Option<u32> {
    let mut v = 0u32;
    for _ in 0..n {
        let byte = *buf.get(*pos / 8)?;
        v = v << 1 | u32::from(byte >> (7 - *pos % 8) & 1);
        *pos += 1;
    }
    Some(v)
}

fn audio_object_type(asc: &[u8]) -> Option<u32> {
    let mut pos = 0;
    let aot = read_bits(asc, &mut pos, 5)?;
    if aot == 31 {
        return Some(32 + read_bits(asc, &mut pos, 6)?);
    }
    Some(aot)
}

fn clear_depends_on_core_coder(asc: &mut [u8]) {
    let Some(aot) = audio_object_type(asc) else {
        return;
    };
    if !GA_TYPES.contains(&aot) {
        return;
    }
    let mut pos = 5;
    let Some(rate) = read_bits(asc, &mut pos, 4) else {
        return;
    };
    if rate == 15 {
        pos += 24;
    }
    pos += 4 + 1;
    if pos / 8 < asc.len() {
        asc[pos / 8] &= !(0x80 >> (pos % 8));
    }
}

fn patch_esds(esds: &mut Node, bitrates: Option<&Bitrates>) -> Option<u32> {
    let at = locate(&esds.data)?;
    let aot = audio_object_type(&esds.data[at.asc_at..at.asc_at + at.asc_len]);
    clear_depends_on_core_coder(&mut esds.data[at.asc_at..at.asc_at + at.asc_len]);
    if let Some(b) = bitrates {
        esds.data[at.max_at..at.max_at + 4].copy_from_slice(&b.max.to_be_bytes());
        esds.data[at.max_at + 4..at.max_at + 8].copy_from_slice(&b.avg.to_be_bytes());
    }
    aot
}

pub fn rewrite_stsd(stsd: &mut Node, bitrates: Option<&Bitrates>) -> Result<Option<u32>> {
    need(&stsd.data, 8, "sample description is truncated")?;
    let count = be32(&stsd.data[4..]) as usize;
    let mut entries = parse(&stsd.data[8..])?;
    if entries.len() != count {
        return Err(Error::Corrupt("sample description count is wrong".into()));
    }
    let mut aot = None;
    let mut found = false;
    for entry in &mut entries {
        if &entry.name != b"aavd" {
            continue;
        }
        need(&entry.data, ENTRY_HEAD, "audio sample entry is truncated")?;
        if be16(&entry.data[8..]) != 0 {
            return Err(Error::Unsupported("audio sample entry version".into()));
        }
        let mut kids = parse(&entry.data[ENTRY_HEAD..])?;
        if kids.iter().any(|k| &k.name == b"adrm") {
            return Err(Error::OldAax);
        }
        kids.retain(|k| &k.name != b"free" && &k.name != b"skip");
        if let Some(esds) = kids.iter_mut().find(|k| &k.name == b"esds") {
            aot = patch_esds(esds, bitrates);
        }
        *entry = Node::boxed(b"mp4a", entry.data[..ENTRY_HEAD].to_vec(), kids);
        found = true;
    }
    if !found {
        return Err(Error::NotAaxc("the audio track is not encrypted".into()));
    }
    stsd.data.truncate(8);
    for entry in &entries {
        entry.write(&mut stsd.data);
    }
    Ok(aot)
}

fn deltas(runs: &[(u32, u32)]) -> impl Iterator<Item = u64> + '_ {
    runs.iter()
        .flat_map(|&(n, d)| std::iter::repeat_n(u64::from(d), n as usize))
}

pub fn bitrates(sizes: &[u32], runs: &[(u32, u32)], timescale: u32) -> Option<Bitrates> {
    let media = tables::total_duration(runs);
    let samples: u64 = runs.iter().map(|&(n, _)| u64::from(n)).sum();
    if media == 0 || samples != sizes.len() as u64 {
        return None;
    }
    let scale = f64::from(timescale);
    let bytes: u64 = sizes.iter().map(|&s| u64::from(s)).sum();
    let avg = bytes as f64 * 8.0 * scale / media as f64;
    let mut lag = deltas(runs);
    let (mut begin, mut span, mut window, mut max) = (0, 0u64, 0u64, 0f64);
    for (i, delta) in deltas(runs).enumerate() {
        while span as f64 > scale {
            max = max.max(window as f64 * 8.0 * scale / span as f64);
            window -= u64::from(sizes[begin]);
            span -= lag.next()?;
            begin += 1;
        }
        window += u64::from(sizes[i]);
        span += delta;
    }
    Some(Bitrates {
        max: max.round() as u32,
        avg: avg as u32,
    })
}

pub fn fix_durations(moov: &mut Node, audio: usize, media: u64) -> Result<()> {
    let media_scale = tables::timescale(tables::media_header(&moov.kids[audio])?)?;
    if tables::duration(tables::media_header(&moov.kids[audio])?)? == media || media_scale == 0 {
        return Ok(());
    }
    let movie_scale = match moov.child(b"mvhd") {
        Some(mvhd) => tables::timescale(mvhd)?,
        None => return Ok(()),
    };
    let trak = &mut moov.kids[audio];
    if let Some(mdhd) = trak.find_mut(&[b"mdia", b"mdhd"]) {
        tables::set_duration(mdhd, media)?;
    }
    if trak.child(b"edts").is_some() {
        return Ok(());
    }
    let movie = (u128::from(media) * u128::from(movie_scale) / u128::from(media_scale)) as u64;
    if let Some(tkhd) = trak.child_mut(b"tkhd") {
        tables::set_track_duration(tkhd, movie)?;
    }
    if let Some(mvhd) = moov.child_mut(b"mvhd") {
        tables::set_duration(mvhd, movie)?;
    }
    Ok(())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn esds(asc: &[u8]) -> Node {
        let mut dsi = vec![5, asc.len() as u8];
        dsi.extend_from_slice(asc);
        let mut dcd = vec![0x40, 0x15, 0, 0, 0];
        dcd.extend_from_slice(&1000u32.to_be_bytes());
        dcd.extend_from_slice(&900u32.to_be_bytes());
        dcd.extend_from_slice(&dsi);
        let mut es = vec![0, 1, 0];
        es.push(4);
        es.push(dcd.len() as u8);
        es.extend_from_slice(&dcd);
        let mut data = vec![0u8; 4];
        data.push(3);
        data.push(es.len() as u8);
        data.extend_from_slice(&es);
        Node::leaf(b"esds", data)
    }

    #[test]
    fn core_coder_flag_is_cleared() {
        let mut node = esds(&[0x13, 0x92]);
        let aot = patch_esds(&mut node, None);
        assert_eq!(aot, Some(2));
        let at = locate(&node.data).unwrap();
        assert_eq!(&node.data[at.asc_at..at.asc_at + 2], [0x13, 0x90]);
    }

    #[test]
    fn bitrates_are_written() {
        let mut node = esds(&[0x13, 0x90]);
        let rates = Bitrates { max: 70, avg: 64 };
        patch_esds(&mut node, Some(&rates));
        let at = locate(&node.data).unwrap();
        assert_eq!(be32(&node.data[at.max_at..]), 70);
        assert_eq!(be32(&node.data[at.max_at + 4..]), 64);
    }

    #[test]
    fn usac_config_is_left_alone() {
        let mut asc = [0xf9, 0x42, 0xc0, 0x00, 0x00];
        let before = asc;
        assert_eq!(audio_object_type(&asc), Some(42));
        clear_depends_on_core_coder(&mut asc);
        assert_eq!(asc, before);
    }

    #[test]
    fn bitrate_math() {
        let sizes = vec![100u32; 40];
        let b = bitrates(&sizes, &[(40, 1000)], 10_000).unwrap();
        assert_eq!(b.avg, 8000);
        assert_eq!(b.max, 8000);
    }
}
