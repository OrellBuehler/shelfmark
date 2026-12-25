const LANGUAGES: &[(&str, &str, &str, &str)] = &[
    ("eng", "en", "eng", "english"),
    ("deu", "de", "ger", "german"),
    ("fra", "fr", "fre", "french"),
    ("spa", "es", "spa", "spanish"),
    ("ita", "it", "ita", "italian"),
    ("por", "pt", "por", "portuguese"),
    ("nld", "nl", "dut", "dutch"),
    ("swe", "sv", "swe", "swedish"),
    ("dan", "da", "dan", "danish"),
    ("nor", "no", "nor", "norwegian"),
    ("fin", "fi", "fin", "finnish"),
    ("pol", "pl", "pol", "polish"),
    ("rus", "ru", "rus", "russian"),
    ("jpn", "ja", "jpn", "japanese"),
    ("tur", "tr", "tur", "turkish"),
];

const SHOPS: &[(&str, &str)] = &[
    ("de", "deu"),
    ("fr", "fra"),
    ("it", "ita"),
    ("es", "spa"),
    ("co.jp", "jpn"),
    ("com.br", "por"),
];

#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct Language {
    pub code: &'static str,
    pub short: &'static str,
    pub marc: &'static str,
    pub name: &'static str,
}

pub fn language(code: &str) -> Option<Language> {
    let code = code.trim().to_lowercase();
    let code = code.split(['-', '_']).next().unwrap_or_default();
    LANGUAGES
        .iter()
        .find(|l| [l.0, l.1, l.2, l.3].contains(&code))
        .map(|l| Language {
            code: l.0,
            short: l.1,
            marc: l.2,
            name: l.3,
        })
}

pub fn of_shop(shop: &str) -> Vec<Language> {
    let local = SHOPS.iter().find(|s| s.0 == shop).map(|s| s.1);
    local
        .into_iter()
        .chain(["eng"])
        .filter_map(language)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn languages_are_found_by_any_of_their_codes() {
        let german = language("deu").unwrap();
        assert_eq!(
            (german.short, german.marc, german.name),
            ("de", "ger", "german")
        );
        assert_eq!(language(" GER "), Some(german));
        assert_eq!(language("de-CH"), Some(german));
        assert_eq!(language("German"), Some(german));
        assert_eq!(language("tlh"), None);
        assert_eq!(language(""), None);

        let names = |shop| of_shop(shop).iter().map(|l| l.name).collect::<Vec<_>>();
        assert_eq!(names("de"), ["german", "english"]);
        assert_eq!(names("com"), ["english"]);
        assert_eq!(names("co.uk"), ["english"]);
    }
}
