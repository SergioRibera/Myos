//! The release script's choice of the catalog to bundle follows the schemas
//! this build reads.
#![expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]

use std::io::Write as _;
use std::path::PathBuf;
use std::process::{Command, Stdio};

use myos_store::catalog::{CATALOG_MIN_SCHEMA_VERSION, CATALOG_SCHEMA_VERSION, Reference};

fn root() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("../..")
}

/// Runs `catalog-pick.sh` with `lines` ("<tag> <schema>", newest first).
fn pick(current: u32, oldest: u32, lines: &str) -> Option<String> {
    let mut child = Command::new("bash")
        .arg(root().join(".github/scripts/catalog-pick.sh"))
        .args([current.to_string(), oldest.to_string()])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(lines.as_bytes())
        .unwrap();
    let out = child.wait_with_output().unwrap();
    out.status
        .success()
        .then(|| String::from_utf8(out.stdout).unwrap().trim().to_owned())
}

#[test]
fn the_current_schema_is_preferred_over_a_newer_readable_one() {
    let lines = "catalog-v9 3\ncatalog-v8 4\ncatalog-v7 4\n";
    assert_eq!(pick(4, 3, lines).as_deref(), Some("catalog-v8"));
}

#[test]
fn an_older_readable_schema_is_taken_while_none_of_the_current_exists() {
    let lines = "catalog-v9 5\ncatalog-v8 3\ncatalog-v7 3\ncatalog-v6 2\n";
    assert_eq!(pick(4, 3, lines).as_deref(), Some("catalog-v8"));
}

#[test]
fn nothing_readable_fails() {
    assert_eq!(
        pick(4, 3, "catalog-v9 5\ncatalog-v8 2\ncatalog-v7 x\n"),
        None
    );
    assert_eq!(pick(4, 3, ""), None);
}

#[test]
fn the_script_reads_the_constants_it_needs() {
    let source = std::fs::read_to_string(root().join("crates/store/src/catalog.rs")).unwrap();
    for (name, value) in [
        ("CATALOG_SCHEMA_VERSION", CATALOG_SCHEMA_VERSION),
        ("CATALOG_MIN_SCHEMA_VERSION", CATALOG_MIN_SCHEMA_VERSION),
    ] {
        // The exact line `fetch-catalog.sh` matches with sed.
        let line = format!("pub const {name}: u32 = {value};");
        assert!(source.lines().any(|l| l == line), "{line}");
    }
    let script = std::fs::read_to_string(root().join(".github/scripts/fetch-catalog.sh")).unwrap();
    assert!(script.contains("CATALOG_MIN_SCHEMA_VERSION"));
    assert!(script.contains("catalog-pick.sh"));
    for schema in CATALOG_MIN_SCHEMA_VERSION..=CATALOG_SCHEMA_VERSION {
        assert!(Reference::Catalog.reads(schema), "{schema}");
    }
}
