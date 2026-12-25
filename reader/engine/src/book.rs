use std::fs::File;
use std::io::{BufReader, Cursor};
use std::path::{Path, PathBuf};
use std::sync::Arc;

use crate::container::{Container, Source};
use crate::error::Result;
use crate::formats;
use crate::package::{Link, Package, flatten};
use crate::sound;

pub struct Book {
    pub package: Package,
    pub(crate) container: Container,
}

impl Book {
    pub fn open(path: impl AsRef<Path>) -> Result<Arc<Self>> {
        Self::read(Box::new(BufReader::new(File::open(path)?)))
    }

    pub fn from_bytes(bytes: Vec<u8>) -> Result<Arc<Self>> {
        Self::read(Box::new(Cursor::new(bytes)))
    }

    fn read(source: Box<dyn Source>) -> Result<Arc<Self>> {
        formats::register();
        let mut container = Container::open(source)?;
        let package = Package::read(&mut container)?;
        Ok(Arc::new(Self { package, container }))
    }

    pub fn resource(&self, path: &str) -> Result<Vec<u8>> {
        self.container.read(path)
    }

    pub fn save_sound(&self, path: &str, folder: &Path, caf: bool) -> Result<PathBuf> {
        sound::save(&self.container, path, folder, caf)
    }

    pub fn contents(&self) -> Vec<(usize, &Link)> {
        flatten(&self.package.contents)
    }

    pub fn start_of(&self, link: &Link) -> Option<f64> {
        link.section.map(|section| self.progress(section, 0.0))
    }

    pub(crate) fn progress(&self, section: usize, progress: f64) -> f64 {
        let sections = &self.package.sections;
        let linear = |section: &&crate::package::Section| section.linear;
        let total: u64 = sections.iter().filter(linear).map(|s| s.size).sum();
        let before: u64 = sections[..section].iter().filter(linear).map(|s| s.size).sum();
        let own = if sections[section].linear {
            sections[section].size as f64 * progress
        } else {
            0.0
        };
        ((before as f64 + own) / total.max(1) as f64).clamp(0.0, 1.0)
    }
}
