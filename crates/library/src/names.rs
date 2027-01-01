use std::path::PathBuf;
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use chrono::Datelike;
use shelfmark_model::BookId;
use shelfmark_model::naming::{Limit, Template, Token, Values, clean};

use crate::error::Result;
use crate::record::Record;
use crate::text::{self, PathRules};
use crate::{Library, commit_paths};

#[derive(Clone, Debug, PartialEq)]
pub struct Rename {
    pub id: BookId,
    pub title: String,
    pub from: String,
    pub to: String,
    pub problem: Option<String>,
}

#[derive(Clone, Debug, Default, PartialEq)]
pub struct Renames {
    pub total: usize,
    pub renames: Vec<Rename>,
    pub cancelled: bool,
}

pub fn extlen<'a>(formats: impl Iterator<Item = &'a str>) -> usize {
    formats.map(str::len).max().map_or(10, |l| l + 1)
}

fn values(rec: &Record) -> Values {
    let mut v = Values::default();
    v.text(Token::Title, Some(&rec.title));
    v.text(Token::TitleSort, Some(&rec.sort));
    v.names(Token::Author, Token::Authors, &rec.authors);
    v.text(Token::AuthorSort, Some(&rec.author_sort));
    v.text(Token::Publisher, rec.publisher.as_deref());
    v.text(Token::Language, rec.languages.first().map(String::as_str));
    if let Some(series) = &rec.series {
        v.text(Token::Series, Some(series));
        v.number(Token::SeriesIndex, Some(rec.series_index));
    }
    if let Some(date) = &rec.pubdate {
        v.text(Token::Year, Some(&date.year().to_string()));
    }
    let isbn = rec.identifiers.iter().find(|(kind, _)| kind == "isbn");
    v.text(Token::Isbn, isbn.map(|(_, value)| value.as_str()));
    v.map_text(|text| clean(&deunicode::deunicode(text)));
    v
}

pub fn from_template(template: &Template, rules: PathRules, rec: &Record) -> (String, String) {
    let limit = Limit {
        chars: if rules.windows { 70 } else { 100 },
        bytes: 200,
    };
    template.ebook(rec.id, &values(rec), limit)
}

fn names(template: Option<&Template>, rules: PathRules, rec: &Record) -> (String, String) {
    match template {
        Some(template) => from_template(template, rules, rec),
        None => {
            let author = rec.authors.first().map_or("Unknown", String::as_str);
            let extlen = extlen(rec.formats.iter().map(|f| f.format.as_str()));
            (
                text::construct_path_name(rules.limit, rec.id, &rec.title, author),
                text::construct_file_name(rules, &rec.title, author, extlen),
            )
        }
    }
}

fn change(template: Option<&Template>, rules: PathRules, rec: &Record) -> Rename {
    let (path, name) = names(template, rules, rec);
    let other = rec.formats.iter().find(|f| f.name != name);
    let (from, to) = match other.or(rec.formats.first()) {
        Some(f) => {
            let ext = f.format.to_lowercase();
            (
                format!("{}/{}.{ext}", rec.path, f.name),
                format!("{path}/{name}.{ext}"),
            )
        }
        None => (rec.path.clone(), path),
    };
    Rename {
        id: rec.id,
        title: rec.title.clone(),
        from,
        to,
        problem: None,
    }
}

impl Library {
    pub fn set_template(&self, template: Option<Template>) {
        *self.template.write().unwrap_or_else(|e| e.into_inner()) = template.map(Arc::new);
    }

    pub(crate) fn template(&self) -> Option<Arc<Template>> {
        self.template
            .read()
            .unwrap_or_else(|e| e.into_inner())
            .clone()
    }

    pub fn name_samples(&self, template: Option<&Template>, count: usize) -> Result<Vec<Rename>> {
        let conn = self.conn();
        let (recs, _) = self.snapshot(&conn, false)?;
        let mut picked: Vec<&Record> = Vec::new();
        let newest = || recs.iter().rev().filter(|r| !r.formats.is_empty());
        let wanted: [&dyn Fn(&Record) -> bool; 4] = [
            &|r| r.series.is_some(),
            &|r| r.series.is_none(),
            &|r| r.authors.len() > 1,
            &|_| true,
        ];
        while picked.len() < count {
            let before = picked.len();
            for wanted in wanted {
                let new = |r: &&Record| wanted(r) && !picked.iter().any(|p| p.id == r.id);
                if let Some(rec) = newest().find(new) {
                    picked.push(rec);
                }
            }
            if picked.len() == before {
                break;
            }
        }
        picked.truncate(count);
        Ok(picked
            .into_iter()
            .map(|rec| change(template, self.rules, rec))
            .collect())
    }

    pub fn rename_books(
        &self,
        check: bool,
        cancel: &AtomicBool,
        progress: &dyn Fn(usize, usize, &str),
    ) -> Result<Renames> {
        let template = self.template();
        let recs = {
            let conn = self.conn();
            self.snapshot(&conn, false)?.0
        };
        let mut out = Renames {
            total: recs.len(),
            ..Default::default()
        };
        let _inv = (!check).then(|| self.invalidating());
        for (i, rec) in recs.iter().enumerate() {
            if cancel.load(Ordering::Relaxed) {
                out.cancelled = true;
                break;
            }
            let mut rename = change(template.as_deref(), self.rules, rec);
            if rename.from == rename.to || rec.path.is_empty() {
                continue;
            }
            progress(i, recs.len(), &rec.title);
            let dir: PathBuf = self.ctx().join(&rec.path);
            if !dir.is_dir() {
                rename.problem = Some(format!("Its folder is missing: {}", rec.path));
            } else if !check {
                rename.problem = self.rename_book(rec.id).err().map(|e| e.to_string());
            }
            out.renames.push(rename);
        }
        Ok(out)
    }

    fn rename_book(&self, id: BookId) -> Result<()> {
        let ctx = self.ctx();
        let mut conn = self.conn();
        let tx = conn.transaction_with_behavior(rusqlite::TransactionBehavior::Immediate)?;
        commit_paths(&ctx, tx, &[id])
    }
}
