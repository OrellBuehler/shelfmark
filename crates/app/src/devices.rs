use std::path::{Component, Path, PathBuf};

use serde::Serialize;
use shelfmark_formats as formats;
use shelfmark_model::*;

use crate::library::{AddOutcome, import_file};
use crate::state::{AppState, OpenLibrary};
use crate::{R, e};

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SendOutcome {
    book_id: BookId,
    book: Option<DeviceBook>,
    converted: bool,
    error: Option<String>,
}

fn devices(state: &AppState) -> Vec<Device> {
    let mut devices = shelfmark_devices::detect();
    for path in state.folder_devices() {
        if let Ok(device) = shelfmark_devices::folder_device(Path::new(&path))
            && !devices.iter().any(|d| d.id == device.id)
        {
            devices.push(device);
        }
    }
    devices
}

fn device(state: &AppState, id: &str) -> R<Device> {
    devices(state)
        .into_iter()
        .find(|d| d.id == id)
        .ok_or_else(|| "Device is no longer connected".to_string())
}

fn plainly_under(root: &Path, file: &Path) -> bool {
    let Ok(rest) = file.strip_prefix(root) else {
        return false;
    };
    let mut path = root.to_path_buf();
    !rest.as_os_str().is_empty()
        && rest.components().all(|part| {
            path.push(part);
            matches!(part, Component::Normal(_))
                && std::fs::symlink_metadata(&path).is_ok_and(|m| !m.file_type().is_symlink())
        })
}

fn on_device(root: &Path, file: &Path) -> bool {
    match (std::fs::canonicalize(root), std::fs::canonicalize(file)) {
        (Ok(root), Ok(file)) => file.starts_with(root),
        _ => plainly_under(root, file),
    }
}

pub fn detect_devices(state: &AppState) -> Vec<Device> {
    devices(state)
}

pub fn add_folder_device(state: &AppState, path: String) -> R<Device> {
    let device = shelfmark_devices::folder_device(Path::new(&path)).map_err(e)?;
    state.add_folder_device(&path);
    Ok(device)
}

pub fn device_books(state: &AppState, device_id: String) -> R<Vec<DeviceBook>> {
    let device = device(state, &device_id)?;
    shelfmark_devices::list_books(&device, &|p| formats::read_metadata(p).ok()).map_err(e)
}

pub fn import_from_device(
    state: &AppState,
    device_id: String,
    paths: Vec<String>,
) -> R<Vec<AddOutcome>> {
    let device = device(state, &device_id)?;
    let open = state.current()?;
    let root = Path::new(&device.root);
    Ok(paths
        .iter()
        .map(|path| {
            let file = Path::new(path);
            if file.is_file() && on_device(root, file) {
                import_file(&open, file)
            } else {
                AddOutcome {
                    path: path.clone(),
                    book_id: None,
                    error: Some("File is not on this device".to_string()),
                }
            }
        })
        .collect())
}

fn convert_for_device(
    state: &AppState,
    open: &OpenLibrary,
    device: &Device,
    book: &Book,
) -> R<String> {
    let lib = &open.library;
    let id = book.summary.id;
    let has = |f: &str| {
        book.summary
            .formats
            .iter()
            .any(|b| b.eq_ignore_ascii_case(f))
    };
    let source = ["EPUB", "KEPUB"].into_iter().find(|f| has(f));
    let target = device
        .supported_formats
        .iter()
        .find(|t| source.is_some_and(|s| shelfmark_convert::can_convert(s, t)));
    let (Some(source), Some(target)) = (source, target) else {
        return Err(format!(
            "No format this device can read (has {})",
            book.summary.formats.join(", ")
        ));
    };
    let src = lib.format_path(id, source).map_err(e)?;
    let meta = lib.metadata(id).map_err(e)?;
    let cover = lib
        .cover_path(id)
        .ok()
        .flatten()
        .and_then(|p| std::fs::read(p).ok());
    let dir = state.cache_dir.join("convert");
    std::fs::create_dir_all(&dir).map_err(e)?;
    let out = dir.join(format!("{id}.{}", target.to_lowercase()));
    shelfmark_convert::epub_to_azw3(&src, &out, &meta, cover.as_deref())
        .map_err(|err| format!("Could not convert {source} to {target}: {err}"))?;
    let added = lib.add_format(id, &out).map_err(e);
    let _ = std::fs::remove_file(&out);
    added?;
    Ok(target.clone())
}

fn kindle_thumbnail(device: &Device, cover: Option<PathBuf>, meta: &Metadata) {
    let (Some(cover), Some(uuid)) = (cover, meta.uuid.as_deref()) else {
        return;
    };
    let dir = Path::new(&device.root).join("system").join("thumbnails");
    if !dir.is_dir() || !uuid.chars().all(|c| c.is_ascii_alphanumeric() || c == '-') {
        return;
    }
    let Some(img) = std::fs::read(&cover)
        .ok()
        .and_then(|bytes| shelfmark_library::decode_image(&bytes).ok())
    else {
        return;
    };
    let thumb = img.thumbnail(330, 470).to_rgb8();
    let _ = thumb.save_with_format(
        dir.join(format!("thumbnail_{uuid}_EBOK_portrait.jpg")),
        image::ImageFormat::Jpeg,
    );
}

pub fn send_to_device(
    state: &AppState,
    device_id: String,
    ids: Vec<BookId>,
) -> R<Vec<SendOutcome>> {
    let device = device(state, &device_id)?;
    let open = state.current()?;
    let lib = &open.library;
    Ok(ids
        .into_iter()
        .map(|id| {
            let mut converted = false;
            let result = (|| {
                let book = lib.get_book(id).map_err(e)?;
                let direct = device
                    .supported_formats
                    .iter()
                    .find(|f| {
                        book.summary
                            .formats
                            .iter()
                            .any(|b| b.eq_ignore_ascii_case(f))
                    })
                    .cloned();
                let format = match direct {
                    Some(format) => format,
                    None => {
                        let format = convert_for_device(state, &open, &device, &book)?;
                        converted = true;
                        format
                    }
                };
                let path = lib.format_path(id, &format).map_err(e)?;
                let meta = lib.metadata(id).map_err(e)?;
                let sent =
                    shelfmark_devices::send_book(&device, &path, &meta, &format).map_err(e)?;
                if converted && device.kind == DeviceKind::Kindle {
                    kindle_thumbnail(&device, lib.cover_path(id).ok().flatten(), &meta);
                }
                Ok(sent)
            })();
            SendOutcome {
                book_id: id,
                book: result.as_ref().ok().cloned(),
                converted,
                error: result.err(),
            }
        })
        .collect())
}

pub fn delete_device_book(state: &AppState, device_id: String, path: String) -> R<()> {
    let device = device(state, &device_id)?;
    shelfmark_devices::delete_book(&device, Path::new(&path)).map_err(e)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn only_files_inside_the_device_root_count_as_on_the_device() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("device");
        std::fs::create_dir_all(root.join("books")).unwrap();
        std::fs::write(root.join("books").join("inside.epub"), b"x").unwrap();
        std::fs::write(dir.path().join("outside.epub"), b"x").unwrap();
        let canonical = std::fs::canonicalize(&root).unwrap();
        let root_ok = canonical.as_path();

        assert!(on_device(root_ok, &root.join("books").join("inside.epub")));
        assert!(on_device(
            root_ok,
            &root
                .join("books")
                .join("..")
                .join("books")
                .join("inside.epub")
        ));
        assert!(!on_device(root_ok, &root.join("..").join("outside.epub")));
        assert!(!on_device(
            root_ok,
            &root
                .join("books")
                .join("..")
                .join("..")
                .join("outside.epub")
        ));
        assert!(!on_device(root_ok, &root.join("missing.epub")));
    }

    #[cfg(unix)]
    #[test]
    fn a_link_on_the_device_to_a_file_elsewhere_is_not_on_the_device() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("device");
        std::fs::create_dir_all(&root).unwrap();
        std::fs::write(dir.path().join("outside.epub"), b"x").unwrap();
        std::os::unix::fs::symlink(dir.path().join("outside.epub"), root.join("link.epub"))
            .unwrap();
        let canonical = std::fs::canonicalize(&root).unwrap();
        assert!(!on_device(&canonical, &root.join("link.epub")));
    }

    #[test]
    fn without_canonical_paths_only_plain_paths_below_the_root_count() {
        let dir = tempfile::tempdir().unwrap();
        let root = dir.path().join("device");
        std::fs::create_dir_all(root.join("books")).unwrap();
        std::fs::write(root.join("books").join("inside.epub"), b"x").unwrap();
        std::fs::write(dir.path().join("outside.epub"), b"x").unwrap();

        assert!(plainly_under(
            &root,
            &root.join("books").join("inside.epub")
        ));
        assert!(!plainly_under(&root, &root));
        assert!(!plainly_under(&root, &root.join("missing.epub")));
        assert!(!plainly_under(&root, &dir.path().join("outside.epub")));
        assert!(!plainly_under(
            &root,
            &root
                .join("books")
                .join("..")
                .join("books")
                .join("inside.epub")
        ));
        assert!(!plainly_under(&root, &root.join("..").join("outside.epub")));
        #[cfg(unix)]
        {
            std::os::unix::fs::symlink(dir.path().join("outside.epub"), root.join("link.epub"))
                .unwrap();
            std::os::unix::fs::symlink(dir.path(), root.join("up")).unwrap();
            assert!(!plainly_under(&root, &root.join("link.epub")));
            assert!(!plainly_under(&root, &root.join("up").join("outside.epub")));
        }
    }
}
