//! Writes `crates/ui/assets/licenses.tsv`: every package the app binary
//! links (normal dependencies of the `myos` package, on every target),
//! with its version and license, from `cargo metadata`. The app embeds the
//! file and shows it offline (Ajustes › Acerca de).
//!
//! `cargo run -p licenses` rewrites it; `cargo run -p licenses -- --check`
//! fails when it is out of date.

use std::collections::{BTreeSet, HashMap};
use std::path::PathBuf;
use std::process::{Command, ExitCode};

use serde_json::Value;

/// The package whose dependencies are listed.
const ROOT: &str = "myos";
/// Where the list goes, from the workspace root.
const OUT: &str = "crates/ui/assets/licenses.tsv";

#[derive(Debug)]
enum Failure {
    Metadata(String),
    Shape(&'static str),
    Write(std::io::Error),
    Stale,
}

impl std::fmt::Display for Failure {
    fn fmt(&self, f: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        match self {
            Self::Metadata(why) => write!(f, "cargo metadata failed: {why}"),
            Self::Shape(what) => write!(f, "unexpected cargo metadata: {what}"),
            Self::Write(err) => write!(f, "cannot write {OUT}: {err}"),
            Self::Stale => write!(f, "{OUT} is out of date: run `cargo run -p licenses`"),
        }
    }
}

fn metadata() -> Result<Value, Failure> {
    let cargo = std::env::var_os("CARGO").unwrap_or_else(|| "cargo".into());
    let output = Command::new(cargo)
        .args(["metadata", "--format-version", "1", "--locked"])
        .output()
        .map_err(|err| Failure::Metadata(err.to_string()))?;
    if !output.status.success() {
        return Err(Failure::Metadata(
            String::from_utf8_lossy(&output.stderr).into_owned(),
        ));
    }
    serde_json::from_slice(&output.stdout).map_err(|err| Failure::Metadata(err.to_string()))
}

/// `name\tversion\tlicense` lines of the packages `ROOT` links, sorted.
fn lines(metadata: &Value) -> Result<(PathBuf, Vec<String>), Failure> {
    let packages = metadata["packages"]
        .as_array()
        .ok_or(Failure::Shape("packages"))?;
    let members: BTreeSet<&str> = metadata["workspace_members"]
        .as_array()
        .ok_or(Failure::Shape("workspace_members"))?
        .iter()
        .filter_map(Value::as_str)
        .collect();
    let by_id: HashMap<&str, &Value> = packages
        .iter()
        .filter_map(|package| Some((package["id"].as_str()?, package)))
        .collect();
    let nodes: HashMap<&str, &Value> = metadata["resolve"]["nodes"]
        .as_array()
        .ok_or(Failure::Shape("resolve"))?
        .iter()
        .filter_map(|node| Some((node["id"].as_str()?, node)))
        .collect();
    let root = packages
        .iter()
        .find(|package| {
            package["name"] == ROOT && members.contains(package["id"].as_str().unwrap_or_default())
        })
        .and_then(|package| package["id"].as_str())
        .ok_or(Failure::Shape("root package"))?;
    let mut seen = BTreeSet::new();
    let mut queue = vec![root];
    while let Some(id) = queue.pop() {
        if !seen.insert(id) {
            continue;
        }
        let Some(node) = nodes.get(id) else { continue };
        for dep in node["deps"].as_array().into_iter().flatten() {
            // Normal (linked) dependencies only: build scripts and tests
            // do not ship.
            let normal = dep["dep_kinds"]
                .as_array()
                .into_iter()
                .flatten()
                .any(|kind| kind["kind"].is_null());
            if normal && let Some(next) = dep["pkg"].as_str() {
                queue.push(next);
            }
        }
    }
    let mut lines: Vec<String> = seen
        .into_iter()
        .filter(|id| !members.contains(id))
        .filter_map(|id| by_id.get(id))
        .map(|package| {
            let license = package["license"]
                .as_str()
                .map_or_else(|| "see its repository".to_owned(), str::to_owned);
            format!(
                "{}\t{}\t{}",
                package["name"].as_str().unwrap_or_default(),
                package["version"].as_str().unwrap_or_default(),
                license.replace('/', " OR ")
            )
        })
        .collect();
    lines.sort();
    lines.dedup();
    let root_dir = metadata["workspace_root"]
        .as_str()
        .ok_or(Failure::Shape("workspace_root"))?;
    Ok((PathBuf::from(root_dir), lines))
}

fn run(check: bool) -> Result<(), Failure> {
    let (root, lines) = lines(&metadata()?)?;
    let text = format!("{}\n", lines.join("\n"));
    let path = root.join(OUT);
    if check {
        let current = std::fs::read_to_string(&path).unwrap_or_default();
        return if current == text {
            Ok(())
        } else {
            Err(Failure::Stale)
        };
    }
    std::fs::write(&path, text).map_err(Failure::Write)
}

fn main() -> ExitCode {
    let check = std::env::args().any(|arg| arg == "--check");
    match run(check) {
        Ok(()) => ExitCode::SUCCESS,
        Err(failure) => {
            #[expect(clippy::print_stderr, reason = "a command-line tool reports here")]
            {
                eprintln!("{failure}");
            }
            ExitCode::FAILURE
        }
    }
}
