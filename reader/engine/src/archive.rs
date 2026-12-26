use std::fs::File;
use std::io::{BufReader, Read};
use std::path::Path;
use std::sync::Mutex;

use zip::ZipArchive;

use crate::error::{Error, Result};

const MAX_FILE_SIZE: u64 = 256 << 20;

pub struct Archive {
    files: Mutex<ZipArchive<BufReader<File>>>,
    names: Vec<String>,
}

impl Archive {
    pub fn open(path: impl AsRef<Path>) -> Result<Self> {
        let mut files = ZipArchive::new(BufReader::new(File::open(path)?)).map_err(|e| Error::NotZip(e.to_string()))?;
        let names = (0..files.len())
            .map(|index| {
                files
                    .by_index_raw(index)
                    .map_or_else(|_| String::new(), |file| name(file.name_raw()))
            })
            .collect();
        Ok(Self {
            files: Mutex::new(files),
            names,
        })
    }

    pub fn names(&self) -> &[String] {
        &self.names
    }

    pub fn read(&self, index: usize) -> Result<Vec<u8>> {
        let name = || self.names.get(index).cloned().unwrap_or_default();
        let mut files = self.files.lock().unwrap_or_else(|e| e.into_inner());
        let file = files.by_index(index).map_err(|_| Error::Missing(name()))?;
        let mut bytes = Vec::new();
        if file.take(MAX_FILE_SIZE + 1).read_to_end(&mut bytes)? as u64 > MAX_FILE_SIZE {
            return Err(Error::TooLarge(name()));
        }
        Ok(bytes)
    }
}

fn name(bytes: &[u8]) -> String {
    match std::str::from_utf8(bytes) {
        Ok(name) => name.to_string(),
        Err(_) => bytes.iter().map(|byte| *byte as char).collect(),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn files_are_read_by_their_index() {
        let archive = Archive::open(concat!(env!("CARGO_MANIFEST_DIR"), "/../sample/sample.epub")).unwrap();
        let index = archive.names().iter().position(|name| name == "mimetype").unwrap();
        assert_eq!(archive.read(index).unwrap(), b"application/epub+zip");
        assert!(archive.read(archive.names().len()).is_err());
        assert!(Archive::open(concat!(env!("CARGO_MANIFEST_DIR"), "/Cargo.toml")).is_err());
    }

    #[test]
    fn a_name_in_an_old_encoding_is_kept() {
        assert_eq!(name("Zürich/1.jpg".as_bytes()), "Zürich/1.jpg");
        assert_eq!(name(b"Z\xfcrich/1.jpg"), "Zürich/1.jpg");
    }
}
