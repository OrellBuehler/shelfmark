use blitz_dom::{Attribute, BaseDocument, CopyStyleGetters, NodeId, local_name};
use kurbo::{BezPath, Insets, PathEl, Point, Rect, Vec2};
use style::properties::ComputedValues;
use style::values::computed::basic_shape::{BasicShape, ClipPath, ShapeRadius};
use style::values::computed::{BorderCornerRadius, Float, Length, LengthPercentage};
use style::values::generics::basic_shape::{GenericBasicShape, ShapeBox, ShapeGeometryBox};
use style::values::generics::position::GenericPositionOrAuto;

use crate::book::Book;
use crate::container;
use crate::fixes::{all, custom, element, name};
use crate::pictures;
use crate::settings::Screen;

const SLICE: f64 = 4.0;
const SLICES: f64 = 100.0;

pub struct Shaped {
    node: NodeId,
    probe: NodeId,
    left: bool,
    value: String,
    threshold: f32,
}

pub fn find(doc: &mut BaseDocument) -> Vec<Shaped> {
    let mut found = Vec::new();
    for node in all(doc, "body *") {
        let Some(styles) = doc.get_node(node).and_then(|node| node.primary_styles()) else {
            continue;
        };
        let left = match styles.clone_float() {
            Float::None => continue,
            Float::Left => true,
            Float::Right => false,
            side => (side == Float::InlineStart) == styles.writing_mode.is_bidi_ltr(),
        };
        let Some(value) = custom(&styles, "shape-outside").filter(|value| value != "none") else {
            continue;
        };
        let margin = custom(&styles, "shape-margin").unwrap_or_default();
        let threshold = custom(&styles, "shape-image-threshold")
            .and_then(|value| match value.strip_suffix('%') {
                Some(percent) => percent.parse::<f32>().ok().map(|value| value / 100.0),
                None => value.parse().ok(),
            })
            .unwrap_or(0.0);
        let size = styles.get_font().font_size.computed_size().px();
        found.push((
            node,
            left,
            value.clone(),
            threshold,
            format!("display:none;font-size:{size}px;clip-path:{value};text-indent:{margin}"),
        ));
    }
    let mut mutator = doc.mutate();
    found
        .into_iter()
        .map(|(node, left, value, threshold, style)| {
            let style = Attribute {
                name: name("style"),
                value: style,
            };
            let probe = mutator.create_element(element("shape-probe"), vec![style]);
            mutator.insert_nodes_before(node, &[probe]);
            Shaped {
                node,
                probe,
                left,
                value,
                threshold,
            }
        })
        .collect()
}

fn px(value: &LengthPercentage, whole: f64) -> f64 {
    value.resolve(Length::new(whole as f32)).px() as f64
}

fn line(points: &mut Vec<Point>, from: Point, to: Point) {
    let steps = from.distance(to).ceil().clamp(1.0, 5000.0) as usize;
    points.extend((0..=steps).map(|step| from.lerp(to, step as f64 / steps as f64)));
}

fn arc(points: &mut Vec<Point>, center: Point, radii: Vec2, from: f64) {
    let steps = (radii.x.max(radii.y) * 1.6).ceil().clamp(1.0, 5000.0) as usize;
    points.extend((0..=steps).map(|step| {
        let (sin, cos) = (from + step as f64 / steps as f64 * std::f64::consts::FRAC_PI_2).sin_cos();
        center + Vec2::new(cos * radii.x, sin * radii.y)
    }));
}

fn rounded(area: Rect, corners: [Vec2; 4]) -> Vec<Point> {
    let fit = |whole: f64, a: f64, b: f64| if a + b > whole { whole / (a + b) } else { 1.0 };
    let [a, b, c, d] = corners;
    let scale = fit(area.width(), a.x, b.x)
        .min(fit(area.width(), c.x, d.x))
        .min(fit(area.height(), a.y, d.y))
        .min(fit(area.height(), b.y, c.y));
    let [a, b, c, d] = corners.map(|radii| radii * scale);
    let mut points = Vec::new();
    let quarter = std::f64::consts::FRAC_PI_2;
    arc(&mut points, Point::new(area.x0 + a.x, area.y0 + a.y), a, 2.0 * quarter);
    arc(&mut points, Point::new(area.x1 - b.x, area.y0 + b.y), b, 3.0 * quarter);
    arc(&mut points, Point::new(area.x1 - c.x, area.y1 - c.y), c, 0.0);
    arc(&mut points, Point::new(area.x0 + d.x, area.y1 - d.y), d, quarter);
    closed(&points)
}

fn closed(corners: &[Point]) -> Vec<Point> {
    let mut points = Vec::new();
    for (index, from) in corners.iter().enumerate() {
        line(&mut points, *from, corners[(index + 1) % corners.len()]);
    }
    points
}

fn along(path: &BezPath) -> Vec<Point> {
    let mut points = Vec::new();
    let mut start = Point::ZERO;
    let mut last = Point::ZERO;
    kurbo::flatten(path, 0.25, |part| match part {
        PathEl::MoveTo(to) => {
            start = to;
            last = to;
        }
        PathEl::LineTo(to) => {
            line(&mut points, last, to);
            last = to;
        }
        _ => {
            line(&mut points, last, start);
            last = start;
        }
    });
    points
}

fn radius(radius: &ShapeRadius, center: f64, whole: f64, percent: f64, other: (f64, f64)) -> f64 {
    let sides = [center.abs(), (whole - center).abs()];
    let others = [other.0.abs(), (other.1 - other.0).abs()];
    let near = |sides: [f64; 2]| sides[0].min(sides[1]);
    let far = |sides: [f64; 2]| sides[0].max(sides[1]);
    match radius {
        ShapeRadius::Length(length) => px(&length.0, percent),
        ShapeRadius::ClosestSide => near(sides).min(near(others)),
        ShapeRadius::FarthestSide => far(sides).max(far(others)),
        ShapeRadius::ClosestCorner => near(sides).hypot(near(others)),
        ShapeRadius::FarthestCorner => far(sides).hypot(far(others)),
    }
}

fn corner(radius: &BorderCornerRadius, area: Rect) -> Vec2 {
    let size = &radius.0;
    Vec2::new(px(&size.width.0, area.width()), px(&size.height.0, area.height()))
}

fn outline(shape: &BasicShape, area: Rect, value: &str) -> Option<Vec<Point>> {
    let (width, height) = (area.width(), area.height());
    let center = |position: &GenericPositionOrAuto<_>| match position {
        GenericPositionOrAuto::Auto => Vec2::new(width / 2.0, height / 2.0),
        GenericPositionOrAuto::Position(at) => {
            let at: &style::values::computed::Position = at;
            Vec2::new(px(&at.horizontal, width), px(&at.vertical, height))
        }
    };
    let ellipse = |at: Vec2, radii: Vec2| {
        let at = area.origin() + at;
        rounded(Rect::from_center_size(at, (radii.x * 2.0, radii.y * 2.0)), [radii; 4])
    };
    match shape {
        GenericBasicShape::Circle(circle) => {
            let at = center(&circle.position);
            let whole = width.hypot(height) / std::f64::consts::SQRT_2;
            let radius = radius(&circle.radius, at.x, width, whole, (at.y, height));
            Some(ellipse(at, Vec2::new(radius, radius)))
        }
        GenericBasicShape::Ellipse(shape) => {
            let at = center(&shape.position);
            let own = |radius: &ShapeRadius, at: f64, whole: f64| match radius {
                ShapeRadius::Length(length) => px(&length.0, whole),
                ShapeRadius::ClosestSide | ShapeRadius::ClosestCorner => at.abs().min((whole - at).abs()),
                _ => at.abs().max((whole - at).abs()),
            };
            let radii = Vec2::new(
                own(&shape.semiaxis_x, at.x, width),
                own(&shape.semiaxis_y, at.y, height),
            );
            Some(ellipse(at, radii))
        }
        GenericBasicShape::Polygon(polygon) => {
            let corners: Vec<Point> = polygon
                .coordinates
                .iter()
                .map(|at| area.origin() + Vec2::new(px(&at.0, width), px(&at.1, height)))
                .collect();
            Some(closed(&corners))
        }
        GenericBasicShape::Rect(inset) => {
            let side = &inset.rect;
            let inner = Rect::new(
                area.x0 + px(&side.3, width),
                area.y0 + px(&side.0, height),
                area.x1 - px(&side.1, width),
                area.y1 - px(&side.2, height),
            );
            let round = &inset.round;
            let corners = [
                &round.top_left,
                &round.top_right,
                &round.bottom_right,
                &round.bottom_left,
            ]
            .map(|radius| corner(radius, area));
            (inner.x0 <= inner.x1 && inner.y0 <= inner.y1).then(|| rounded(inner, corners))
        }
        GenericBasicShape::PathOrShape(_) => {
            let data = value.split(['"', '\'']).nth(1)?;
            let mut path = BezPath::from_svg(data).ok()?;
            path.apply_affine(kurbo::Affine::translate(area.origin().to_vec2()));
            Some(along(&path))
        }
    }
}

fn picture(doc: &BaseDocument, book: &Book, screen: Screen, shaped: &Shaped, area: Rect) -> Option<Vec<Point>> {
    let base = container::path(doc.base_url()).unwrap_or_default();
    let read = |href: &str| {
        let path = container::path(&container::resolve(&base, href)?)?;
        book.container.read(&book.package.replacement(path)).ok()
    };
    let href = shaped.value.strip_prefix("url(")?.split(')').next()?;
    let own = || read(doc.get_node(shaped.node)?.attr(local_name!("src"))?);
    let bytes = read(href.trim().trim_matches(['"', '\''])).or_else(own)?;
    let image = pictures::decode(&bytes, screen, None)?;
    let across = area.width() / image.width as f64;
    let down = area.height() / image.height as f64;
    let mut points = Vec::new();
    for (row, pixels) in image.data.data().chunks_exact(image.width as usize * 4).enumerate() {
        let solid = |pixel: &[u8; 4]| pixel[3] as f32 / 255.0 > shaped.threshold;
        let mut pixels = pixels.as_chunks().0.iter();
        let Some(first) = pixels.clone().position(solid) else {
            continue;
        };
        let last = pixels.rposition(solid).unwrap_or(first);
        for x in [first, last + 1] {
            let x = area.x0 + x as f64 * across;
            let y = area.y0 + row as f64 * down;
            line(&mut points, Point::new(x, y), Point::new(x, y + down));
        }
    }
    Some(points)
}

fn corners(styles: &ComputedValues, border: Rect, area: Rect) -> [Vec2; 4] {
    let around = styles.get_border();
    [
        (&around.border_top_left_radius, area.x0, area.y0, border.x0, border.y0),
        (&around.border_top_right_radius, border.x1, area.y0, area.x1, border.y0),
        (
            &around.border_bottom_right_radius,
            border.x1,
            border.y1,
            area.x1,
            area.y1,
        ),
        (
            &around.border_bottom_left_radius,
            area.x0,
            border.y1,
            border.x0,
            area.y1,
        ),
    ]
    .map(|(radius, x0, y0, x1, y1)| {
        let radii = corner(radius, border);
        if radii.x == 0.0 || radii.y == 0.0 {
            return Vec2::ZERO;
        }
        Vec2::new((radii.x + x1 - x0).max(0.0), (radii.y + y1 - y0).max(0.0))
    })
}

fn slices(points: &[Point], size: (f64, f64), left: bool, margin: f64) -> Vec<(f64, f64)> {
    let count = (size.1 / SLICE.max(size.1 / SLICES)).ceil().max(1.0) as usize;
    let step = size.1 / count as f64;
    let mut widths = vec![0.0f64; count];
    for point in points {
        let first = ((point.y - margin) / step).floor().max(0.0) as usize;
        let last = ((point.y + margin) / step).ceil().min(count as f64) as usize;
        for (index, width) in widths.iter_mut().enumerate().take(last).skip(first) {
            let top = index as f64 * step;
            let away = (top - point.y).max(point.y - top - step).max(0.0);
            let reach = (margin * margin - away * away).max(0.0).sqrt();
            let x = if left { point.x } else { size.0 - point.x };
            *width = width.max((x + reach).min(size.0));
        }
    }
    let mut slices: Vec<(f64, f64)> = Vec::new();
    for width in widths {
        match slices.last_mut() {
            Some((known, height)) if (*known - width).abs() < 0.5 => *height += step,
            _ => slices.push((width, step)),
        }
    }
    slices
}

type Cut = (Vec<(&'static str, f64)>, Vec<(f64, f64)>);

fn cut(doc: &BaseDocument, book: &Book, screen: Screen, shaped: &Shaped) -> Option<Cut> {
    let node = doc.get_node(shaped.node)?;
    let styles = node.primary_styles()?;
    let wanted = doc.get_node(shaped.probe)?.primary_styles()?;
    let layout = *node.final_layout();
    let [margins, borders, paddings] = [layout.margin, layout.border, layout.padding].map(|edges| {
        Insets::new(
            edges.left as f64,
            edges.top as f64,
            edges.right as f64,
            edges.bottom as f64,
        )
    });
    let (width, height) = (layout.size.width as f64, layout.size.height as f64);
    let border = Rect::new(0.0, 0.0, width, height) + Vec2::new(margins.x0, margins.y0);
    let whole = border + margins;
    let area = |kind: &ShapeGeometryBox| match kind {
        ShapeGeometryBox::ShapeBox(ShapeBox::BorderBox) => border,
        ShapeGeometryBox::ShapeBox(ShapeBox::PaddingBox) => border - borders,
        ShapeGeometryBox::ShapeBox(ShapeBox::ContentBox) => border - borders - paddings,
        _ => whole,
    };
    let points = if shaped.value.starts_with("url(") {
        picture(doc, book, screen, shaped, border - borders - paddings)?
    } else {
        match wanted.get_clip_path() {
            ClipPath::Shape(shape, kind) => outline(shape, area(kind), &shaped.value)?,
            ClipPath::Box(kind) => rounded(area(kind), corners(&styles, border, area(kind))),
            _ => return None,
        }
    };
    let margin = px(&wanted.get_inherited_text().text_indent.length, whole.width()).max(0.0);
    let slices = slices(&points, (whole.width(), whole.height()), shaped.left, margin);
    let (other, own) = if shaped.left {
        ("margin-right", margins.x0)
    } else {
        ("margin-left", margins.x1)
    };
    let sizes = [
        ("width", width),
        ("height", height),
        (other, -own - width),
        ("margin-bottom", -margins.y0 - height),
    ];
    Some((sizes.to_vec(), slices))
}

pub fn apply(doc: &mut BaseDocument, book: &Book, screen: Screen, found: Vec<Shaped>) {
    for shaped in found {
        let Some((sizes, slices)) = cut(doc, book, screen, &shaped) else {
            continue;
        };
        doc.set_style_property(shaped.node, "box-sizing", "border-box");
        for (property, size) in sizes {
            doc.set_style_property(shaped.node, property, &format!("{size}px"));
        }
        let side = if shaped.left { "left" } else { "right" };
        let mut mutator = doc.mutate();
        let mut last = shaped.node;
        for (index, (width, height)) in slices.into_iter().enumerate() {
            let clear = if index == 0 { "none" } else { side };
            let style = Attribute {
                name: name("style"),
                value: format!("display:block;float:{side};clear:{clear};width:{width}px;height:{height}px"),
            };
            let slice = mutator.create_element(element("shape-slice"), vec![style]);
            mutator.insert_nodes_after(last, &[slice]);
            last = slice;
        }
    }
    for id in all(doc, "body, body *") {
        if let Some(node) = doc.get_node_mut(id) {
            node.invalidate_layout_cache();
        }
    }
}
