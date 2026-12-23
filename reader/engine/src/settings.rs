use std::fmt::Write;

use crate::css::{Align, PROPERTIES};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    pub density: f32,
}

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Margins {
    pub top: f32,
    pub right: f32,
    pub bottom: f32,
    pub left: f32,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Theme {
    pub background: u32,
    pub text: u32,
    pub link: u32,
    pub book_colors: bool,
}

impl Theme {
    pub fn is_dark(&self) -> bool {
        let [_, r, g, b] = self.background.to_be_bytes().map(u32::from);
        r * 299 + g * 587 + b * 114 < 128_000
    }
}

#[derive(Debug, Clone, PartialEq)]
pub struct Settings {
    pub font_size: f32,
    pub font_family: Option<String>,
    pub line_height: Option<f32>,
    pub justify: Option<bool>,
    pub hyphenate: bool,
    pub language: Option<String>,
    pub margins: Margins,
    pub theme: Theme,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            font_size: 18.0,
            font_family: None,
            line_height: None,
            justify: None,
            hyphenate: true,
            language: None,
            margins: Margins {
                top: 40.0,
                right: 24.0,
                bottom: 40.0,
                left: 24.0,
            },
            theme: Theme {
                background: 0xffffff,
                text: 0x1a1a1a,
                link: 0x1f5fbf,
                book_colors: true,
            },
        }
    }
}

const BASE: &str = "\
html{font-family:serif;font-size:16px;line-height:1.45;text-align:justify;overflow-wrap:break-word;--orphans:2;--widows:2;--hyphens:auto}\
html,body{margin:0!important;padding:0!important;width:auto!important;height:auto!important;min-height:0!important;\
max-width:none!important;max-height:none!important;overflow:visible!important;columns:auto!important;position:static!important;float:none!important}\
*{writing-mode:horizontal-tb!important}\
h1,h2,h3,h4,h5,h6{text-align:start;line-height:1.25;--break-after:avoid;--break-inside:avoid;--hyphens:none}\
figure,tr,img,svg,hr{--break-inside:avoid}\
figcaption,caption,th,td{text-align:start}\
img,svg,video{max-width:100%!important;max-height:100vh;object-fit:contain}\
figure img,figure svg{max-height:85vh}\
pre,code,kbd,samp,tt,address{text-align:start;--hyphens:none}\
pre{white-space:pre-wrap;overflow-wrap:anywhere}\
sub,sup{line-height:0}\
rp{display:inline!important}\
rt{font-size:.6em}\
math{font-style:italic}\
annotation,annotation-xml{display:none}\
audio,video,object,canvas{display:block}\
audio>source,video>source,video>track,audio>track,object>param{display:none}";

const NAMESPACED: &str = "\
@namespace o url(http://www.idpf.org/2007/ops);\
o|case,o|trigger{display:none}\
o|switch,o|default{display:block}\
nav ol{list-style:none!important}";

impl Settings {
    pub(crate) fn align(&self) -> Option<Align> {
        self.justify.map(|justify| match justify {
            true => Align::Justify,
            false => Align::Start,
        })
    }

    pub(crate) fn stylesheet(&self) -> String {
        let mut css = format!("{NAMESPACED}{PROPERTIES}{BASE}");
        let Theme {
            background,
            text,
            link,
            book_colors,
        } = self.theme;
        let _ = write!(css, "html{{color:#{text:06x};background:#{background:06x}}}a[href]{{color:#{link:06x};text-decoration:none}}");
        if !book_colors {
            let _ = write!(
                css,
                "*{{color:inherit!important;background-color:transparent!important;border-color:currentColor!important}}\
                 html{{color:#{text:06x}!important;background:#{background:06x}!important}}\
                 a[href]{{color:#{link:06x}!important}}"
            );
        }
        if self.justify == Some(false) {
            css.push_str("html{text-align:start}");
        }
        if let Some(height) = self.line_height {
            let _ = write!(
                css,
                "body{{line-height:{height}!important}}\
                 p,li,div,dd,dt,blockquote,section,article,span,a,em,i,b,strong{{line-height:inherit!important}}"
            );
        }
        if let Some(family) = &self.font_family {
            let family: String = family.chars().filter(|c| !matches!(c, '"' | '\\' | '\n')).collect();
            let _ = write!(
                css,
                "body{{font-family:\"{family}\",serif!important}}\
                 body *:not(pre):not(code):not(kbd):not(samp):not(tt){{font-family:inherit!important}}"
            );
        }
        css
    }

    pub(crate) fn fixed_stylesheet() -> String {
        format!("{NAMESPACED}{PROPERTIES}html{{background:#fff;color:#000;--hyphens:none}}")
    }
}
