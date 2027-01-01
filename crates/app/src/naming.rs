use std::sync::Arc;

use schemars::JsonSchema;
use serde::Serialize;
use shelfmark_audio::rename::{self, Pass};
use shelfmark_audio::{AudioStore, LoftyReader};
use shelfmark_library::Library;
use shelfmark_model::AudioRoot;
use shelfmark_model::naming::{NameKind, Template};

use crate::audio::usable;
use crate::jobs::{End, Job};
use crate::state::{AppState, OpenLibrary};
use crate::{R, e};

const EBOOK_TEMPLATE: &str = "ebook_names";
const SAMPLES: usize = 4;
const LISTED: usize = 300;
const NO_LOCATION: &str = "No audiobook location uses these names yet. Turn it on for a location first.";

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct Naming {
    ebooks: Option<String>,
    audiobooks: Option<String>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NamedFile {
    title: String,
    from: String,
    to: String,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NamePreview {
    problem: Option<String>,
    samples: Vec<NamedFile>,
}

#[derive(Serialize, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct NotRenamed {
    title: String,
    path: String,
    message: String,
}

#[derive(Serialize, Default, JsonSchema)]
#[serde(rename_all = "camelCase")]
pub struct RenameSummary {
    total: u32,
    renamed: u32,
    files: Vec<NamedFile>,
    skipped: u32,
    problems: Vec<NotRenamed>,
    cancelled: bool,
}

impl RenameSummary {
    fn add(&mut self, title: String, from: String, to: String, problem: Option<String>) {
        match problem {
            Some(message) => {
                self.skipped += 1;
                if self.problems.len() < LISTED {
                    self.problems.push(NotRenamed {
                        title,
                        path: from,
                        message,
                    });
                }
            }
            None => {
                self.renamed += 1;
                if self.files.len() < LISTED {
                    self.files.push(NamedFile { title, from, to });
                }
            }
        }
    }
}

pub fn load(library: &Library, audio: &AudioStore) -> R<()> {
    let source = audio.setting(EBOOK_TEMPLATE).map_err(e)?;
    library.set_template(source.and_then(|s| Template::parse(&s, NameKind::Ebooks).ok()));
    Ok(())
}

pub fn naming(state: &AppState) -> R<Naming> {
    let open = state.current()?;
    Ok(Naming {
        ebooks: open.audio.setting(EBOOK_TEMPLATE).map_err(e)?,
        audiobooks: open
            .audio
            .template()
            .map_err(e)?
            .map(|t| t.source().to_string()),
    })
}

fn parsed(kind: NameKind, template: Option<String>) -> R<Option<Template>> {
    template.map(|t| Template::parse(&t, kind)).transpose()
}

pub fn naming_preview(
    state: &AppState,
    kind: NameKind,
    template: Option<String>,
) -> R<NamePreview> {
    let open = state.current()?;
    let template = match parsed(kind, template) {
        Ok(template) => template,
        Err(problem) => {
            return Ok(NamePreview {
                problem: Some(problem),
                samples: Vec::new(),
            });
        }
    };
    let mut samples: Vec<NamedFile> = match (kind, &template) {
        (NameKind::Ebooks, template) => open
            .library
            .name_samples(template.as_ref(), SAMPLES)
            .map_err(e)?
            .into_iter()
            .map(|r| NamedFile {
                title: r.title,
                from: r.from,
                to: r.to,
            })
            .collect(),
        (NameKind::Audiobooks, Some(template)) => rename::samples(&open.audio, template, SAMPLES)
            .map_err(e)?
            .into_iter()
            .map(|r| NamedFile {
                title: r.title,
                from: r.from,
                to: r.to,
            })
            .collect(),
        (NameKind::Audiobooks, None) => Vec::new(),
    };
    if samples.is_empty()
        && let Some(template) = &template
    {
        let (title, to) = template.example();
        samples.push(NamedFile {
            title,
            from: String::new(),
            to,
        });
    }
    Ok(NamePreview {
        problem: None,
        samples,
    })
}

pub fn naming_set(state: &AppState, kind: NameKind, template: Option<String>) -> R<Naming> {
    let open = state.current()?;
    let template = parsed(kind, template)?;
    match kind {
        NameKind::Ebooks => {
            open.audio
                .set_setting(EBOOK_TEMPLATE, template.as_ref().map(Template::source))
                .map_err(e)?;
            open.library.set_template(template);
        }
        NameKind::Audiobooks => open.audio.set_template(template.as_ref()).map_err(e)?,
    }
    naming(state)
}

fn roots(state: &AppState, open: &OpenLibrary) -> R<Vec<AudioRoot>> {
    let mut roots = Vec::new();
    for root in open.audio.roots().map_err(e)? {
        if root.enabled && rename::template_for(&open.audio, &root).map_err(e)?.is_some() {
            usable(state, &open.audio, &root)?;
            roots.push(root);
        }
    }
    if roots.is_empty() {
        return Err(NO_LOCATION.into());
    }
    Ok(roots)
}

pub fn rename_files(state: &AppState, kind: NameKind, check: bool) -> R<Job<RenameSummary>> {
    let open: Arc<OpenLibrary> = state.current()?;
    let phase = if check { "checking" } else { "renaming" };
    match kind {
        NameKind::Ebooks => Ok(Box::new(move |reporter, cancel| {
            let result = open.library.rename_books(check, cancel, &|done, total, title| {
                reporter.progress(phase, done as u64, total as u64, Some(title.to_string()));
            });
            let found = match result {
                Ok(found) => found,
                Err(err) => return End::Failed(err.to_string()),
            };
            let mut summary = RenameSummary {
                total: found.total as u32,
                cancelled: found.cancelled,
                ..Default::default()
            };
            for r in found.renames {
                summary.add(r.title, r.from, r.to, r.problem);
            }
            ended(summary)
        })),
        NameKind::Audiobooks => {
            let roots = roots(state, &open)?;
            Ok(Box::new(move |reporter, cancel| {
                let pass = if check { Pass::Check } else { Pass::Rename };
                let mut summary = RenameSummary::default();
                for root in roots {
                    let result = rename::run(
                        &open.audio,
                        root.id,
                        pass,
                        &LoftyReader,
                        cancel,
                        &|done, total, title| {
                            reporter.progress(
                                phase,
                                done as u64,
                                total as u64,
                                Some(title.to_string()),
                            );
                        },
                    );
                    match result {
                        Ok(found) => {
                            summary.total += found.total as u32;
                            summary.cancelled |= found.cancelled;
                            for r in found.renames {
                                summary.add(r.title, r.from, r.to, r.problem);
                            }
                        }
                        Err(shelfmark_audio::Error::Cancelled) => summary.cancelled = true,
                        Err(err) => {
                            let path = open.audio.root_dir(&root).to_string_lossy().into_owned();
                            let title = root.label.unwrap_or_else(|| path.clone());
                            summary.add(title, path, String::new(), Some(err.to_string()));
                        }
                    }
                    if summary.cancelled {
                        break;
                    }
                }
                ended(summary)
            }))
        }
    }
}

fn ended(summary: RenameSummary) -> End<RenameSummary> {
    if summary.cancelled && summary.renamed == 0 {
        End::Cancelled
    } else {
        End::Done(summary)
    }
}
