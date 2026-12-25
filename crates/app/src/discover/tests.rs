use std::sync::atomic::{AtomicUsize, Ordering};

use tempfile::TempDir;

use super::*;

fn state() -> (TempDir, AppState) {
    let dir = tempfile::tempdir().unwrap();
    let state = AppState::load(&dir.path().join("config"), &dir.path().join("cache"));
    (dir, state)
}

fn block<T>(future: impl Future<Output = T>) -> T {
    tokio::runtime::Builder::new_current_thread()
        .enable_all()
        .build()
        .unwrap()
        .block_on(future)
}

fn item(key: &str) -> DiscoverItem {
    DiscoverItem {
        key: key.into(),
        title: key.into(),
        ..Default::default()
    }
}

fn down() -> sources::Error {
    sources::Error::Unexpected("the source".into())
}

fn keys(items: &[DiscoverItem]) -> Vec<&str> {
    items.iter().map(|i| i.key.as_str()).collect()
}

#[test]
fn a_fresh_answer_is_served_without_asking_again() {
    let (_dir, state) = state();
    let asked = AtomicUsize::new(0);
    let fetch = async |_: &reqwest::Client| {
        asked.fetch_add(1, Ordering::SeqCst);
        Ok(vec![item("a")])
    };
    let first: Vec<DiscoverItem> = block(cached(&state, "k", CHART_TTL, fetch)).unwrap();
    let again: Vec<DiscoverItem> = block(cached(&state, "k", CHART_TTL, fetch)).unwrap();
    assert_eq!((keys(&first), keys(&again)), (vec!["a"], vec!["a"]));
    assert_eq!(asked.load(Ordering::SeqCst), 1);

    let other: Vec<DiscoverItem> = block(cached(&state, "other", CHART_TTL, fetch)).unwrap();
    assert_eq!(keys(&other), ["a"]);
    assert_eq!(asked.load(Ordering::SeqCst), 2);
}

#[test]
fn an_old_answer_is_replaced_or_kept_when_the_source_is_down() {
    let (_dir, state) = state();
    seed(
        &state,
        "k",
        &[item("old")],
        CHART_TTL + Duration::from_secs(60),
    );
    let kept: Vec<DiscoverItem> =
        block(cached(&state, "k", CHART_TTL, async |_| Err(down()))).unwrap();
    assert_eq!(keys(&kept), ["old"]);

    let new: Vec<DiscoverItem> = block(cached(&state, "k", CHART_TTL, async |_| {
        Ok(vec![item("new")])
    }))
    .unwrap();
    assert_eq!(keys(&new), ["new"]);
    let served: Vec<DiscoverItem> =
        block(cached(&state, "k", CHART_TTL, async |_| Err(down()))).unwrap();
    assert_eq!(keys(&served), ["new"]);

    seed(
        &state,
        "young",
        &[item("young")],
        CHART_TTL - Duration::from_secs(60),
    );
    let young: Vec<DiscoverItem> =
        block(cached(&state, "young", CHART_TTL, async |_| Err(down()))).unwrap();
    assert_eq!(keys(&young), ["young"]);
}

#[test]
fn a_source_that_is_down_with_nothing_kept_is_an_error() {
    let (_dir, state) = state();
    let missing: R<Vec<DiscoverItem>> =
        block(cached(&state, "k", CHART_TTL, async |_| Err(down())));
    assert!(missing.unwrap_err().contains("the source"));

    let file = cache_file(&state.cache_dir.join("discover"), "broken");
    std::fs::create_dir_all(file.parent().unwrap()).unwrap();
    std::fs::write(&file, b"{not json").unwrap();
    let broken: R<Vec<DiscoverItem>> =
        block(cached(&state, "broken", CHART_TTL, async |_| Err(down())));
    assert!(broken.is_err());
    let mended: Vec<DiscoverItem> = block(cached(&state, "broken", CHART_TTL, async |_| {
        Ok(vec![item("ok")])
    }))
    .unwrap();
    assert_eq!(keys(&mended), ["ok"]);
}

#[test]
fn requests_are_spaced_out() {
    let (_dir, state) = state();
    block(async {
        let started = Instant::now();
        for key in ["a", "b", "c"] {
            let _: Vec<DiscoverItem> = cached(&state, key, CHART_TTL, async |_| Ok(Vec::new()))
                .await
                .unwrap();
        }
        assert!(started.elapsed() >= GAP * 2, "{:?}", started.elapsed());
    });
}

#[test]
fn answers_nobody_asked_for_in_months_are_deleted() {
    let (_dir, state) = state();
    seed(
        &state,
        "old",
        &[item("old")],
        KEPT + Duration::from_secs(60),
    );
    seed(&state, "stale", &[item("stale")], CHART_TTL * 3);
    discover_shelves(&state, 0, None, None);
    let kept = |key: &str| cache_file(&state.cache_dir.join("discover"), key).exists();
    assert!(!kept("old"));
    assert!(kept("stale"));
}

#[test]
fn every_source_is_paced_on_its_own() {
    let keys = [
        "ol-trending",
        "audible-best-de",
        "apple-ebooks-ch",
        "gutenberg-popular-en",
        "wikidata-awards",
    ];
    assert_eq!(lane("gutenberg-find-emma"), 2);
    assert_eq!(keys.map(lane), [4, 0, 1, 2, 3]);
    assert_eq!(lane("audible-sims-de-B1-next"), lane("audible-find-de-a-b"));
    assert_eq!(lane("ol-search-newest-x"), lane("ol-work-OL1W"));
}

#[test]
fn shelves_follow_the_scope_and_name_the_country() {
    let (_dir, state) = state();
    let ids = |scope, country: &str| -> Vec<String> {
        discover_shelves(&state, 0, scope, Some(country.into()))
            .into_iter()
            .map(|s| s.id)
            .collect()
    };
    assert_eq!(
        ids(Some(Scope::All), "ch"),
        [
            "trending",
            "apple-ebooks",
            "awards",
            "free-classics",
            "audible-best",
            "apple-audiobooks"
        ]
    );
    assert_eq!(ids(None, "ch").len(), 6);
    assert_eq!(
        ids(Some(Scope::Ebooks), "ch"),
        ["trending", "apple-ebooks", "awards", "free-classics"]
    );
    assert_eq!(
        ids(Some(Scope::Audiobooks), "ch"),
        ["audible-best", "apple-audiobooks"]
    );

    let reasons = |country: Option<&str>| -> Vec<String> {
        discover_shelves(&state, 0, Some(Scope::All), country.map(str::to_string))
            .into_iter()
            .filter_map(|s| s.reason)
            .collect()
    };
    let swiss = reasons(Some("CH"));
    assert_eq!(swiss[1], "Apple Books chart for Switzerland");
    assert_eq!(swiss[4], "Bestsellers on audible.de");
    for unknown in [None, Some("zz"), Some("../etc")] {
        let fallback = reasons(unknown);
        assert_eq!(fallback[1], "Apple Books chart for United States");
        assert_eq!(fallback[4], "Bestsellers on audible.com");
    }
}

#[test]
fn a_saved_book_is_cut_down_to_safe_fields() {
    let long = "x".repeat(MAX_TEXT + 50);
    let tidied = tidy(DiscoverItem {
        key: " ol:OL1W ".into(),
        title: format!("  {long}  "),
        authors: (0..40)
            .map(|n| format!("Author {n}"))
            .chain(["".into()])
            .collect(),
        description: Some("d".repeat(MAX_DESCRIPTION + 1)),
        cover_url: Some("http://insecure.example/c.jpg".into()),
        url: Some("javascript:alert(1)".into()),
        rating: Some(99.0),
        series_index: Some(f64::NAN),
        links: vec![DiscoverLink {
            label: "x".into(),
            url: "https://evil.example".into(),
        }],
        owned: Some(3),
        mark: Some(DiscoverMark::Want),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(tidied.key, "ol:OL1W");
    assert_eq!(tidied.title.len(), MAX_TEXT);
    assert_eq!(tidied.authors.len(), MAX_LIST);
    assert_eq!(tidied.description.unwrap().len(), MAX_DESCRIPTION);
    assert_eq!(
        (tidied.cover_url, tidied.url, tidied.rating),
        (None, None, None)
    );
    assert_eq!(tidied.series_index, None);
    assert!(tidied.links.is_empty());
    assert_eq!((tidied.owned, tidied.mark), (None, None));

    let kept = tidy(DiscoverItem {
        key: "apple:1".into(),
        title: "Ünïcödé title".into(),
        cover_url: Some("https://example.org/c.jpg".into()),
        url: Some("https://books.apple.com/x".into()),
        rating: Some(4.5),
        ..Default::default()
    })
    .unwrap();
    assert_eq!(kept.title, "Ünïcödé title");
    assert!(kept.cover_url.is_some() && kept.url.is_some());
    assert_eq!(kept.rating, Some(4.5));

    assert!(
        tidy(DiscoverItem {
            key: "k".into(),
            title: "  ".into(),
            ..Default::default()
        })
        .is_err()
    );
    assert_eq!(clip("ééé", 2), "éé");
}
