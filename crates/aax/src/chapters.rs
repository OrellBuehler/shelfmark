use std::fs::File;
use std::path::Path;

use crate::error::{Error, Result};
use crate::mp4::{Node, be16, be32, corrupt, need, read_at, scan};
use crate::tables::{self, Table};
use crate::tags::text_item;
use crate::update::{Tail, update};

const ENCD: [u8; 12] = [0, 0, 0, 12, b'e', b'n', b'c', b'd', 0, 0, 1, 0];
const UNDETERMINED: [u8; 2] = [0x55, 0xc4];
const MAX_CHAPTERS: usize = 100_000;

const TEXT_TRACK: &str = concat!(
    "000002117472616b0000005c746b68640000100100000000000000000000000000000000000000000000000000000000",
    "0000000001000000000100000000000000000000000000000001000000000000000000000000000040000000000000a0",
    "000000a0000001706d646961000000206d64686400000000000000000000000000000000000000003533000000000039",
    "68646c72000000006d686c72746578746170706c0000000000000000184170706c652054657874204d65646961204861",
    "6e646c65720000010f6d696e660000004c676d686400000018676d696e00000000004080008000800000000000000000",
    "2c746578740001000000000000000000000000000000010000000000000000000000000000400000000000002464696e",
    "660000001c6472656600000000000000010000000c616c697300000001000000977374626c0000004b73747364000000",
    "00000000010000003b7465787400000000000000010000000100000001ffffffffffff00000000000000000000000000",
    "000000000000000000000000000000000000001073747473000000000000000000000010737473630000000000000000",
    "000000107374636f0000000000000000000000147374737a0000000000000000000000000000003d7564746100000035",
    "6d657461000000000000002168646c7200000000000000006d6469726170706c00000000000000000000000008696c73",
    "74"
);

#[derive(Clone, Debug, PartialEq)]
pub struct Chapter {
    pub title: String,
    pub start_ms: u64,
    pub length_ms: u64,
}

pub fn write_chapters(path: &Path, chapters: &[Chapter]) -> Result<()> {
    if chapters.is_empty() {
        return Err(Error::Invalid("there are no chapters to write".into()));
    }
    if chapters
        .iter()
        .any(|c| c.title.len() > usize::from(u16::MAX))
    {
        return Err(Error::Invalid("a chapter title is too long".into()));
    }
    if chapters.windows(2).any(|w| w[0].start_ms > w[1].start_ms) {
        return Err(Error::Invalid("chapters must be sorted by start".into()));
    }
    update(path, |moov| build(moov, chapters).map(Some))
}

pub fn read_chapters(path: &Path) -> Result<Vec<Chapter>> {
    let mut file = File::open(path)?;
    let len = file.metadata()?.len();
    let tops = scan(&mut file, len)?;
    let top = tops
        .iter()
        .find(|t| &t.name == b"moov")
        .ok_or_else(|| corrupt("the file has no moov box"))?;
    let payload = read_at(&mut file, top.data_start(), top.size - top.header)?;
    let moov = Node::from_payload(*b"moov", &payload)?;
    let Some(audio) = tables::find_track(&moov, b"soun") else {
        return Ok(nero_chapters(&moov, None));
    };
    let Some(text) = chapter_track(&moov, audio) else {
        return Ok(nero_chapters(&moov, Some(audio)));
    };
    let trak = &moov.kids[text];
    let table = Table::read(trak)?;
    if table.sizes.len() > MAX_CHAPTERS {
        return Err(Error::Unsupported("too many chapters".into()));
    }
    let scale = u64::from(tables::timescale(tables::media_header(trak)?)?).max(1);
    let stts = tables::durations(tables::stbl(trak)?)?;
    let mut deltas = stts
        .iter()
        .flat_map(|&(n, d)| std::iter::repeat_n(i64::from(d as i32), n as usize));
    let ms = |ticks: u64| (u128::from(ticks) * 1000 + u128::from(scale) / 2) / u128::from(scale);
    let mut out = Vec::with_capacity(table.sizes.len());
    let (mut start, mut carry) = (0u64, 0i64);
    for chunk in table.chunks() {
        let mut at = chunk.offset;
        for &size in &table.sizes[chunk.first..chunk.first + chunk.count] {
            let title = read_title(&mut file, len, at, size)?;
            at += u64::from(size);
            let delta = deltas
                .next()
                .ok_or_else(|| corrupt("chapter durations are missing"))?;
            let length = (delta + carry).max(0) as u64;
            carry = delta.min(0);
            let end = start
                .checked_add(length)
                .ok_or_else(|| corrupt("chapter durations are too long"))?;
            out.push(Chapter {
                title,
                start_ms: ms(start) as u64,
                length_ms: (ms(end) - ms(start)) as u64,
            });
            start = end;
        }
    }
    Ok(out)
}

fn nero_chapters(moov: &Node, audio: Option<usize>) -> Vec<Chapter> {
    let Some(chpl) = moov.find(&[b"udta", b"chpl"]) else {
        return Vec::new();
    };
    let d = &chpl.data;
    let mut at = if d.first().is_some_and(|&v| v > 0) {
        8
    } else {
        4
    };
    let Some(&count) = d.get(at) else {
        return Vec::new();
    };
    at += 1;
    let mut starts = Vec::with_capacity(usize::from(count));
    for _ in 0..count {
        let Some(head) = d.get(at..at + 9) else { break };
        let start = u64::from_be_bytes(head[..8].try_into().unwrap_or_default()) / 10_000;
        let len = usize::from(head[8]);
        let Some(title) = d.get(at + 9..at + 9 + len) else {
            break;
        };
        starts.push((String::from_utf8_lossy(title).into_owned(), start));
        at += 9 + len;
    }
    let total = audio
        .and_then(|a| {
            let header = tables::media_header(&moov.kids[a]).ok()?;
            let scale = u128::from(tables::timescale(header).ok()?.max(1));
            Some((u128::from(tables::duration(header).ok()?) * 1000 / scale) as u64)
        })
        .unwrap_or(0);
    let ends: Vec<u64> = starts
        .iter()
        .skip(1)
        .map(|(_, s)| *s)
        .chain([total])
        .collect();
    starts
        .into_iter()
        .zip(ends)
        .map(|((title, start_ms), end)| Chapter {
            title,
            start_ms,
            length_ms: end.saturating_sub(start_ms),
        })
        .collect()
}

fn read_title(file: &mut File, len: u64, at: u64, size: u32) -> Result<String> {
    if size < 2 {
        return Err(corrupt("chapter sample is too short"));
    }
    if at.checked_add(u64::from(size)).is_none_or(|end| end > len) {
        return Err(corrupt("chapter sample is outside the file"));
    }
    let head = read_at(file, at, 2)?;
    let text = u64::from(be16(&head)).min(u64::from(size) - 2);
    let bytes = read_at(file, at + 2, text)?;
    Ok(String::from_utf8_lossy(&bytes).into_owned())
}

fn track_by_id(moov: &Node, id: u32) -> Option<usize> {
    moov.kids.iter().position(|k| {
        &k.name == b"trak"
            && k.child(b"tkhd")
                .is_some_and(|t| tables::track_id(t).is_ok_and(|i| i == id))
    })
}

fn chapter_track(moov: &Node, audio: usize) -> Option<usize> {
    let is_text = |i: &usize| tables::handler(&moov.kids[*i]).as_ref() == Some(b"text");
    let referenced = moov.kids[audio]
        .find(&[b"tref", b"chap"])
        .into_iter()
        .flat_map(|c| c.data.chunks_exact(4))
        .filter_map(|id| track_by_id(moov, be32(id)))
        .find(|i| *i != audio && is_text(i));
    referenced.or_else(|| tables::find_track(moov, b"text"))
}

fn link_chapters(moov: &mut Node, audio: usize, text: usize) -> Result<()> {
    let tkhd = moov.kids[text]
        .child(b"tkhd")
        .ok_or_else(|| corrupt("chapter track has no tkhd"))?;
    let id = tables::track_id(tkhd)?;
    let chap = Node::leaf(b"chap", id.to_be_bytes().to_vec());
    let trak = &mut moov.kids[audio];
    match trak.child_mut(b"tref") {
        Some(tref) => {
            tref.remove(b"chap");
            tref.kids.push(chap);
        }
        None => {
            let at = trak.kids.len().min(1);
            trak.kids
                .insert(at, Node::boxed(b"tref", Vec::new(), vec![chap]));
        }
    }
    Ok(())
}

fn new_text_track(moov: &mut Node, audio: usize) -> Result<usize> {
    let hex: String = TEXT_TRACK.split_whitespace().collect();
    let bytes: Vec<u8> = (0..hex.len())
        .step_by(2)
        .map(|i| u8::from_str_radix(&hex[i..i + 2], 16).expect("template is hex"))
        .collect();
    let mut trak = Node::from_payload(*b"trak", &bytes[8..])?;
    let id = next_track_id(moov)?;
    tables::set_track_id(trak.child_mut(b"tkhd").expect("template has tkhd"), id)?;
    let mdhd = trak
        .find_mut(&[b"mdia", b"mdhd"])
        .expect("template has mdhd");
    mdhd.data[20..22].copy_from_slice(&UNDETERMINED);
    moov.kids.insert(audio + 1, trak);
    Ok(audio + 1)
}

fn next_track_id(moov: &mut Node) -> Result<u32> {
    let known = moov
        .kids
        .iter()
        .filter(|k| &k.name == b"trak")
        .filter_map(|t| t.child(b"tkhd"))
        .filter_map(|h| tables::track_id(h).ok())
        .max()
        .unwrap_or(0);
    let mvhd = moov
        .child_mut(b"mvhd")
        .ok_or_else(|| corrupt("the file has no mvhd box"))?;
    let at = if mvhd.data.first() == Some(&1) {
        108
    } else {
        96
    };
    need(&mvhd.data, at + 4, "mvhd box is truncated")?;
    let hint = match be32(&mvhd.data[at..]) {
        u32::MAX => 0,
        next => next.saturating_sub(1),
    };
    let id = known
        .max(hint)
        .checked_add(1)
        .ok_or_else(|| Error::Unsupported("the file has no free track id".into()))?;
    mvhd.data[at..at + 4].copy_from_slice(&id.saturating_add(1).to_be_bytes());
    Ok(id)
}

fn sample(title: &str) -> Vec<u8> {
    let mut out = (title.len() as u16).to_be_bytes().to_vec();
    out.extend_from_slice(title.as_bytes());
    out.extend_from_slice(&ENCD);
    out
}

fn ticks(ms: u64, scale: u32) -> u64 {
    u64::try_from(u128::from(ms) * u128::from(scale) / 1000).unwrap_or(u64::MAX)
}

fn table_box(name: &[u8; 4], entries: u32, body: &[u8]) -> Node {
    let mut data = vec![0u8; 4];
    data.extend_from_slice(&entries.to_be_bytes());
    data.extend_from_slice(body);
    Node::leaf(name, data)
}

fn build(moov: &mut Node, chapters: &[Chapter]) -> Result<Tail> {
    let audio = tables::find_track(moov, b"soun").ok_or_else(|| corrupt("no audio track"))?;
    let media_scale = tables::timescale(tables::media_header(&moov.kids[audio])?)?;
    let media = tables::total_duration(&tables::durations(tables::stbl(&moov.kids[audio])?)?);
    let movie = tables::duration(
        moov.child(b"mvhd")
            .ok_or_else(|| corrupt("the file has no mvhd box"))?,
    )?;
    if let Some(udta) = moov.child_mut(b"udta") {
        udta.remove(b"chpl");
    }
    let text = match chapter_track(moov, audio) {
        Some(i) => i,
        None => new_text_track(moov, audio)?,
    };
    link_chapters(moov, audio, text)?;
    let trak = &mut moov.kids[text];
    let mdhd = trak
        .find_mut(&[b"mdia", b"mdhd"])
        .ok_or_else(|| corrupt("chapter track has no mdhd"))?;
    let mut scale = tables::timescale(mdhd)?;
    if scale == 0 {
        scale = media_scale;
        tables::set_timescale(mdhd, scale)?;
    }
    let total =
        u64::try_from(u128::from(media) * u128::from(scale) / u128::from(media_scale.max(1)))
            .map_err(|_| corrupt("the audio duration is too large"))?;
    let mut bounds: Vec<u64> = chapters
        .iter()
        .map(|c| ticks(c.start_ms, scale).min(total))
        .collect();
    bounds[0] = 0;
    bounds.push(total);
    let kept: Vec<(&str, u64)> = chapters
        .iter()
        .zip(bounds.windows(2))
        .filter(|(_, w)| w[1] > w[0])
        .map(|(c, w)| (c.title.as_str(), w[1] - w[0]))
        .collect();
    if kept.is_empty() {
        return Err(Error::Invalid("the chapters are outside the audio".into()));
    }
    let count = kept.len() as u32;
    let (mut data, mut stts, mut sizes, mut offsets) =
        (Vec::new(), Vec::new(), Vec::new(), Vec::new());
    for (title, duration) in &kept {
        let sample = sample(title);
        let duration =
            u32::try_from(*duration).map_err(|_| Error::Invalid("a chapter is too long".into()))?;
        stts.extend_from_slice(&1u32.to_be_bytes());
        stts.extend_from_slice(&duration.to_be_bytes());
        sizes.extend_from_slice(&(sample.len() as u32).to_be_bytes());
        offsets.extend_from_slice(&(data.len() as u64).to_be_bytes());
        data.extend_from_slice(&sample);
    }
    let stsz = [count.to_be_bytes().to_vec(), sizes].concat();
    let stsc = [1u32, 1, 1]
        .iter()
        .flat_map(|n| n.to_be_bytes())
        .collect::<Vec<_>>();
    let stbl = tables::stbl_mut(trak)?;
    for name in [
        b"stts", b"stsc", b"stsz", b"stz2", b"stco", b"co64", b"stss",
    ] {
        stbl.remove(name);
    }
    stbl.kids.push(table_box(b"stts", count, &stts));
    stbl.kids.push(table_box(b"stsc", 1, &stsc));
    stbl.kids.push(table_box(b"stsz", 0, &stsz));
    stbl.kids.push(table_box(b"co64", count, &offsets));
    tables::set_duration(
        trak.find_mut(&[b"mdia", b"mdhd"]).expect("mdhd exists"),
        total,
    )?;
    if let Some(tkhd) = trak.child_mut(b"tkhd") {
        tables::set_track_duration(tkhd, movie)?;
    }
    if let Some(ilst) = trak.find_mut(&[b"udta", b"meta", b"ilst"]) {
        ilst.kids.clear();
        for (title, _) in &kept {
            ilst.kids.push(text_item(b"\xa9nam", title));
            ilst.kids.push(text_item(b"\xa9cmt", title));
        }
    }
    Ok(Tail { trak: text, data })
}
