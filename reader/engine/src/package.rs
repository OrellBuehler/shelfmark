use std::collections::{HashMap, HashSet};

use roxmltree::Node;

use crate::container::{Container, path, resolve};
use crate::error::{Error, Result};
use crate::speech;
use crate::xml::{self, child, children, epub_types};

#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Identifier {
    pub value: String,
    pub kind: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Metadata {
    pub identifier: String,
    pub identifiers: Vec<Identifier>,
    pub title: String,
    pub title_direction: Direction,
    pub creators: Vec<String>,
    pub creator_directions: Vec<Direction>,
    pub languages: Vec<String>,
    pub publisher: Option<String>,
    pub description: Option<String>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Direction {
    #[default]
    LeftToRight,
    RightToLeft,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SectionKind {
    Html,
    Svg,
    Image,
    Unsupported,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum PageSpread {
    #[default]
    Auto,
    Left,
    Right,
    Center,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Orientation {
    #[default]
    Auto,
    Landscape,
    Portrait,
}

impl Orientation {
    fn read(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "landscape" => Some(Self::Landscape),
            "portrait" => Some(Self::Portrait),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Spreads {
    #[default]
    Auto,
    Never,
    Landscape,
    Always,
}

impl Spreads {
    fn read(value: &str) -> Option<Self> {
        match value {
            "auto" => Some(Self::Auto),
            "none" => Some(Self::Never),
            "landscape" => Some(Self::Landscape),
            "both" | "portrait" => Some(Self::Always),
            _ => None,
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Default)]
pub enum Scrolling {
    #[default]
    No,
    Chapter,
    Book,
}

impl Scrolling {
    fn read(value: &str) -> Option<Self> {
        match value {
            "auto" | "paginated" => Some(Self::No),
            "scrolled-doc" => Some(Self::Chapter),
            "scrolled-continuous" => Some(Self::Book),
            _ => None,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Section {
    pub href: String,
    pub kind: SectionKind,
    pub linear: bool,
    pub fixed: bool,
    pub centered: bool,
    pub spread: PageSpread,
    pub spreads: Spreads,
    pub scrolling: Scrolling,
    pub orientation: Orientation,
    pub scripted: bool,
    pub size: u64,
    pub media_type: String,
    pub(crate) step: usize,
    pub(crate) id: Option<String>,
    pub(crate) replaces: Vec<String>,
    pub(crate) overlay: Option<String>,
}

#[derive(Debug, Clone, Default)]
pub struct Link {
    pub title: String,
    pub href: Option<String>,
    pub section: Option<usize>,
    pub role: Option<String>,
    pub children: Vec<Link>,
}

pub fn flatten(links: &[Link]) -> Vec<(usize, &Link)> {
    fn add<'a>(links: &'a [Link], depth: usize, out: &mut Vec<(usize, &'a Link)>) {
        for link in links {
            out.push((depth, link));
            add(&link.children, depth + 1, out);
        }
    }
    let mut out = Vec::new();
    add(links, 0, &mut out);
    out
}

#[derive(Debug, Clone)]
pub struct List {
    pub kind: String,
    pub title: String,
    pub links: Vec<Link>,
}

pub struct Item {
    pub path: String,
    pub media_type: String,
    fallback: Option<String>,
    overlay: Option<String>,
    properties: Vec<String>,
}

impl Item {
    fn is_scripted(&self) -> bool {
        self.properties.iter().any(|p| p == "scripted")
    }
}

pub struct Package {
    pub metadata: Metadata,
    pub sections: Vec<Section>,
    pub contents: Vec<Link>,
    pub pages: Vec<Link>,
    pub landmarks: Vec<Link>,
    pub lists: Vec<List>,
    pub direction: Direction,
    pub cover: Option<String>,
    pub narration: Option<f64>,
    pub(crate) spoken_class: Option<String>,
    pub(crate) playing_class: Option<String>,
    pub(crate) viewport: Option<String>,
    pub(crate) spine_step: usize,
    pub(crate) spine_id: Option<String>,
    pub(crate) types: HashMap<String, String>,
    pub(crate) fallbacks: HashMap<String, String>,
}

pub fn kind(media_type: &str) -> SectionKind {
    match media_type {
        "application/xhtml+xml" | "text/html" | "text/x-oeb1-document" | "application/x-dtbook+xml" => {
            SectionKind::Html
        }
        "image/svg+xml" => SectionKind::Svg,
        "image/jpeg" | "image/jpg" | "image/png" | "image/gif" | "image/webp" | "image/avif" | "image/jxl" => {
            SectionKind::Image
        }
        _ => SectionKind::Unsupported,
    }
}

fn package_path(container: &Container) -> Result<String> {
    let from_container = container
        .read_text("META-INF/container.xml")
        .ok()
        .and_then(|text| {
            let text = xml::prepare(&text)?;
            let document = xml::parse(&text)?;
            let root = document
                .descendants()
                .filter(|n| n.tag_name().name() == "rootfile")
                .find(|n| {
                    n.attribute("media-type")
                        .is_none_or(|t| t == "application/oebps-package+xml")
                })?;
            path(&resolve("", root.attribute("full-path")?)?)
        })
        .filter(|path| container.find(path).is_some());
    from_container
        .or_else(|| container.first_with_extension("opf"))
        .ok_or_else(|| Error::NotEpub("it has no package document".into()))
}

fn reading_direction(languages: &[String]) -> Direction {
    let language = languages.first().and_then(|language| language.split(['-', '_']).next());
    match language.map(str::to_ascii_lowercase).as_deref() {
        Some("ar" | "he" | "iw" | "fa" | "ur" | "yi" | "ps" | "sd" | "ug" | "ckb" | "dv" | "syr") => {
            Direction::RightToLeft
        }
        _ => Direction::LeftToRight,
    }
}

fn runs_down(container: &Container, languages: &[String], items: &HashMap<&str, Item>) -> bool {
    let is_asian = |language: &String| {
        ["ja", "zh"]
            .iter()
            .any(|start| language.to_ascii_lowercase().starts_with(start))
    };
    languages.first().is_some_and(is_asian)
        && items
            .values()
            .filter(|item| item.media_type == "text/css")
            .filter_map(|item| container.read_text(&item.path).ok())
            .any(|css| css.contains("vertical-rl") || css.contains("tb-rl"))
}

fn text_direction(node: Node, text: &str) -> Direction {
    let named = node.ancestors().find_map(|n| match n.attribute("dir") {
        Some("rtl") => Some(Some(Direction::RightToLeft)),
        Some("ltr") => Some(Some(Direction::LeftToRight)),
        Some("auto") => Some(None),
        _ => None,
    });
    named.flatten().unwrap_or(match unicode_bidi::get_base_direction(text) {
        unicode_bidi::Direction::Rtl => Direction::RightToLeft,
        _ => Direction::LeftToRight,
    })
}

fn identifier_kind(refined: Option<(Option<&str>, String)>, scheme: Option<&str>, value: &str) -> Option<String> {
    let named = match refined {
        Some((Some("onix:codelist5"), code)) => match code.as_str() {
            "02" | "15" => Some("isbn".to_string()),
            "03" => Some("gtin".to_string()),
            "06" => Some("doi".to_string()),
            _ => None,
        },
        Some((None, name)) => Some(name),
        _ => scheme.map(str::to_string),
    };
    named.map(|name| name.to_ascii_lowercase()).or_else(|| {
        let value = value.to_ascii_lowercase();
        let value = value.strip_prefix("urn:").unwrap_or(&value);
        ["isbn", "issn", "doi", "uuid"]
            .into_iter()
            .find(|name| value.strip_prefix(name).is_some_and(|rest| rest.starts_with(':')))
            .map(str::to_string)
    })
}

fn rendition_prefixes<'a>(package: Node<'a, '_>) -> Vec<&'a str> {
    let words: Vec<&str> = package
        .attribute("prefix")
        .unwrap_or_default()
        .split_ascii_whitespace()
        .collect();
    words
        .windows(2)
        .filter(|pair| pair[1] == "http://www.idpf.org/vocab/rendition/#")
        .map(|pair| pair[0].trim_end_matches(':'))
        .collect()
}

impl Package {
    pub(crate) fn replacement(&self, path: String) -> String {
        self.fallbacks.get(&path).cloned().unwrap_or(path)
    }

    pub fn read(container: &mut Container) -> Result<Self> {
        let opf = package_path(container)?;
        let text = container.read_text(&opf)?;
        let broken = || Error::NotEpub("the package document is broken".into());
        let text = xml::prepare(&text).ok_or_else(broken)?;
        let document = xml::parse(&text).ok_or_else(broken)?;
        let package = document.root_element();

        let metadata_node = child(package, "metadata");
        let metadata_nodes: Vec<Node> = metadata_node
            .into_iter()
            .flat_map(|n| n.descendants().filter(|n| n.is_element()))
            .collect();
        let texts = |name: &str| -> Vec<(Node, String)> {
            metadata_nodes
                .iter()
                .filter(|n| {
                    n.tag_name().name() == name && n.tag_name().namespace() == Some("http://purl.org/dc/elements/1.1/")
                })
                .map(|n| (*n, xml::text(*n)))
                .filter(|(_, v)| !v.is_empty())
                .collect()
        };
        let values = |name: &str| -> Vec<String> { texts(name).into_iter().map(|(_, v)| v).collect() };
        let prefixes = rendition_prefixes(package);
        let full_name = |name: &str| match name.split_once(':') {
            Some((prefix, rest)) if prefixes.contains(&prefix) => format!("rendition:{rest}"),
            _ => name.to_string(),
        };
        let property = |name: &str| {
            metadata_nodes
                .iter()
                .find(|n| {
                    n.attribute("refines").is_none() && n.attribute("property").is_some_and(|p| full_name(p) == name)
                })
                .map(|n| xml::text(*n))
        };
        let named = |name: &str| {
            metadata_nodes
                .iter()
                .find(|n| n.attribute("name") == Some(name))
                .and_then(|n| n.attribute("content"))
        };

        let kind_of = |node: Node, value: &str| {
            let refined = metadata_nodes.iter().find(|n| {
                n.attribute("property") == Some("identifier-type")
                    && n.attribute("refines")
                        .is_some_and(|id| node.attribute("id") == Some(id.trim_start_matches('#')))
            });
            let scheme = node.attributes().find(|a| a.name() == "scheme").map(|a| a.value());
            identifier_kind(refined.map(|n| (n.attribute("scheme"), xml::text(*n))), scheme, value)
        };
        let known: Vec<Identifier> = texts("identifier")
            .into_iter()
            .map(|(node, value)| Identifier {
                kind: kind_of(node, &value),
                value,
            })
            .collect();
        let identifiers = values("identifier");
        let identifier = package
            .attribute("unique-identifier")
            .and_then(|id| {
                metadata_nodes
                    .iter()
                    .find(|n| n.attribute("id") == Some(id))
                    .map(|n| xml::text(*n))
            })
            .or_else(|| identifiers.first().cloned())
            .unwrap_or_default();
        container.set_identifier(&identifier, &identifiers);
        let titles = texts("title");
        let creators = texts("creator");
        let metadata = Metadata {
            title_direction: titles.first().map(|(n, v)| text_direction(*n, v)).unwrap_or_default(),
            title: titles.into_iter().next().map(|(_, v)| v).unwrap_or_default(),
            creator_directions: creators.iter().map(|(n, v)| text_direction(*n, v)).collect(),
            creators: creators.into_iter().map(|(_, v)| v).collect(),
            languages: values("language"),
            publisher: values("publisher").into_iter().next(),
            description: values("description").into_iter().next(),
            identifier,
            identifiers: known,
        };

        let mut items: HashMap<&str, Item> = HashMap::new();
        for node in child(package, "manifest").into_iter().flat_map(|n| children(n, "item")) {
            let (Some(id), Some(href)) = (node.attribute("id"), node.attribute("href")) else {
                continue;
            };
            let Some(path) = resolve(&opf, href).as_ref().and_then(path) else {
                continue;
            };
            items.entry(id.trim()).or_insert(Item {
                path: container.find(&path).unwrap_or(&path).to_string(),
                media_type: node
                    .attribute("media-type")
                    .unwrap_or_default()
                    .split(';')
                    .next()
                    .unwrap_or_default()
                    .trim()
                    .to_ascii_lowercase(),
                fallback: node.attribute("fallback").map(str::to_string),
                overlay: node.attribute("media-overlay").map(|id| id.trim().to_string()),
                properties: node
                    .attribute("properties")
                    .unwrap_or_default()
                    .split_ascii_whitespace()
                    .map(str::to_string)
                    .collect(),
            });
        }

        let layout = property("rendition:layout");
        let roll = layout.as_deref() == Some("roll");
        let fixed_book = match layout.as_deref() {
            Some(layout) => roll || layout == "pre-paginated",
            None => named("fixed-layout") == Some("true") || apple_fixed_layout(container),
        };
        let spreads = property("rendition:spread").and_then(|value| Spreads::read(&value));
        let scrolling = property("rendition:flow").and_then(|value| Scrolling::read(&value));
        let orientation = property("rendition:orientation").and_then(|value| Orientation::read(&value));
        let spine = child(package, "spine").ok_or_else(broken)?;
        let mut sections = Vec::new();
        for (index, node) in children(spine, "itemref").enumerate() {
            let Some(item) = node.attribute("idref").and_then(|id| items.get(id.trim())) else {
                continue;
            };
            let original = item;
            let item = supported(item, &items);
            let properties: Vec<String> = node
                .attribute("properties")
                .unwrap_or_default()
                .split_ascii_whitespace()
                .map(full_name)
                .collect();
            let has = |name: &str| properties.iter().any(|property| property == name);
            let spread = if has("page-spread-left") || has("rendition:page-spread-left") {
                PageSpread::Left
            } else if has("page-spread-right") || has("rendition:page-spread-right") {
                PageSpread::Right
            } else if has("rendition:page-spread-center") {
                PageSpread::Center
            } else {
                PageSpread::Auto
            };
            let fixed = properties
                .iter()
                .find_map(|property| match property.as_str() {
                    _ if roll => None,
                    "rendition:layout-pre-paginated" => Some(true),
                    "rendition:layout-reflowable" => Some(false),
                    _ => None,
                })
                .unwrap_or(fixed_book);
            sections.push(Section {
                href: item.path.clone(),
                kind: kind(&item.media_type),
                linear: node.attribute("linear") != Some("no"),
                fixed,
                centered: has("rendition:align-x-center"),
                spread,
                spreads: match roll {
                    true => Spreads::Never,
                    false => properties
                        .iter()
                        .find_map(|property| Spreads::read(property.strip_prefix("rendition:spread-")?))
                        .or(spreads)
                        .unwrap_or_default(),
                },
                scrolling: match fixed {
                    true if roll => Scrolling::Book,
                    true => Scrolling::No,
                    false => properties
                        .iter()
                        .find_map(|property| Scrolling::read(property.strip_prefix("rendition:flow-")?))
                        .or(scrolling)
                        .unwrap_or_default(),
                },
                orientation: properties
                    .iter()
                    .find_map(|property| Orientation::read(property.strip_prefix("rendition:orientation-")?))
                    .or(orientation)
                    .unwrap_or_default(),
                scripted: item.is_scripted(),
                size: container.size(&item.path).max(1),
                media_type: item.media_type.clone(),
                overlay: [item, original]
                    .into_iter()
                    .find_map(|item| items.get(item.overlay.as_deref()?))
                    .map(|overlay| overlay.path.clone()),
                step: 2 * (index + 1),
                id: node.attribute("id").map(str::to_string),
                replaces: chain(original, &items)
                    .into_iter()
                    .filter(|other| other.path != item.path)
                    .map(|other| other.path.clone())
                    .collect(),
            });
        }
        if sections.is_empty() {
            return Err(Error::NotEpub("it has no content".into()));
        }
        if sections.iter().any(|s| container.protected(&s.href)) {
            return Err(Error::Protected);
        }

        let cover = items
            .values()
            .find(|item| item.properties.iter().any(|p| p == "cover-image"))
            .or_else(|| {
                let id = named("cover")?;
                items
                    .get(id)
                    .or_else(|| items.values().find(|item| item.path.ends_with(id)))
            })
            .filter(|item| item.media_type.starts_with("image/"))
            .map(|item| item.path.clone());

        let mut package_result = Package {
            contents: Vec::new(),
            pages: Vec::new(),
            landmarks: Vec::new(),
            lists: Vec::new(),
            direction: match spine.attribute("page-progression-direction") {
                Some("rtl") => Direction::RightToLeft,
                Some("ltr") => Direction::LeftToRight,
                _ if named("primary-writing-mode").is_some_and(|mode| mode.ends_with("-rl")) => Direction::RightToLeft,
                _ if runs_down(container, &metadata.languages, &items) => Direction::RightToLeft,
                _ => reading_direction(&metadata.languages),
            },
            cover,
            narration: property("media:duration")
                .and_then(|duration| speech::clock(&duration))
                .filter(|_| sections.iter().any(|section| section.overlay.is_some())),
            spoken_class: property("media:active-class").filter(|class| !class.is_empty()),
            playing_class: property("media:playback-active-class").filter(|class| !class.is_empty()),
            viewport: property("rendition:viewport").or_else(|| {
                named("original-resolution").and_then(|size| {
                    let (width, height) = size.split_once('x')?;
                    Some(format!("width={width}, height={height}"))
                })
            }),
            spine_step: 2
                * (package
                    .children()
                    .filter(|n| n.is_element())
                    .position(|n| n == spine)
                    .unwrap_or(2)
                    + 1),
            spine_id: spine.attribute("id").map(str::to_string),
            types: items
                .values()
                .map(|item| (item.path.clone(), item.media_type.clone()))
                .collect(),
            fallbacks: items
                .values()
                .filter(|item| kind(&item.media_type) == SectionKind::Unsupported)
                .filter_map(|item| {
                    let fallback = supported(item, &items);
                    (fallback.path != item.path).then(|| (item.path.clone(), fallback.path.clone()))
                })
                .collect(),
            sections,
            metadata,
        };

        if let Some(nav) = items.values().find(|item| item.properties.iter().any(|p| p == "nav")) {
            package_result.read_nav(container, &nav.path);
        }
        if package_result.contents.is_empty() {
            let ncx = spine.attribute("toc").and_then(|id| items.get(id)).or_else(|| {
                items
                    .values()
                    .find(|item| item.media_type == "application/x-dtbncx+xml")
            });
            if let Some(ncx) = ncx {
                package_result.read_ncx(container, &ncx.path);
            }
        }
        if package_result.landmarks.is_empty() {
            package_result.landmarks = child(package, "guide")
                .into_iter()
                .flat_map(|n| children(n, "reference"))
                .map(|n| {
                    let mut link =
                        package_result.link(&opf, n.attribute("title").unwrap_or_default(), n.attribute("href"));
                    link.role = n.attribute("type").map(str::to_string);
                    link
                })
                .collect();
        }
        Ok(package_result)
    }

    pub fn right_to_left(&self) -> bool {
        self.direction == Direction::RightToLeft
    }

    pub fn section_of(&self, path: &str) -> Option<usize> {
        self.sections.iter().position(|s| s.href == path).or_else(|| {
            self.sections
                .iter()
                .position(|s| s.replaces.iter().any(|other| other == path))
        })
    }

    fn link(&self, base: &str, title: &str, href: Option<&str>) -> Link {
        let target = href.and_then(|href| resolve(base, href));
        let file = target.as_ref().and_then(path);
        Link {
            title: title.to_string(),
            section: file.as_deref().and_then(|file| self.section_of(file)),
            href: file.map(|file| match target.as_ref().and_then(|url| url.fragment()) {
                Some(fragment) => format!("{file}#{fragment}"),
                None => file,
            }),
            role: None,
            children: Vec::new(),
        }
    }

    fn read_nav(&mut self, container: &Container, file: &str) {
        let Ok(text) = container.read_text(file) else {
            return;
        };
        let Some(text) = xml::prepare(&text) else {
            return;
        };
        let Some(document) = xml::parse(&text) else {
            return;
        };
        for nav in document.descendants().filter(|n| n.tag_name().name() == "nav") {
            let Some(list) = child(nav, "ol") else {
                continue;
            };
            for kind in epub_types(nav) {
                let links = self.nav_list(file, list, 0);
                let known = match kind {
                    "toc" => &mut self.contents,
                    "page-list" => &mut self.pages,
                    "landmarks" => &mut self.landmarks,
                    _ => {
                        let title = nav.children().find(|n| n.is_element() && n.tag_name().name() != "ol");
                        self.lists.push(List {
                            kind: kind.to_string(),
                            title: title.map(xml::text).unwrap_or_default(),
                            links,
                        });
                        continue;
                    }
                };
                if known.is_empty() {
                    *known = links;
                }
            }
        }
    }

    fn nav_list(&self, base: &str, list: Node, depth: usize) -> Vec<Link> {
        if depth > 32 {
            return Vec::new();
        }
        children(list, "li")
            .filter_map(|item| {
                let label = item.children().find(|n| matches!(n.tag_name().name(), "a" | "span"));
                let title = label
                    .map(|n| {
                        Some(xml::text(n))
                            .filter(|t| !t.is_empty())
                            .or_else(|| n.attribute("title").map(str::to_string))
                            .unwrap_or_default()
                    })
                    .unwrap_or_default();
                let mut link = self.link(base, &title, label.and_then(|n| n.attribute("href")));
                link.role = label.and_then(|n| epub_types(n).next().map(str::to_string));
                link.children = child(item, "ol")
                    .map(|list| self.nav_list(base, list, depth + 1))
                    .unwrap_or_default();
                (!link.title.is_empty() || !link.children.is_empty()).then_some(link)
            })
            .collect()
    }

    fn read_ncx(&mut self, container: &Container, file: &str) {
        let Ok(text) = container.read_text(file) else {
            return;
        };
        let Some(text) = xml::prepare(&text) else {
            return;
        };
        let Some(document) = xml::parse(&text) else {
            return;
        };
        let root = document.root_element();
        if let Some(map) = child(root, "navMap") {
            self.contents = self.ncx_points(file, map, "navPoint", 0);
        }
        if let Some(list) = child(root, "pageList").filter(|_| self.pages.is_empty()) {
            self.pages = self.ncx_points(file, list, "pageTarget", 0);
        }
    }

    fn ncx_points(&self, base: &str, parent: Node, name: &str, depth: usize) -> Vec<Link> {
        if depth > 32 {
            return Vec::new();
        }
        children(parent, name)
            .map(|point| {
                let title = child(point, "navLabel").map(xml::text).unwrap_or_default();
                let href = child(point, "content").and_then(|n| n.attribute("src"));
                let mut link = self.link(base, &title, href);
                link.children = self.ncx_points(base, point, name, depth + 1);
                link
            })
            .collect()
    }
}

fn chain<'a>(item: &'a Item, items: &'a HashMap<&str, Item>) -> Vec<&'a Item> {
    let mut chain = vec![item];
    let mut seen = HashSet::new();
    let mut next = item.fallback.as_deref();
    while let Some(item) = next.filter(|id| seen.insert(*id)).and_then(|id| items.get(id)) {
        chain.push(item);
        next = item.fallback.as_deref();
    }
    chain
}

fn supported<'a>(item: &'a Item, items: &'a HashMap<&str, Item>) -> &'a Item {
    chain(item, items)
        .into_iter()
        .find(|item| {
            kind(&item.media_type) != SectionKind::Unsupported && !(item.fallback.is_some() && item.is_scripted())
        })
        .unwrap_or(item)
}

fn apple_fixed_layout(container: &Container) -> bool {
    container
        .read_text("META-INF/com.apple.ibooks.display-options.xml")
        .ok()
        .and_then(|text| {
            let text = xml::prepare(&text)?;
            let document = xml::parse(&text)?;
            document
                .descendants()
                .find(|n| n.attribute("name") == Some("fixed-layout"))
                .map(|n| xml::text(n) == "true")
        })
        .unwrap_or(false)
}
