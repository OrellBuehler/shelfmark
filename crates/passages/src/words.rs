use std::ops::Range;

use unicode_normalization::UnicodeNormalization;
use unicode_normalization::char::is_combining_mark;

#[derive(Clone, Debug, PartialEq, Eq)]
pub(crate) struct Word {
    pub(crate) text: String,
    pub(crate) at: Range<usize>,
}

fn is_joint(c: char) -> bool {
    matches!(
        c,
        '\u{ad}' | '\u{200b}'..='\u{200d}' | '\u{2060}' | '\u{feff}'
    )
}

fn stands_alone(c: char) -> bool {
    matches!(
        u32::from(c),
        0x0e00..=0x0eff
            | 0x1000..=0x109f
            | 0x1780..=0x17ff
            | 0x3040..=0x30ff
            | 0x3400..=0x4dbf
            | 0x4e00..=0x9fff
            | 0xf900..=0xfaff
            | 0x20000..=0x3ffff
    )
}

fn fold(c: char, out: &mut String) {
    if c.is_ascii() {
        out.push(c.to_ascii_lowercase());
        return;
    }
    let plain = [c].into_iter().nfkd().filter(|c| !is_combining_mark(*c));
    for c in plain.flat_map(char::to_lowercase) {
        match c {
            'ß' => out.push_str("ss"),
            'æ' => out.push_str("ae"),
            'œ' => out.push_str("oe"),
            'ø' => out.push('o'),
            'đ' => out.push('d'),
            'ł' => out.push('l'),
            'ı' => out.push('i'),
            c if c.is_alphanumeric() => out.push(c),
            _ => {}
        }
    }
}

pub(crate) fn words(text: &str) -> Vec<Word> {
    let mut words: Vec<Word> = Vec::new();
    let mut open = false;
    for (at, c) in text.char_indices() {
        let end = at + c.len_utf8();
        if is_joint(c) {
            continue;
        }
        let alone = stands_alone(c);
        if !c.is_alphanumeric() && !is_combining_mark(c) {
            open = false;
            continue;
        }
        if !open || alone {
            let text = String::new();
            words.push(Word { text, at: at..end });
        }
        open = !alone;
        if let Some(word) = words.last_mut() {
            fold(c, &mut word.text);
            word.at.end = end;
        }
    }
    words.retain(|word| !word.text.is_empty());
    words
}

pub(crate) fn joined(words: &[Word]) -> String {
    let words: Vec<&str> = words.iter().map(|word| word.text.as_str()).collect();
    words.join(" ")
}

#[cfg(test)]
mod tests {
    use super::*;

    fn read(text: &str) -> String {
        joined(&words(text))
    }

    #[test]
    fn words_are_the_same_however_they_are_written() {
        assert_eq!(read("“Don’t!” – said ALICE…"), "don t said alice");
        assert_eq!(read("Straße, Bühler, Cœur"), "strasse buhler coeur");
        assert_eq!(read("Bu\u{308}hler of\u{ad}ﬁce"), "buhler office");
        assert_eq!(read("吾輩は猫 1 cat"), "吾 輩 は 猫 1 cat");
        assert_eq!(read(" … "), "");
    }

    #[test]
    fn a_word_knows_where_it_stands() {
        let text = "«Über\u{ad}all» Bu\u{308}hler";
        let found: Vec<&str> = words(text)
            .into_iter()
            .map(|word| &text[word.at])
            .collect();
        assert_eq!(found, ["Über\u{ad}all", "Bu\u{308}hler"]);
    }
}
