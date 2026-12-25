mod cfi;
mod container;
mod content;
mod coverage;
mod css;
mod layout;
mod nav;
mod package;
mod resources;
mod speech;
mod view;
mod w3c;

use std::cell::{Cell, RefCell};
use std::collections::BTreeMap;
use std::panic;
use std::process::ExitCode;
use std::sync::Mutex;
use std::sync::atomic::{AtomicUsize, Ordering};

use coverage::Coverage;

pub type Case = (&'static str, fn(&str));

thread_local! {
    static NAME: Cell<&'static str> = const { Cell::new("") };
    static MESSAGE: RefCell<String> = const { RefCell::new(String::new()) };
}

fn run(cases: &[Case]) -> BTreeMap<&'static str, Option<String>> {
    panic::set_hook(Box::new(|info| {
        let place = info
            .location()
            .map_or(String::new(), |l| format!("{}:{}: ", l.file(), l.line()));
        let text = info.payload_as_str().unwrap_or("panic");
        MESSAGE.set(format!("{place}{text}"));
    }));
    let results = Mutex::new(BTreeMap::new());
    let next = AtomicUsize::new(0);
    std::thread::scope(|scope| {
        for _ in 0..std::thread::available_parallelism().map_or(4, |n| n.get()) {
            scope.spawn(|| {
                while let Some((name, check)) = cases.get(next.fetch_add(1, Ordering::Relaxed)) {
                    NAME.set(name);
                    let failure = panic::catch_unwind(|| check(name)).err().map(|_| MESSAGE.take());
                    results.lock().unwrap().insert(*name, failure);
                }
            });
        }
    });
    let _ = panic::take_hook();
    results.into_inner().unwrap()
}

fn main() -> ExitCode {
    let filter: Vec<String> = std::env::args().skip(1).filter(|arg| !arg.starts_with('-')).collect();
    let cases: Vec<Case> = [
        w3c::CASES,
        container::CASES,
        package::CASES,
        layout::CASES,
        resources::CASES,
        content::CASES,
        css::CASES,
        nav::CASES,
        cfi::CASES,
        speech::CASES,
    ]
    .concat()
    .into_iter()
    .filter(|(name, _)| filter.is_empty() || filter.iter().any(|f| name.contains(f.as_str())))
    .collect();
    if !view::w3c_folder().exists() {
        println!("The test books are missing, run reader/spec/fetch.sh");
        return ExitCode::FAILURE;
    }
    if std::env::var_os("FONTCONFIG_FILE").is_none() {
        unsafe { std::env::set_var("FONTCONFIG_FILE", view::w3c_folder().join("../fonts.conf")) };
    }
    let coverage = Coverage::load();
    let results = run(&cases);
    for (name, failure) in results.iter().filter(|_| !filter.is_empty()) {
        println!("{name}: {}", failure.as_deref().unwrap_or("ok"));
    }
    let mut problems: Vec<String> = results
        .iter()
        .filter_map(|(name, failure)| coverage.surprise(name, failure))
        .collect();
    if filter.is_empty() {
        problems.extend(coverage.mistakes(&results));
        let path = view::w3c_folder().join("../../SPEC.md");
        let page = coverage.page();
        if problems.is_empty() && std::env::var_os("UPDATE").is_some() {
            std::fs::write(&path, &page).unwrap();
        } else if problems.is_empty() && std::fs::read_to_string(&path).ok().as_ref() != Some(&page) {
            problems.push("SPEC.md is out of date, run the test again with UPDATE=1".to_owned());
        }
    }
    let failed = results.values().filter(|failure| failure.is_some()).count();
    println!("{} of {} spec tests pass", results.len() - failed, results.len());
    if problems.is_empty() {
        return ExitCode::SUCCESS;
    }
    println!("\n{} problems:", problems.len());
    problems.iter().for_each(|problem| println!("{problem}"));
    ExitCode::FAILURE
}
