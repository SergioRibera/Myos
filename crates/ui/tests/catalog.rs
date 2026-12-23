//! The screens' catalogs: every language has every message (the build
//! checks too), and every message id the sources name exists in each
//! language.

/// Literals shaped like ids that are not messages: navigation codes and
/// thread names.
const NOT_MESSAGES: [&str; 4] = [
    "library-muscle",
    "myos-health-import",
    "myos-reopen",
    "myos-ui-language",
];

/// Every Rust source of the crate.
fn sources() -> Vec<String> {
    let mut files = Vec::new();
    let mut dirs = vec![std::path::PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("src")];
    while let Some(dir) = dirs.pop() {
        for entry in std::fs::read_dir(&dir).expect("source dir") {
            let path = entry.expect("entry").path();
            if path.is_dir() {
                dirs.push(path);
            } else if path.extension().is_some_and(|ext| ext == "rs") {
                files.push(std::fs::read_to_string(&path).expect("source"));
            }
        }
    }
    files
}

/// String literals shaped like message ids (`word-word…`).
fn ids(source: &str) -> Vec<&str> {
    source
        .split('"')
        .skip(1)
        .step_by(2)
        .filter(|text| {
            let mut parts = text.split('-');
            parts.next().is_some_and(|first| {
                !first.is_empty() && first.chars().all(|c| c.is_ascii_lowercase())
            }) && parts.clone().count() > 0
                && parts.all(|part| {
                    !part.is_empty()
                        && part
                            .chars()
                            .all(|c| c.is_ascii_lowercase() || c.is_ascii_digit())
                })
        })
        .collect()
}

#[test]
fn the_catalogs_pass_their_checks() {
    let catalog = myos_ui::catalog();
    assert!(catalog.languages().len() >= 2, "en and es");
    let report = catalog.check();
    assert!(report.is_clean(), "{report:?}");
}

#[test]
fn every_id_the_screens_use_exists_in_every_language() {
    let catalog = myos_ui::catalog();
    let mut checked = 0;
    for source in sources() {
        for id in ids(&source) {
            if NOT_MESSAGES.contains(&id) {
                continue;
            }
            for language in catalog.languages() {
                assert!(
                    catalog.has(&language, id),
                    "{id} is missing in {language:?}"
                );
            }
            checked += 1;
        }
    }
    assert!(
        checked > 300,
        "the scan found the screens' messages ({checked})"
    );
}
