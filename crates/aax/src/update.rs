use std::fs::{self, File, OpenOptions};
use std::io::{BufWriter, Read, Seek, SeekFrom, Write};
use std::path::Path;

use crate::error::{Error, Result};
use crate::mp4::{Node, Top, corrupt, read_at, scan};
use crate::tables;

const REPAD: u64 = 64 << 10;
const BUF: usize = 1 << 20;

pub struct Tail {
    pub trak: usize,
    pub data: Vec<u8>,
}

fn is_free(top: &Top) -> bool {
    &top.name == b"free" || &top.name == b"skip"
}

fn fit(moov_len: u64, region_len: u64, last: bool) -> (u64, i64) {
    if last || moov_len == region_len {
        (0, 0)
    } else if moov_len + 8 <= region_len {
        (region_len - moov_len, 0)
    } else {
        (REPAD, (moov_len + REPAD) as i64 - region_len as i64)
    }
}

fn free_box(size: u64) -> Vec<u8> {
    Node::leaf(b"free", vec![0; size as usize - 8]).to_bytes()
}

fn tail_box(tail: &Tail) -> Result<Vec<u8>> {
    let size = u32::try_from(tail.data.len() + 8)
        .map_err(|_| Error::Unsupported("chapter data is too large".into()))?;
    let mut out = size.to_be_bytes().to_vec();
    out.extend_from_slice(b"mdat");
    out.extend_from_slice(&tail.data);
    Ok(out)
}

fn copy_range(file: &mut File, from: u64, to: u64, w: &mut impl Write) -> Result<()> {
    file.seek(SeekFrom::Start(from))?;
    let mut buf = vec![0u8; BUF];
    let mut left = to - from;
    while left > 0 {
        let n = left.min(BUF as u64) as usize;
        file.read_exact(&mut buf[..n])?;
        w.write_all(&buf[..n])?;
        left -= n as u64;
    }
    Ok(())
}

fn offsets_of(moov: &Node, skip: Option<usize>) -> Result<Vec<(usize, Vec<u64>)>> {
    let mut out = Vec::new();
    for (i, trak) in moov.kids.iter().enumerate() {
        if &trak.name != b"trak" || Some(i) == skip {
            continue;
        }
        if let Some(stbl) = trak.find(&[b"mdia", b"minf", b"stbl"]) {
            let offsets = tables::offsets(stbl)?;
            if !offsets.is_empty() {
                out.push((i, offsets));
            }
        }
    }
    Ok(out)
}

pub fn update(path: &Path, edit: impl FnOnce(&mut Node) -> Result<Option<Tail>>) -> Result<()> {
    let mut file = OpenOptions::new().read(true).write(true).open(path)?;
    let len = file.metadata()?.len();
    let tops = scan(&mut file, len)?;
    if tops.iter().any(|t| &t.name == b"moof") {
        return Err(Error::Unsupported("fragmented mp4".into()));
    }
    let mut moovs = tops.iter().enumerate().filter(|(_, t)| &t.name == b"moov");
    let (index, moov_top) = match (moovs.next(), moovs.next()) {
        (Some(found), None) => found,
        _ => return Err(corrupt("the file needs exactly one moov box")),
    };
    let region_end = tops[index + 1..]
        .iter()
        .take_while(|t| is_free(t))
        .last()
        .map_or(moov_top.end(), Top::end);
    let payload = read_at(
        &mut file,
        moov_top.data_start(),
        moov_top.size - moov_top.header,
    )?;
    let mut moov = Node::from_payload(*b"moov", &payload)?;
    drop(payload);
    let tail = edit(&mut moov)?;
    tables::isolate_track_tags(&mut moov);
    let offsets = offsets_of(&moov, tail.as_ref().map(|t| t.trak))?;
    let moov_last = region_end == len;
    let keep_end = match tops.last() {
        Some(last)
            if tail.is_some()
                && &last.name == b"mdat"
                && last.start >= region_end
                && offsets
                    .iter()
                    .all(|(_, v)| v.iter().all(|&o| !(last.start..last.end()).contains(&o))) =>
        {
            last.start
        }
        _ => len,
    };
    let region_len = region_end - moov_top.start;
    let (mut pad, mut delta) = (0, 0i64);
    let mut settled = false;
    for _ in 0..8 {
        for (i, old) in &offsets {
            let moved: Vec<u64> = old
                .iter()
                .map(|&o| {
                    if o >= region_end {
                        (o as i64 + delta) as u64
                    } else {
                        o
                    }
                })
                .collect();
            tables::set_offsets(tables::stbl_mut(&mut moov.kids[*i])?, &moved);
        }
        let (next_pad, next_delta) = fit(moov.len(), region_len, moov_last);
        (pad, settled) = (next_pad, next_delta == delta);
        if settled {
            break;
        }
        delta = next_delta;
    }
    if !settled {
        return Err(corrupt("the box layout does not settle"));
    }
    let body_end = if moov_last {
        moov_top.start + moov.len()
    } else {
        (keep_end as i64 + delta) as u64
    };
    let tail_box = match &tail {
        Some(t) => {
            let base = body_end + 8;
            let stbl = tables::stbl_mut(&mut moov.kids[t.trak])?;
            let relative = tables::offsets(stbl)?;
            let absolute: Vec<u64> = relative.iter().map(|&o| o + base).collect();
            tables::set_offsets(stbl, &absolute);
            tail_box(t)?
        }
        None => Vec::new(),
    };
    let moov_bytes = moov.to_bytes();
    if delta == 0 {
        file.seek(SeekFrom::Start(moov_top.start))?;
        file.write_all(&moov_bytes)?;
        if pad > 0 {
            file.write_all(&free_box(pad))?;
        }
        if moov_last || tail.is_some() {
            file.set_len(body_end)?;
            file.seek(SeekFrom::Start(body_end))?;
            file.write_all(&tail_box)?;
        }
        file.sync_all()?;
        return Ok(());
    }
    let name = path
        .file_name()
        .ok_or_else(|| Error::Invalid("path has no file name".into()))?;
    let tmp = path.with_file_name(format!(".{}.tmp", name.to_string_lossy()));
    let written = (|| -> Result<()> {
        let mut w = BufWriter::with_capacity(BUF, File::create(&tmp)?);
        copy_range(&mut file, 0, moov_top.start, &mut w)?;
        w.write_all(&moov_bytes)?;
        w.write_all(&free_box(pad))?;
        copy_range(&mut file, region_end, keep_end, &mut w)?;
        w.write_all(&tail_box)?;
        w.flush()?;
        w.into_inner()
            .map_err(|e| Error::Io(e.into_error()))?
            .sync_all()?;
        Ok(())
    })();
    drop(file);
    match written.and_then(|()| fs::rename(&tmp, path).map_err(Error::from)) {
        Ok(()) => Ok(()),
        Err(e) => {
            let _ = fs::remove_file(&tmp);
            Err(e)
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_smaller_moov_is_padded_with_a_free_box() {
        assert_eq!(fit(1000, 1000, false), (0, 0));
        assert_eq!(fit(900, 1000, false), (100, 0));
        assert_eq!(fit(992, 1000, false), (8, 0));
    }

    #[test]
    fn a_moov_that_does_not_fit_moves_the_rest_of_the_file() {
        assert_eq!(
            fit(1001, 1000, false),
            (REPAD, (1001 + REPAD) as i64 - 1000)
        );
        assert_eq!(fit(995, 1000, false), (REPAD, (995 + REPAD) as i64 - 1000));
    }

    #[test]
    fn a_trailing_moov_can_be_any_size() {
        assert_eq!(fit(5, 1000, true), (0, 0));
        assert_eq!(fit(5000, 1000, true), (0, 0));
    }
}
