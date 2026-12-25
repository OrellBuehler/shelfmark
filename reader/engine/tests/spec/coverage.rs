use std::collections::{BTreeMap, BTreeSet};
use std::fmt::Write;
use std::path::PathBuf;

use serde::Deserialize;
use serde::de::DeserializeOwned;

use crate::view::w3c_folder;

const INTRO: &str = "# EPUB spec coverage

This file is generated from [requirements.toml](spec/requirements.toml), [gaps.toml](spec/gaps.toml) and the test results. See [Test against the EPUB spec](README.md#test-against-the-epub-spec).

It covers what [EPUB Reading Systems 3.3](https://www.w3.org/TR/epub-rs-33/) and the draft of [version 3.4](https://www.w3.org/TR/epub-rs-34/) ask of an app that shows books, and the parts of HTML, MathML, SVG, CSS and EPUB CFI that books use. Test names without a slash are the [test books of the W3C](https://github.com/w3c/epub-tests), the others are our own tests.
";

const RESULTS: [(Result, &str, &str); 6] = [
    (Result::Done, "✅", "done"),
    (Result::Partly, "🟡", "partly"),
    (Result::Missing, "❌", "missing"),
    (Result::Off, "🚫", "left out on purpose"),
    (Result::App, "📱", "job of the app"),
    (Result::Other, "➖", "nothing to test"),
];

#[derive(Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
enum Result {
    Done,
    Partly,
    Missing,
    Off,
    App,
    Other,
}

impl Result {
    fn sign(self) -> &'static str {
        RESULTS.iter().find(|(result, ..)| *result == self).unwrap().1
    }
}

#[derive(Deserialize)]
struct Requirements {
    section: Vec<Section>,
}

#[derive(Deserialize)]
struct Section {
    title: String,
    spec: Option<String>,
    requirements: Vec<Requirement>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Requirement {
    at: Option<String>,
    v33: Option<String>,
    v34: Option<String>,
    level: Option<String>,
    text: String,
    #[serde(default)]
    tests: Vec<String>,
    why: Option<String>,
}

#[derive(Deserialize)]
#[serde(deny_unknown_fields)]
struct Gaps {
    #[serde(default)]
    missing: Vec<Gap>,
    off: Vec<Gap>,
    app: Vec<Gap>,
    other: Vec<Gap>,
}

#[derive(Deserialize)]
struct Gap {
    why: String,
    tests: Vec<String>,
}

#[derive(Deserialize)]
struct Report {
    name: String,
    variant: String,
    #[serde(default)]
    tests: BTreeMap<String, serde_json::Value>,
}

pub struct Coverage {
    sections: Vec<Section>,
    gaps: Vec<(Result, Vec<Gap>)>,
}

fn folder() -> PathBuf {
    w3c_folder().parent().unwrap().to_owned()
}

fn load<T: DeserializeOwned>(name: &str) -> T {
    let text = std::fs::read_to_string(folder().join(name)).unwrap();
    toml::from_str(&text).unwrap_or_else(|e| panic!("{name}: {e}"))
}

fn w3c_tests() -> BTreeSet<String> {
    std::fs::read_dir(w3c_folder().join("tests"))
        .unwrap()
        .map(|entry| entry.unwrap())
        .filter(|entry| entry.path().is_dir())
        .map(|entry| entry.file_name().into_string().unwrap())
        .filter(|name| !name.starts_with("xx-"))
        .collect()
}

impl Coverage {
    pub fn load() -> Self {
        let Requirements { section } = load("requirements.toml");
        let Gaps {
            missing,
            off,
            app,
            other,
        } = load("gaps.toml");
        let gaps = vec![
            (Result::Missing, missing),
            (Result::Off, off),
            (Result::App, app),
            (Result::Other, other),
        ];
        Self {
            sections: section,
            gaps,
        }
    }

    fn requirements(&self) -> impl Iterator<Item = &Requirement> {
        self.sections.iter().flat_map(|section| &section.requirements)
    }

    fn gap(&self, test: &str) -> Option<Result> {
        let lists = |gaps: &[Gap]| gaps.iter().any(|gap| gap.tests.iter().any(|name| name == test));
        self.gaps
            .iter()
            .find(|(_, gaps)| lists(gaps))
            .map(|(result, _)| *result)
    }

    pub fn surprise(&self, test: &str, failure: &Option<String>) -> Option<String> {
        match (failure, self.gap(test)) {
            (Some(failure), None) => Some(format!("{test} fails: {failure}")),
            (None, Some(_)) => Some(format!("{test} passes now, remove it from spec/gaps.toml")),
            _ => None,
        }
    }

    pub fn mistakes(&self, results: &BTreeMap<&str, Option<String>>) -> Vec<String> {
        let mut mistakes = Vec::new();
        let named: BTreeSet<&str> = self.requirements().flat_map(|r| &r.tests).map(String::as_str).collect();
        let w3c = w3c_tests();
        for test in results.keys().copied().chain(w3c.iter().map(String::as_str)) {
            if !named.contains(test) {
                mistakes.push(format!("{test} belongs to no requirement in spec/requirements.toml"));
            }
        }
        for test in &named {
            if !test.contains('/') && !w3c.contains(*test) {
                mistakes.push(format!("{test} isn't a test of the W3C"));
            }
            if !results.contains_key(test) && self.gap(test).is_none() {
                mistakes.push(format!("{test} has no code and isn't listed in spec/gaps.toml"));
            }
        }
        let mut listed = BTreeSet::new();
        for test in self.gaps.iter().flat_map(|(_, gaps)| gaps).flat_map(|gap| &gap.tests) {
            if !named.contains(test.as_str()) {
                mistakes.push(format!("{test} is only named in spec/gaps.toml"));
            }
            if !listed.insert(test) {
                mistakes.push(format!("{test} is listed twice in spec/gaps.toml"));
            }
        }
        for requirement in self.requirements() {
            if requirement.tests.is_empty() == requirement.why.is_none() {
                mistakes.push(format!(
                    "“{}” needs tests or a reason why it has none",
                    requirement.text
                ));
            }
        }
        mistakes
    }

    fn result(&self, requirement: &Requirement) -> Result {
        let gaps: BTreeSet<_> = requirement.tests.iter().filter_map(|test| self.gap(test)).collect();
        let open = requirement.tests.iter().filter(|test| self.gap(test).is_some()).count();
        match gaps.first() {
            None if requirement.tests.is_empty() => Result::Other,
            None => Result::Done,
            Some(_) if open < requirement.tests.len() => Result::Partly,
            Some(gap) => *gap,
        }
    }

    fn row<'a>(&self, title: &str, requirements: impl Iterator<Item = &'a Requirement>) -> String {
        let results: Vec<_> = requirements.map(|r| self.result(r)).collect();
        let count = |result| results.iter().filter(|r| **r == result).count();
        let counts = RESULTS.map(|(result, ..)| match count(result) {
            0 => String::new(),
            count => count.to_string(),
        });
        format!("| {title} | {} | {} |\n", results.len(), counts.join(" | "))
    }

    pub fn page(&self) -> String {
        let mut page = String::from(INTRO);
        page += "\n## Summary\n\n";
        let signs = RESULTS.map(|(_, sign, text)| format!("{sign} {text}"));
        writeln!(page, "| Part | Requirements | {} |", signs.join(" | ")).unwrap();
        writeln!(page, "| --- |{}", " ---: |".repeat(RESULTS.len() + 1)).unwrap();
        for section in &self.sections {
            let anchor: String = section
                .title
                .to_lowercase()
                .chars()
                .filter(|c| c.is_alphanumeric() || *c == ' ' || *c == '-')
                .map(|c| if c == ' ' { '-' } else { c })
                .collect();
            page += &self.row(&format!("[{}](#{anchor})", section.title), section.requirements.iter());
        }
        page += &self.row("**All**", self.requirements());
        let strict = self
            .requirements()
            .filter(|r| r.level.as_ref().is_some_and(|l| l.starts_with("MUST")));
        page += &self.row("**Only MUST and MUST NOT**", strict);

        page += "\n## What is missing or left out\n";
        for (result, gaps) in self.gaps.iter().filter(|(_, gaps)| !gaps.is_empty()) {
            let (_, sign, text) = RESULTS.iter().find(|(r, ..)| r == result).unwrap();
            let text = if *result == Result::Other {
                "not about apps that show books"
            } else {
                text
            };
            writeln!(page, "\n{sign} {text}:\n").unwrap();
            for gap in gaps {
                writeln!(page, "- {}: {}", gap.why, names(&gap.tests)).unwrap();
            }
        }

        page += "\n## Compared with other apps\n\n";
        page += "The W3C collects [results of other apps](https://github.com/w3c/epub-tests/tree/main/reports), tested by hand. Each line only counts the test books for which the app has a result.\n\n";
        page += "| App | Test books | App passes | This engine passes | Left out here on purpose |\n| --- | ---: | ---: | ---: | ---: |\n";
        page += &self.reports();

        for section in &self.sections {
            writeln!(page, "\n## {}\n", section.title).unwrap();
            if let Some(spec) = &section.spec {
                writeln!(page, "Spec: <{spec}>\n").unwrap();
            }
            let levels = section.requirements.iter().any(|r| r.level.is_some());
            page += if levels {
                "| | Level | Requirement | Tests |\n| --- | --- | --- | --- |\n"
            } else {
                "| | Requirement | Tests |\n| --- | --- | --- |\n"
            };
            for requirement in &section.requirements {
                let sign = self.result(requirement).sign();
                let level = if levels {
                    format!(" {} |", requirement.level.as_deref().unwrap_or(""))
                } else {
                    String::new()
                };
                let text = format!("{}{}", requirement.text, links(section, requirement));
                let tests = requirement.why.clone().unwrap_or_else(|| self.tests(requirement));
                writeln!(page, "| {sign} |{level} {text} | {tests} |").unwrap();
            }
        }
        page
    }

    fn tests(&self, requirement: &Requirement) -> String {
        let partly = self.result(requirement) == Result::Partly;
        let tests = requirement.tests.iter().map(|test| match self.gap(test) {
            Some(gap) if partly => format!("{} `{test}`", gap.sign()),
            _ => format!("`{test}`"),
        });
        tests.collect::<Vec<_>>().join(", ")
    }

    fn reports(&self) -> String {
        let mut rows = Vec::new();
        for entry in std::fs::read_dir(w3c_folder().join("reports")).unwrap() {
            let path = entry.unwrap().path();
            if path.extension().is_none_or(|e| e != "json") {
                continue;
            }
            let Ok(report) = serde_json::from_slice::<Report>(&std::fs::read(&path).unwrap()) else {
                continue;
            };
            let w3c = w3c_tests();
            let known: Vec<_> = report
                .tests
                .iter()
                .filter(|(test, _)| w3c.contains(*test))
                .filter_map(|(test, passes)| Some((test, passes.as_bool()?)))
                .collect();
            if known.len() < 50 {
                continue;
            }
            let app = known.iter().filter(|(_, passes)| *passes).count();
            let ours = known.iter().filter(|(test, _)| self.gap(test).is_none()).count();
            let off = known
                .iter()
                .filter(|(test, _)| self.gap(test) == Some(Result::Off))
                .count();
            let name = report.name.split(" (").next().unwrap();
            rows.push(format!(
                "| {name}, {} | {} | {app} | {ours} | {off} |\n",
                report.variant,
                known.len()
            ));
        }
        rows.sort_by_key(|row| row.to_lowercase());
        rows.concat()
    }
}

fn names(tests: &[String]) -> String {
    tests
        .iter()
        .map(|test| format!("`{test}`"))
        .collect::<Vec<_>>()
        .join(", ")
}

fn links(section: &Section, requirement: &Requirement) -> String {
    if let Some(spec) = &section.spec {
        return requirement
            .at
            .as_ref()
            .map_or(String::new(), |at| format!(" ([spec]({spec}#{at}))"));
    }
    let versions = [("3.3", "33", &requirement.v33), ("3.4", "34", &requirement.v34)];
    let links: Vec<_> = versions
        .iter()
        .filter_map(|(name, version, at)| {
            let at = at.as_ref().or(requirement.at.as_ref())?;
            Some(format!("[{name}](https://www.w3.org/TR/epub-rs-{version}/#{at})"))
        })
        .collect();
    if links.is_empty() {
        String::new()
    } else {
        format!(" ({})", links.join(", "))
    }
}
