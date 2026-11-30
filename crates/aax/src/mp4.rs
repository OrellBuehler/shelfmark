use std::fs::File;
use std::io::{Read, Seek, SeekFrom};

use crate::error::{Error, Result};

pub type Name = [u8; 4];

const MAX_MOOV: u64 = 512 << 20;
const MAX_DEPTH: usize = 16;
const MAX_BOXES: usize = 200_000;

pub fn be16(b: &[u8]) -> u16 {
    u16::from_be_bytes([b[0], b[1]])
}

pub fn be32(b: &[u8]) -> u32 {
    u32::from_be_bytes([b[0], b[1], b[2], b[3]])
}

pub fn be64(b: &[u8]) -> u64 {
    u64::from_be_bytes([b[0], b[1], b[2], b[3], b[4], b[5], b[6], b[7]])
}

pub fn corrupt(what: &str) -> Error {
    Error::Corrupt(what.into())
}

pub fn need(b: &[u8], n: usize, what: &str) -> Result<()> {
    if b.len() < n {
        return Err(corrupt(what));
    }
    Ok(())
}

pub struct Top {
    pub name: Name,
    pub start: u64,
    pub header: u64,
    pub size: u64,
}

impl Top {
    pub fn end(&self) -> u64 {
        self.start + self.size
    }

    pub fn data_start(&self) -> u64 {
        self.start + self.header
    }
}

pub fn scan(file: &mut File, len: u64) -> Result<Vec<Top>> {
    let mut out = Vec::new();
    let mut pos = 0;
    while len - pos >= 8 {
        file.seek(SeekFrom::Start(pos))?;
        let mut head = [0u8; 16];
        file.read_exact(&mut head[..8])?;
        let mut size = u64::from(be32(&head));
        let name: Name = [head[4], head[5], head[6], head[7]];
        let mut header = 8;
        if size == 1 {
            if len - pos < 16 {
                return Err(corrupt("box header is truncated"));
            }
            file.read_exact(&mut head[8..])?;
            size = be64(&head[8..]);
            header = 16;
        } else if size == 0 {
            size = len - pos;
        }
        if &name == b"uuid" {
            header += 16;
        }
        if size < header || size > len - pos {
            return Err(corrupt("box size is invalid"));
        }
        out.push(Top {
            name,
            start: pos,
            header,
            size,
        });
        pos += size;
    }
    Ok(out)
}

pub fn read_at(file: &mut File, start: u64, len: u64) -> Result<Vec<u8>> {
    if len > MAX_MOOV {
        return Err(Error::Unsupported("header box is too large".into()));
    }
    file.seek(SeekFrom::Start(start))?;
    let mut buf = vec![0u8; len as usize];
    file.read_exact(&mut buf)?;
    Ok(buf)
}

#[derive(Clone)]
pub struct Node {
    pub name: Name,
    pub data: Vec<u8>,
    pub kids: Vec<Node>,
}

fn container_head(name: &Name, payload: &[u8]) -> Result<Option<usize>> {
    Ok(match name {
        b"moov" | b"trak" | b"mdia" | b"minf" | b"stbl" | b"edts" | b"dinf" | b"udta" | b"ilst"
        | b"tref" => Some(0),
        b"meta" if payload.get(4..8) == Some(b"hdlr") => Some(0),
        b"meta" => {
            need(payload, 4, "meta box is truncated")?;
            Some(4)
        }
        _ => None,
    })
}

pub fn parse(buf: &[u8]) -> Result<Vec<Node>> {
    let mut budget = MAX_BOXES;
    parse_nested(buf, 0, &mut budget)
}

fn parse_nested(buf: &[u8], depth: usize, budget: &mut usize) -> Result<Vec<Node>> {
    let mut out = Vec::new();
    let mut pos = 0;
    while buf.len() - pos >= 8 {
        let rest = (buf.len() - pos) as u64;
        let mut size = u64::from(be32(&buf[pos..]));
        let name: Name = [buf[pos + 4], buf[pos + 5], buf[pos + 6], buf[pos + 7]];
        let mut header = 8;
        if size == 1 {
            need(&buf[pos..], 16, "box header is truncated")?;
            size = be64(&buf[pos + 8..]);
            header = 16;
        } else if size == 0 {
            size = rest;
        }
        if size < header || size > rest {
            return Err(corrupt("box size is invalid"));
        }
        *budget = budget
            .checked_sub(1)
            .ok_or_else(|| corrupt("the file has too many boxes"))?;
        let end = pos + size as usize;
        let payload = &buf[pos + header as usize..end];
        out.push(Node::nested(name, payload, depth, budget)?);
        pos = end;
    }
    Ok(out)
}

impl Node {
    pub fn leaf(name: &Name, data: Vec<u8>) -> Node {
        Node {
            name: *name,
            data,
            kids: Vec::new(),
        }
    }

    pub fn boxed(name: &Name, data: Vec<u8>, kids: Vec<Node>) -> Node {
        Node {
            name: *name,
            data,
            kids,
        }
    }

    pub fn from_payload(name: Name, payload: &[u8]) -> Result<Node> {
        let mut budget = MAX_BOXES;
        Node::nested(name, payload, 0, &mut budget)
    }

    fn nested(name: Name, payload: &[u8], depth: usize, budget: &mut usize) -> Result<Node> {
        let Some(head) = container_head(&name, payload)? else {
            return Ok(Node::leaf(&name, payload.to_vec()));
        };
        if depth >= MAX_DEPTH {
            return Err(corrupt("boxes are nested too deeply"));
        }
        match parse_nested(&payload[head..], depth + 1, budget) {
            Ok(kids) => Ok(Node::boxed(&name, payload[..head].to_vec(), kids)),
            Err(_) if name == *b"udta" => Ok(Node::leaf(&name, payload.to_vec())),
            Err(e) => Err(e),
        }
    }

    fn payload_len(&self) -> u64 {
        self.data.len() as u64 + self.kids.iter().map(Node::len).sum::<u64>()
    }

    pub fn len(&self) -> u64 {
        let payload = self.payload_len();
        if payload + 8 > u64::from(u32::MAX) {
            payload + 16
        } else {
            payload + 8
        }
    }

    pub fn write(&self, out: &mut Vec<u8>) {
        let len = self.len();
        if len > u64::from(u32::MAX) {
            out.extend_from_slice(&1u32.to_be_bytes());
            out.extend_from_slice(&self.name);
            out.extend_from_slice(&len.to_be_bytes());
        } else {
            out.extend_from_slice(&(len as u32).to_be_bytes());
            out.extend_from_slice(&self.name);
        }
        out.extend_from_slice(&self.data);
        for k in &self.kids {
            k.write(out);
        }
    }

    pub fn to_bytes(&self) -> Vec<u8> {
        let mut out = Vec::with_capacity(self.len() as usize);
        self.write(&mut out);
        out
    }

    pub fn child(&self, name: &Name) -> Option<&Node> {
        self.kids.iter().find(|k| &k.name == name)
    }

    pub fn child_mut(&mut self, name: &Name) -> Option<&mut Node> {
        self.kids.iter_mut().find(|k| &k.name == name)
    }

    pub fn find(&self, path: &[&Name]) -> Option<&Node> {
        let mut node = self;
        for name in path {
            node = node.child(name)?;
        }
        Some(node)
    }

    pub fn find_mut(&mut self, path: &[&Name]) -> Option<&mut Node> {
        let mut node = self;
        for name in path {
            node = node.child_mut(name)?;
        }
        Some(node)
    }

    pub fn remove(&mut self, name: &Name) {
        self.kids.retain(|k| &k.name != name);
    }
}

pub fn full_box(name: &Name, payload: &[u8]) -> Node {
    let mut data = vec![0u8; 4];
    data.extend_from_slice(payload);
    Node::leaf(name, data)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn nodes_round_trip() {
        let udta = Node::boxed(
            b"udta",
            Vec::new(),
            vec![Node::boxed(
                b"meta",
                vec![0; 4],
                vec![Node::boxed(
                    b"ilst",
                    Vec::new(),
                    vec![Node::leaf(b"free", vec![1, 2, 3])],
                )],
            )],
        );
        let moov = Node::boxed(
            b"moov",
            Vec::new(),
            vec![Node::leaf(b"free", vec![9; 5]), udta],
        );
        let bytes = moov.to_bytes();
        assert_eq!(bytes.len() as u64, moov.len());
        let parsed = parse(&bytes).unwrap();
        assert_eq!(parsed.len(), 1);
        assert_eq!(parsed[0].to_bytes(), bytes);
        assert!(parsed[0].find(&[b"udta", b"meta"]).is_some());
    }

    #[test]
    fn bad_sizes_are_rejected() {
        let mut bytes = Node::leaf(b"free", vec![0; 8]).to_bytes();
        bytes[3] = 0xff;
        assert!(parse(&bytes).is_err());
        let mut small = Node::leaf(b"free", vec![0; 8]).to_bytes();
        small[3] = 4;
        assert!(parse(&small).is_err());
    }

    fn nested(containers: usize) -> Vec<u8> {
        let mut inner = Node::leaf(b"free", Vec::new());
        for _ in 1..containers {
            inner = Node::boxed(b"trak", Vec::new(), vec![inner]);
        }
        Node::boxed(b"moov", Vec::new(), vec![inner]).to_bytes()
    }

    #[test]
    fn nesting_is_limited() {
        assert!(parse(&nested(MAX_DEPTH)).is_ok());
        assert!(matches!(
            parse(&nested(MAX_DEPTH + 1)),
            Err(Error::Corrupt(_))
        ));
    }

    #[test]
    fn the_box_count_is_limited() {
        let free = Node::leaf(b"free", Vec::new()).to_bytes();
        let many = free.repeat(MAX_BOXES);
        assert_eq!(parse(&many).unwrap().len(), MAX_BOXES);
        let too_many = free.repeat(MAX_BOXES + 1);
        assert!(matches!(parse(&too_many), Err(Error::Corrupt(_))));
    }

    #[test]
    fn a_meta_box_needs_its_version_and_flags() {
        for len in 0..4 {
            let payload = vec![1; len];
            assert!(Node::from_payload(*b"meta", &payload).is_err(), "{len}");
        }
        let meta = Node::from_payload(*b"meta", &[0; 4]).unwrap();
        assert_eq!((meta.data.len(), meta.kids.len()), (4, 0));
        let mut udta = Vec::new();
        Node::leaf(b"meta", vec![9; 3]).write(&mut udta);
        let udta = Node::from_payload(*b"udta", &udta).unwrap();
        assert!(udta.kids.is_empty());
        assert_eq!(udta.data.len(), 11);
    }

    #[test]
    fn quicktime_meta_has_no_version() {
        let hdlr = Node::leaf(b"hdlr", vec![0; 25]);
        let mut payload = Vec::new();
        hdlr.write(&mut payload);
        let meta = Node::from_payload(*b"meta", &payload).unwrap();
        assert!(meta.data.is_empty());
        assert_eq!(meta.kids.len(), 1);
    }
}
