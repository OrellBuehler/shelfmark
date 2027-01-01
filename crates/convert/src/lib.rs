mod convert;
mod css;
mod cut;
mod dom;
mod entities;
mod epub;
mod error;
mod font;
mod image;
mod index;
mod lang;
mod langtable;
mod markup;
mod pages;
mod palmdoc;
mod place;
mod skeleton;
mod tbs;
mod util;
mod writer;

#[cfg(test)]
mod reference;
#[cfg(test)]
mod tests;
#[cfg(test)]
mod verify;

use std::path::{Path, PathBuf};

use shelfmark_model::Metadata;

pub use dom::plain_text;
pub use error::{Error, Result};
pub use pages::{PagePictures, page_pictures};
pub use place::{Mark, Places, Section, Spot};

pub fn can_convert(from: &str, to: &str) -> bool {
    let from = from.trim().trim_start_matches('.').to_ascii_lowercase();
    let to = to.trim().trim_start_matches('.').to_ascii_lowercase();
    matches!(from.as_str(), "epub" | "kepub") && to == "azw3"
}

pub fn epub_to_azw3(src: &Path, dst: &Path, meta: &Metadata, cover: Option<&[u8]>) -> Result<()> {
    let mut fitted = dst.as_os_str().to_os_string();
    fitted.push(".pages");
    let fitted = PathBuf::from(fitted);
    let fits = page_pictures(src)
        .is_ok_and(|found| found.is_some_and(|pages| pages.write(&fitted, meta, cover).is_ok()));
    let made = convert::convert_to_file(if fits { &fitted } else { src }, dst, meta, cover);
    if fits {
        let _ = std::fs::remove_file(&fitted);
    }
    made
}
