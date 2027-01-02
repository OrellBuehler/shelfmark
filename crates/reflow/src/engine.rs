use std::collections::HashSet;
use std::path::{Path, PathBuf};
use std::sync::{Mutex, OnceLock, PoisonError};

use image::RgbImage;
use oar_ocr::core::inference::set_ort_environment;
use oar_ocr::domain::TextRegion;
use oar_ocr::domain::structure::LayoutElementType;
use oar_ocr::oarocr::{OARStructure, OARStructureBuilder};
use oar_ocr::predictors::TextDetectionConfig;
use oar_ocr::processors::BoundingBox;
use ort::environment::Environment;

use crate::digital::Text;
use crate::look::{look, paper};
use crate::text::{Area, Kind, Line, Place, Rect, Scan, stitched};
use crate::unread::unread;
use crate::{Error, Result, files, pictures};

const DETECTION_SIDE: u32 = 1600;
const CHECKED_PAGES: usize = 5;
const CHECKED_WORDS: usize = 40;

static STARTED: Mutex<Option<Environment>> = Mutex::new(None);

pub struct Engine {
    dir: PathBuf,
    layout: OnceLock<OARStructure>,
    full: OnceLock<OARStructure>,
}

#[derive(Default)]
pub(crate) struct Trust {
    pages: usize,
    words: usize,
    right: usize,
}

struct Read {
    lines: Vec<Line>,
    areas: Vec<Area>,
    skew: f32,
}

fn rect(points: &BoundingBox) -> Rect {
    let (x0, y0, x1, y1) = points.aabb();
    Rect { x0, y0, x1, y1 }
}

fn kind(element: &LayoutElementType) -> Kind {
    match element {
        LayoutElementType::DocTitle | LayoutElementType::ParagraphTitle => Kind::Heading,
        LayoutElementType::Number => Kind::Number,
        LayoutElementType::Header | LayoutElementType::Footer => Kind::Running,
        LayoutElementType::Table => Kind::Table,
        LayoutElementType::Footnote => Kind::Note,
        LayoutElementType::FigureTitle
        | LayoutElementType::ChartTitle
        | LayoutElementType::FigureTableChartTitle => Kind::Caption,
        LayoutElementType::Chart => Kind::Chart,
        other if other.is_visual() || other.is_header() => Kind::Picture,
        LayoutElementType::FooterImage | LayoutElementType::Seal => Kind::Picture,
        _ => Kind::Text,
    }
}

fn skew(regions: &[TextRegion]) -> f32 {
    let mut slopes: Vec<f32> = regions
        .iter()
        .filter_map(|region| {
            let points = &region.bounding_box.points;
            let (left, right) = (points.first()?, points.get(1)?);
            let (width, height) = (right.x - left.x, points.get(2)?.y - right.y);
            (width > height.abs() * 5.0).then(|| (right.y - left.y) / width)
        })
        .collect();
    let half = slopes.len() / 2;
    match slopes.is_empty() {
        true => 0.0,
        false => *slopes.select_nth_unstable_by(half, f32::total_cmp).1,
    }
}

fn hint(message: String) -> String {
    if cfg!(windows) {
        format!(
            "{message}. If the Microsoft Visual C++ Redistributable is missing, install it from https://aka.ms/vs/17/release/vc_redist.x64.exe and try again"
        )
    } else {
        message
    }
}

pub fn start(dir: &Path) -> Result<Environment> {
    let mut started = STARTED.lock().unwrap_or_else(PoisonError::into_inner);
    if let Some(environment) = &*started {
        return Ok(environment.clone());
    }
    let runtime = files::runtime()
        .ok_or_else(|| Error::Runtime("there is no build for this computer".to_string()))?;
    let failed = |err: ort::Error| Error::Runtime(err.to_string());
    let environment = ort::init_from(dir.join(runtime.name))
        .map_err(|err| Error::Runtime(hint(err.to_string())))?
        .with_telemetry(false)
        .build()
        .map_err(failed)?;
    set_ort_environment(environment.clone()).map_err(failed)?;
    Ok(started.insert(environment).clone())
}

fn latin(lines: &[Line]) -> impl Iterator<Item = String> {
    let words = lines.iter().flat_map(|line| &line.words);
    words
        .filter(|word| word.text.len() > 2 && word.text.is_ascii())
        .map(|word| {
            let text = word.text.chars().filter(char::is_ascii_alphanumeric);
            text.collect::<String>().to_lowercase()
        })
}

fn missed(lines: &[Line], areas: &[Area]) -> bool {
    let shown = |area: &Area| {
        let mut centers = lines.iter().map(|line| line.rect.center());
        area.kind.is_picture() || centers.any(|center| area.rect.contains(center))
    };
    !areas.iter().all(shown)
}

pub(crate) fn settle(areas: &mut [Area], text: &Text) {
    let shown = |area: &&mut Area| area.kind == Kind::Table || area.kind.is_picture();
    for area in areas.iter_mut().filter(shown) {
        let inside = |&&point: &&(f32, f32)| area.rect.contains(point);
        let turned = text.turned.iter().filter(inside).count();
        let words = text.lines.iter().flat_map(|line| &line.words);
        let level = words.filter(|word| area.rect.contains((word.x0, word.base)));
        if turned > level.map(|word| word.text.chars().count()).sum() {
            area.kind = Kind::Chart;
        }
    }
}

impl Engine {
    pub fn load(dir: &Path) -> Result<Self> {
        start(dir)?;
        Ok(Engine {
            dir: dir.to_path_buf(),
            layout: OnceLock::new(),
            full: OnceLock::new(),
        })
    }

    fn part(&self, full: bool) -> Result<&OARStructure> {
        let part = if full { &self.full } else { &self.layout };
        if let Some(part) = part.get() {
            return Ok(part);
        }
        let mut builder = OARStructureBuilder::new(self.dir.join(files::LAYOUT))
            .layout_model_name("PP-DocLayoutV4");
        if full {
            builder = builder
                .with_ocr(
                    self.dir.join(files::DETECTION),
                    self.dir.join(files::RECOGNITION),
                    self.dir.join(files::CHARACTERS),
                )
                .text_detection_config(TextDetectionConfig {
                    max_side_len: Some(DETECTION_SIDE),
                    ..Default::default()
                });
        }
        let made = builder.build().map_err(|err| Error::Ocr(err.to_string()))?;
        Ok(part.get_or_init(|| made))
    }

    fn see(&self, image: &RgbImage, full: bool) -> Result<Read> {
        let result = self
            .part(full)?
            .predict_image(image)
            .map_err(|err| Error::Ocr(err.to_string()))?;
        let mut elements = result.layout_elements;
        elements.sort_by_key(|element| element.order_index.unwrap_or(u32::MAX));
        let regions = result.text_regions.unwrap_or_default();
        let lines = regions
            .iter()
            .filter_map(|region| {
                let text = region.text.as_deref()?.trim();
                let confidence = region.confidence.unwrap_or(0.0);
                let line = (rect(&region.bounding_box), text.to_string(), confidence);
                (!text.is_empty()).then_some(line)
            })
            .collect();
        let areas = elements
            .iter()
            .map(|element| Area {
                rect: rect(&element.bbox),
                kind: kind(&element.element_type),
                ordered: element.order_index.is_some(),
            })
            .collect();
        let lines = stitched(lines)
            .into_iter()
            .map(|(rect, text, confidence)| {
                let look = look(image, &rect, &text);
                Line {
                    rect,
                    words: look.words,
                    paper: look.paper,
                    confidence,
                    place: Place::Text,
                }
            })
            .collect();
        Ok(Read {
            lines,
            areas,
            skew: skew(&regions),
        })
    }

    pub(crate) fn trusts(&self, trust: &mut Trust, image: &RgbImage, text: &Text) -> Result<bool> {
        let open = trust.pages < CHECKED_PAGES && trust.words < CHECKED_WORDS;
        if open && !text.lines.is_empty() {
            let seen = self.see(image, true)?.lines;
            let seen: HashSet<String> = latin(&seen).filter(|word| !word.is_empty()).collect();
            trust.pages += 1;
            for word in latin(&text.lines) {
                trust.words += 1;
                trust.right += usize::from(seen.contains(&word));
            }
        }
        Ok(trust.right * 2 >= trust.words)
    }

    pub(crate) fn read(&self, image: &RgbImage, text: Text) -> Result<Scan> {
        let paper = paper(image);
        let scan = |mut read: Read| -> Result<Scan> {
            let pictures = pictures::find(image, paper, &mut read.lines, &read.areas)?;
            Ok(Scan {
                unread: unread(image, &read.lines, &read.areas, &pictures),
                pictures,
                areas: read.areas,
                lines: read.lines,
                paper,
                skew: read.skew,
                width: image.width() as f32,
                height: image.height() as f32,
            })
        };
        if text.lines.is_empty() {
            return scan(self.see(image, true)?);
        }
        let mut seen = self.see(image, false)?;
        settle(&mut seen.areas, &text);
        let found = scan(Read {
            lines: text.lines.clone(),
            ..seen
        })?;
        if !text.missing && found.unread.is_empty() && !missed(&text.lines, &found.areas) {
            return Ok(found);
        }
        let mut seen = self.see(image, true)?;
        settle(&mut seen.areas, &text);
        let own = |line: &Line| {
            let covers = |other: &Line| {
                other.rect.contains(line.rect.center()) || line.rect.contains(other.rect.center())
            };
            text.lines.iter().any(covers)
        };
        seen.lines.retain(|line| !own(line));
        seen.lines.extend(text.lines);
        seen.skew = 0.0;
        scan(seen)
    }
}
