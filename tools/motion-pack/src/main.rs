//! Packs `tools/motion` (GLB models and clips, JSON sheets) into the small
//! files `crates/motion` embeds:
//!
//! ```sh
//! cargo run --release -p motion-pack
//! ```
//!
//! Bodies keep every triangle; the training clothes are cut into them.
//! Equipment is simplified, since a phone shows it a few hundred pixels
//! wide. `cargo test -p motion-pack` fails when the embedded files are not
//! what the sources give.

mod gltf;
mod outfit;
mod pack;
mod simplify;

use std::path::{Path, PathBuf};
use std::process::ExitCode;

/// The workspace root.
fn root() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("../..")
}

fn main() -> ExitCode {
    let assets = root().join("crates/motion/assets");
    let packed = match pack::all(&root().join("tools/motion")) {
        Ok(packed) => packed,
        Err(error) => {
            eprintln!("{error}");
            return ExitCode::FAILURE;
        }
    };
    for (name, bytes) in packed {
        let path = assets.join(&name);
        if let Err(error) = std::fs::write(&path, &bytes) {
            eprintln!("{}: {error}", path.display());
            return ExitCode::FAILURE;
        }
        println!("{name}: {} bytes", bytes.len());
    }
    ExitCode::SUCCESS
}

#[cfg(test)]
#[expect(clippy::unwrap_used, reason = "tests: a panic is the failure report")]
mod tests {
    use super::*;

    #[test]
    fn the_embedded_files_are_what_the_sources_give() {
        let packed = pack::all(&root().join("tools/motion")).unwrap();
        let assets = root().join("crates/motion/assets");
        for (name, bytes) in &packed {
            let embedded = std::fs::read(assets.join(name)).unwrap();
            assert!(
                embedded == *bytes,
                "{name} is stale: run `cargo run -p motion-pack`"
            );
        }
        assert_eq!(std::fs::read_dir(assets).unwrap().count(), packed.len());
    }
}
