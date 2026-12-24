use std::path::Path;
use std::sync::{Mutex, PoisonError};

use image::RgbImage;
use oar_ocr::core::inference::set_ort_environment;
use oar_ocr::domain::TextRegion;
use oar_ocr::domain::structure::LayoutElementType;
use oar_ocr::oarocr::{OARStructure, OARStructureBuilder};
use oar_ocr::predictors::TextDetectionConfig;
use oar_ocr::processors::BoundingBox;

use crate::look::{look, paper};
use crate::text::{Area, Kind, Line, Place, Rect, Scan, stitched};
use crate::unread::unread;
use crate::{Error, Result, files, pictures};

const DETECTION_SIDE: u32 = 1600;

static STARTED: Mutex<bool> = Mutex::new(false);

pub struct Engine(OARStructure);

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

fn start(dir: &Path) -> Result<()> {
    let mut started = STARTED.lock().unwrap_or_else(PoisonError::into_inner);
    if *started {
        return Ok(());
    }
    let runtime = files::runtime()
        .ok_or_else(|| Error::Runtime("there is no build for this computer".to_string()))?;
    ort::init_from(dir.join(runtime))
        .map_err(|err| Error::Runtime(hint(err.to_string())))?
        .with_telemetry(false)
        .build()
        .and_then(set_ort_environment)
        .map_err(|err| Error::Runtime(err.to_string()))?;
    *started = true;
    Ok(())
}

impl Engine {
    pub fn load(dir: &Path) -> Result<Self> {
        start(dir)?;
        OARStructureBuilder::new(dir.join(files::LAYOUT))
            .layout_model_name("PP-DocLayoutV4")
            .with_ocr(
                dir.join(files::DETECTION),
                dir.join(files::RECOGNITION),
                dir.join(files::CHARACTERS),
            )
            .text_detection_config(TextDetectionConfig {
                max_side_len: Some(DETECTION_SIDE),
                ..Default::default()
            })
            .build()
            .map(Engine)
            .map_err(|err| Error::Ocr(err.to_string()))
    }

    pub(crate) fn read(&self, image: &RgbImage) -> Result<Scan> {
        let result = self
            .0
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
        let areas: Vec<Area> = elements
            .iter()
            .map(|element| Area {
                rect: rect(&element.bbox),
                kind: kind(&element.element_type),
                ordered: element.order_index.is_some(),
            })
            .collect();
        let mut lines: Vec<Line> = stitched(lines)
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
        let paper = paper(image);
        let pictures = pictures::find(image, paper, &mut lines, &areas)?;
        Ok(Scan {
            unread: unread(image, &lines, &areas, &pictures),
            pictures,
            areas,
            lines,
            paper,
            skew: skew(&regions),
            width: image.width() as f32,
            height: image.height() as f32,
        })
    }
}
