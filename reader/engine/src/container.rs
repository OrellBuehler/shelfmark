use std::collections::HashMap;
use std::io::{Read, Seek, Write};
use std::sync::Mutex;

use percent_encoding::percent_decode_str;
use sha1::{Digest, Sha1};
use url::Url;
use zip::{CompressionMethod, ZipArchive};

use crate::error::{Error, Result};
use crate::xml;

const MAX_FILES: usize = 100_000;
const MAX_FILE_SIZE: u64 = 256 << 20;
const ROOT: &str = "http://book.invalid/";

pub trait Source: Read + Seek + Send {}
impl<T: Read + Seek + Send> Source for T {}

enum Obfuscation {
    Idpf,
    Adobe,
    Unknown,
}

struct Entry {
    index: usize,
    size: u64,
}

pub struct Container {
    archive: Mutex<ZipArchive<Box<dyn Source>>>,
    entries: HashMap<String, Entry>,
    lowercase: HashMap<String, String>,
    encrypted: HashMap<String, Obfuscation>,
    idpf_key: Vec<u8>,
    adobe_key: Vec<u8>,
}

pub fn url(path: &str) -> Url {
    let mut url = Url::parse(ROOT).expect("root url");
    url.set_path(&percent_encoding::utf8_percent_encode(path, PATH).to_string());
    url
}

const PATH: &percent_encoding::AsciiSet = &percent_encoding::CONTROLS
    .add(b' ')
    .add(b'"')
    .add(b'#')
    .add(b'%')
    .add(b'<')
    .add(b'>')
    .add(b'?')
    .add(b'\\')
    .add(b'`');

pub fn path(url: &Url) -> Option<String> {
    if url.scheme() != "http" || url.host_str() != Some("book.invalid") {
        return None;
    }
    let path = percent_decode_str(url.path().trim_start_matches('/'));
    Some(path.decode_utf8_lossy().into_owned())
}

pub fn resolve(base: &str, href: &str) -> Option<Url> {
    url(base).join(href.trim()).ok()
}

impl Container {
    pub fn open(source: Box<dyn Source>) -> Result<Self> {
        let mut archive = ZipArchive::new(source).map_err(|e| Error::NotEpub(e.to_string()))?;
        if archive.len() > MAX_FILES {
            return Err(Error::NotEpub("too many files".into()));
        }
        let mut entries = HashMap::new();
        let mut lowercase = HashMap::new();
        for index in 0..archive.len() {
            let Ok(file) = archive.by_index_raw(index) else {
                continue;
            };
            if file.encrypted() {
                return Err(Error::Protected);
            }
            if !matches!(
                file.compression(),
                CompressionMethod::Stored | CompressionMethod::Deflated
            ) {
                return Err(Error::NotEpub("its files are packed in an unknown way".into()));
            }
            if file.is_dir() {
                continue;
            }
            let name = match file.name() {
                Ok(name) => name.trim_start_matches('/').to_string(),
                Err(_) => continue,
            };
            lowercase.insert(name.to_lowercase(), name.clone());
            entries.insert(
                name,
                Entry {
                    index,
                    size: file.size(),
                },
            );
        }
        let mut container = Self {
            archive: Mutex::new(archive),
            entries,
            lowercase,
            encrypted: HashMap::new(),
            idpf_key: Vec::new(),
            adobe_key: Vec::new(),
        };
        container.read_encryption()?;
        Ok(container)
    }

    fn read_encryption(&mut self) -> Result<()> {
        if self.entries.contains_key("META-INF/sinf.xml") {
            return Err(Error::Protected);
        }
        let Ok(bytes) = self.read("META-INF/encryption.xml") else {
            return Ok(());
        };
        let text = xml::decode(&bytes);
        let Some(text) = xml::prepare(&text) else {
            return Ok(());
        };
        let Some(document) = xml::parse(&text) else {
            return Ok(());
        };
        for data in document
            .descendants()
            .filter(|n| n.tag_name().name() == "EncryptedData")
        {
            let algorithm = data
                .descendants()
                .find(|n| n.tag_name().name() == "EncryptionMethod")
                .and_then(|n| n.attribute("Algorithm"));
            let uri = data
                .descendants()
                .find(|n| n.tag_name().name() == "CipherReference")
                .and_then(|n| n.attribute("URI"));
            let Some(file) = uri.and_then(|uri| path(&resolve("", uri)?)) else {
                continue;
            };
            let obfuscation = match algorithm {
                Some("http://www.idpf.org/2008/embedding") => Obfuscation::Idpf,
                Some("http://ns.adobe.com/pdf/enc#RC") => Obfuscation::Adobe,
                _ => Obfuscation::Unknown,
            };
            self.encrypted.insert(file, obfuscation);
        }
        Ok(())
    }

    pub fn set_identifier(&mut self, unique: &str, all: &[String]) {
        let key: String = unique
            .chars()
            .filter(|c| !matches!(c, ' ' | '\t' | '\n' | '\r'))
            .collect();
        self.idpf_key = Sha1::digest(key.as_bytes()).to_vec();
        self.adobe_key = std::iter::once(unique)
            .chain(all.iter().map(String::as_str))
            .find_map(|id| {
                let hex: Vec<u8> = id
                    .trim()
                    .trim_start_matches("urn:uuid:")
                    .bytes()
                    .filter(|b| *b != b'-')
                    .map(|b| (b as char).to_digit(16).map(|d| d as u8))
                    .collect::<Option<_>>()?;
                (hex.len() == 32).then(|| hex.chunks(2).map(|p| p[0] << 4 | p[1]).collect())
            })
            .unwrap_or_default();
    }

    pub fn find(&self, path: &str) -> Option<&str> {
        if let Some((name, _)) = self.entries.get_key_value(path) {
            return Some(name);
        }
        self.lowercase.get(&path.to_lowercase()).map(String::as_str)
    }

    pub fn first_with_extension(&self, extension: &str) -> Option<String> {
        self.entries
            .keys()
            .filter(|name| {
                name.rsplit_once('.')
                    .is_some_and(|(_, e)| e.eq_ignore_ascii_case(extension))
            })
            .min_by_key(|name| (name.matches('/').count(), name.len(), name.to_string()))
            .cloned()
    }

    pub fn size(&self, path: &str) -> u64 {
        self.find(path).map_or(0, |name| self.entries[name].size)
    }

    pub fn protected(&self, path: &str) -> bool {
        matches!(self.encrypted.get(path), Some(Obfuscation::Unknown))
    }

    pub fn read(&self, path: &str) -> Result<Vec<u8>> {
        let mut bytes = Vec::new();
        self.copy(path, &mut bytes, MAX_FILE_SIZE)?;
        Ok(bytes)
    }

    pub fn copy(&self, path: &str, to: &mut dyn Write, limit: u64) -> Result<()> {
        let missing = || Error::Missing(path.to_string());
        let name = self.find(path).ok_or_else(missing)?;
        if self.protected(name) {
            return Err(Error::Protected);
        }
        let (key, length) = match self.encrypted.get(name) {
            Some(Obfuscation::Idpf) => (&self.idpf_key, 1040),
            Some(Obfuscation::Adobe) => (&self.adobe_key, 1024),
            _ => (&Vec::new(), 0),
        };
        let mut archive = self.archive.lock().unwrap_or_else(|e| e.into_inner());
        let mut file = archive.by_index(self.entries[name].index).map_err(|e| match e {
            zip::result::ZipError::UnsupportedArchive(zip::result::ZipError::PASSWORD_REQUIRED) => Error::Protected,
            _ => missing(),
        })?;
        let mut head = Vec::new();
        file.by_ref().take(length).read_to_end(&mut head)?;
        for (byte, key) in head.iter_mut().zip(key.iter().cycle()) {
            *byte ^= key;
        }
        to.write_all(&head)?;
        let left = limit - head.len() as u64;
        if std::io::copy(&mut file.take(left + 1), to)? > left {
            return Err(Error::TooLarge(path.to_string()));
        }
        Ok(())
    }

    pub fn read_text(&self, path: &str) -> Result<String> {
        self.read(path).map(|bytes| xml::decode(&bytes))
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_paths_inside_the_book() {
        let resolved = |base, href| path(&resolve(base, href).unwrap());
        assert_eq!(
            resolved("OEBPS/text/a.xhtml", "../img/b%20c.png").unwrap(),
            "OEBPS/img/b c.png"
        );
        assert_eq!(
            resolved("OEBPS/a.xhtml", "../../../../etc/passwd").unwrap(),
            "etc/passwd"
        );
        assert_eq!(resolved("a b/50%.xhtml", "c.xhtml#x").unwrap(), "a b/c.xhtml");
        assert_eq!(resolved("a.xhtml", "https://example.org/x"), None);
        assert_eq!(resolved("a.xhtml", "file:///etc/passwd"), None);
    }
}
