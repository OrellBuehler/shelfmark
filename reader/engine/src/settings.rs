use std::fmt::Write;

use crate::css::{Align, PROPERTIES};
use crate::embeds::CONTROLS;
use crate::lines::TIGHTER;
use crate::package::{Scrolling, Section};

#[derive(Debug, Clone, Copy, PartialEq)]
pub struct Screen {
    pub width: u32,
    pub height: u32,
    pub density: f32,
}

impl Screen {
    pub(crate) fn size(self) -> (f32, f32) {
        let density = self.density.max(0.1);
        (self.width as f32 / density, self.height as f32 / density)
    }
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
    pub letter_spacing: f32,
    pub word_spacing: f32,
    pub paragraph_spacing: Option<f32>,
    pub justify: Option<bool>,
    pub hyphenate: bool,
    pub language: Option<String>,
    pub margins: Margins,
    pub theme: Theme,
    pub scroll: Option<bool>,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            font_size: 18.0,
            font_family: None,
            line_height: None,
            letter_spacing: 0.0,
            word_spacing: 0.0,
            paragraph_spacing: None,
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
            scroll: None,
        }
    }
}

const BASE: &str = "\
html{font-family:serif;font-size:16px;line-height:1.45;text-align:justify;overflow-wrap:break-word;--align:start;--orphans:2;--widows:2;--hyphens:auto}\
html,body{margin:0!important;padding:0!important;width:auto!important;height:auto!important;min-height:0!important;\
max-width:none!important;max-height:none!important;overflow:visible!important;columns:auto!important;position:static!important;float:none!important}\
h1,h2,h3,h4,h5,h6{text-align:var(--align);line-height:1.25;--break-after:avoid;--break-inside:avoid;--hyphens:none}\
figure,tr,img,svg,hr{--break-inside:avoid}\
figcaption,th,td{text-align:var(--align)}\
center,:is(div,p,h1,h2,h3,h4,h5,h6,tbody,thead,tr,th,td)[align=center i]{--align:center}\
:is(div,p,h1,h2,h3,h4,h5,h6,tbody,thead,tr,th,td)[align=right i]{--align:right}\
:is(div,p,h1,h2,h3,h4,h5,h6,tbody,thead,tr,th,td):is([align=left i],[align=justify i]){--align:start}\
img,svg,video{max-width:100%!important;max-height:100vh;object-fit:contain}\
figure img,figure svg{max-height:85vh}\
div>:is(img,svg):only-child{vertical-align:bottom}\
div,p,figure,section,article,aside,header,footer,blockquote,h1,h2,h3,h4,h5,h6{max-width:100%}\
table[data-wide]{max-width:100%!important;font-size:.8em;overflow-wrap:anywhere}\
html[data-vertical] body *{margin-left:0!important;margin-right:0!important}\
pre,code,kbd,samp,tt,address{text-align:var(--align);--hyphens:none}\
pre{white-space:pre-wrap;overflow-wrap:anywhere}\
sub,sup{line-height:0}\
rp{display:none}\
rt{font-size:.5em}\
span[data-ruby]{display:inline-block;position:relative;padding-top:.45em;line-height:1.1;text-align:center;text-indent:0}\
span[data-ruby]>rt{position:absolute;top:0;left:-1em;right:-1em;line-height:1;white-space:nowrap}\
span[data-ruby][data-under]{padding-top:0;padding-bottom:.45em}span[data-under]>rt{top:auto;bottom:0}\
[data-combined]{display:inline-block;width:1em;height:1em;line-height:1!important;white-space:nowrap;letter-spacing:0;visibility:hidden}\
caption{display:block;text-align:center}\
ol[type='a' s]{list-style-type:lower-alpha}ol[type='A' s]{list-style-type:upper-alpha}\
ol[type='i' s]{list-style-type:lower-roman}ol[type='I' s]{list-style-type:upper-roman}\
table[border]:not([border='0'])>*>tr>*,table[border]:not([border='0'])>tr>*{border:1px solid}\
span[data-alt]{font-style:italic;border:1px solid;padding:.2em .4em}\
iframe{max-width:100%!important;box-sizing:border-box}\
audio,video,object,media-fallback{display:block}\
source,track,param{display:none}";

const MATH: &str = "\
math{text-indent:0;--hyphens:none}\
math[display=block]{display:block;text-align:center;margin:1em 0}\
mi{font-style:italic}\
annotation,annotation-xml,semantics>:not(:first-child){display:none}\
msub>:nth-child(2){vertical-align:-.3em;font-size:.7em;line-height:0}\
msup>:nth-child(2){vertical-align:.5em;font-size:.7em;line-height:0}\
math-scripts{display:inline-flex;flex-direction:column-reverse;vertical-align:middle;font-size:.7em;line-height:1.15}\
math-scripts>*{min-height:1.15em}\
mo[data-stretch]{display:inline-block;line-height:1}\
mo[data-stretch=wide],mo[data-stretch=large]{display:inline}\
math[display=block] mo[data-stretch=large]{font-size:1.5em;vertical-align:-.15em}\
:is(munder,mover,munderover)>mo[data-stretch]{display:block;line-height:1}\
mspace{display:inline-block}\
menclose{display:inline-block;padding:.1em .2em;line-height:1.2}\
mfrac,munder,mover,munderover{display:inline-flex;flex-direction:column;align-items:center;vertical-align:middle;line-height:1.2}\
mfrac>*{padding:.1em .3em}\
mfrac>:first-child{border-bottom:1px solid;align-self:stretch;text-align:center}\
mover>:nth-child(2),munderover>:nth-child(3){order:-1;font-size:.7em}\
munder>:nth-child(2),munderover>:nth-child(2){font-size:.7em}\
math-root{display:inline-block;border-top:1px solid;padding:.1em .1em 0 0;line-height:1.2}\
mroot>:first-child:not(mo){font-size:.6em;vertical-align:.8em;margin-right:-.6em;line-height:0}\
mtable{display:inline-table;vertical-align:middle}\
mtr{display:table-row}\
mtd{display:table-cell;padding:.1em .4em;text-align:center}\
mphantom{visibility:hidden}";

const GENERATED: &str = "\
*,::before,::after{transition:none!important}\
[data-before]::before{content:attr(data-before)!important}\
[data-after]::after{content:attr(data-after)!important}\
[data-before-box]::before,[data-after-box]::after{content:none!important}\
[data-underlined]{text-decoration-line:underline}\
[data-underlined=dotted]{text-decoration-style:dotted}[data-underlined=dashed]{text-decoration-style:dashed}\
small-capitals:not([data-off]){font-size:.8em;font-variant-caps:normal;text-transform:uppercase}\
bdo,bdo[dir]{unicode-bidi:isolate-override}bdi{unicode-bidi:isolate}\
[data-marked]{position:relative;list-style-type:none!important}\
list-marker{position:absolute;top:0;white-space:nowrap}\
list-marker[data-left]{right:100%;margin-right:.4em}\
list-marker[data-right]{left:100%;margin-left:.4em}\
list-marker[data-inside]{position:static;margin-right:.4em}\
generated-content>img,list-marker>img{display:inline!important;float:none!important;position:static!important;\
width:auto!important;height:auto!important;margin:0!important;padding:0!important;border:none!important}\
list-marker>img{max-width:none!important}\
[data-outside]{display:none!important}\
[data-note],[data-around]{float:none!important;position:static!important;width:auto!important;height:auto!important;\
min-height:0!important;max-height:none!important;columns:auto!important;visibility:visible!important}\
[data-around]{background:none!important;border:none!important}\
[data-around]::before,[data-around]::after{content:none!important}\
[data-note=shown],[data-around=shown]{display:block!important}";

pub const DTBOOK: &str = "\
frontmatter,bodymatter,rearmatter,level,level1,level2,level3,level4,level5,level6,doctitle,docauthor,covertitle,\
bridgehead,hd,sidebar,note,annotation,prodnote,imggroup,epigraph,poem,linegroup,line,author,byline,dateline,\
list{display:block}\
doctitle{font-size:2em;font-weight:bold;text-align:var(--align)}\
bridgehead,hd{font-weight:bold;margin:1em 0;--break-after:avoid}\
sidebar,note,annotation,prodnote,epigraph,poem{margin:1em 0 1em 1.5em}\
list{margin:1em 0;padding-left:1.5em}list[type=ol]{list-style-type:decimal}list[type=pl]{list-style-type:none}\
pagenum{display:none}";

const NAMESPACED: &str = "\
@namespace o url(http://www.idpf.org/2007/ops);\
o|case,o|trigger{display:none}\
o|switch,o|default{display:block}\
nav ol{list-style:none}";

impl Settings {
    pub fn scrolling(&self, section: &Section) -> Scrolling {
        match (self.scroll, section.scrolling) {
            _ if section.fixed => section.scrolling,
            (Some(false), _) => Scrolling::No,
            (Some(true), Scrolling::No) => Scrolling::Book,
            (_, scrolling) => scrolling,
        }
    }

    pub(crate) fn align(&self) -> Option<Align> {
        self.justify.map(|justify| match justify {
            true => Align::Justify,
            false => Align::Start,
        })
    }

    pub(crate) fn stylesheet(&self) -> String {
        let mut css = format!("{NAMESPACED}{PROPERTIES}{GENERATED}{BASE}{MATH}{CONTROLS}");
        let Theme {
            background,
            text,
            link,
            book_colors,
        } = self.theme;
        let _ = write!(
            css,
            "html{{color:#{text:06x}}}a[href]{{color:#{link:06x};text-decoration:none}}"
        );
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
        let (letters, words) = (self.letter_spacing, self.word_spacing);
        let _ = write!(
            css,
            "html{{letter-spacing:{letters}em;word-spacing:{words}em}}\
             [data-words=tight]{{word-spacing:{}em!important}}[data-words=normal]{{word-spacing:{words}em!important}}",
            words - TIGHTER
        );
        if let Some(space) = self.paragraph_spacing {
            let _ = write!(
                css,
                "[data-paragraph]{{margin-top:{space}em!important;margin-bottom:{space}em!important}}"
            );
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
            let family = match family.as_str() {
                "serif" | "sans-serif" | "monospace" | "system-ui" => family,
                _ => format!("\"{family}\",serif"),
            };
            let _ = write!(
                css,
                "body{{font-family:{family}!important}}\
                 body *:not(pre):not(code):not(kbd):not(samp):not(tt){{font-family:inherit!important}}"
            );
        }
        css
    }

    pub(crate) fn fixed_stylesheet() -> String {
        format!("{NAMESPACED}{PROPERTIES}{GENERATED}{MATH}{CONTROLS}html{{color:#000;--hyphens:none}}")
    }
}
