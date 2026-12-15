//! Writes Kition Doc's own `.docx` files for a matrix of comment scenarios, one file each, named
//! after its scenario (`matrix.rs` lists them), for a conformance checker to read:
//!
//! ```sh
//! cargo run -p kition-doc-kit --example comment-samples -- <out-dir> [scenario ...]
//! cargo run -p kition-doc-kit --example comment-samples -- <out-dir> --inputs <dir>
//! ```
//!
//! With `--inputs`, it writes no scenario: every `.docx` in `<dir>` is opened, given one new reply
//! on its first thread, and saved under its own name in `<out-dir>`. Every file written is opened
//! again and must list the threads it listed before it was saved; the run ends with an error when
//! one does not (every file is written all the same).

use std::path::{Path, PathBuf};

mod matrix;

const USAGE: &str = "usage: comment-samples <out-dir> [scenario ...] | <out-dir> --inputs <dir>";

fn main() -> Result<(), String> {
    let mut args = std::env::args().skip(1);
    let out = PathBuf::from(args.next().ok_or(USAGE)?);
    let (mut inputs, mut only) = (None, Vec::new());
    while let Some(arg) = args.next() {
        match arg.as_str() {
            "--inputs" => inputs = Some(PathBuf::from(args.next().ok_or(USAGE)?)),
            "--help" | "-h" => return Err(USAGE.into()),
            _ => only.push(arg),
        }
    }
    std::fs::create_dir_all(&out).map_err(|error| format!("{}: {error}", out.display()))?;
    let failed = match inputs {
        Some(dir) => round_trips(&dir, &out)?,
        None => scenarios(&out, &only)?,
    };
    if failed.is_empty() { Ok(()) } else { Err(format!("{} file(s) failed: {}", failed.len(), failed.join(", "))) }
}

fn write(out: &Path, name: &str, bytes: &[u8]) -> Result<(), String> {
    std::fs::write(out.join(name), bytes).map_err(|error| format!("{name}: {error}"))
}

/// Every scenario (or those named), each saved as `<scenario>.docx`; the names of those that failed.
fn scenarios(out: &Path, only: &[String]) -> Result<Vec<String>, String> {
    let mut failed = Vec::new();
    for scenario in matrix::SCENARIOS {
        if !only.is_empty() && !only.iter().any(|name| name == scenario.name) {
            continue;
        }
        let name = format!("{}.docx", scenario.name);
        let result = matrix::sample(scenario).and_then(|(bytes, before)| {
            write(out, &name, &bytes)?;
            matrix::reopens(&name, &bytes, &before)
        });
        match result {
            Ok(()) => println!("wrote {name}"),
            Err(error) => {
                eprintln!("FAILED {name}: {error}");
                failed.push(name);
            }
        }
    }
    Ok(failed)
}

/// Every `.docx` in `dir`, round-tripped into `out` under its own name; the names that failed.
fn round_trips(dir: &Path, out: &Path) -> Result<Vec<String>, String> {
    let mut files: Vec<PathBuf> = std::fs::read_dir(dir)
        .map_err(|error| format!("{}: {error}", dir.display()))?
        .filter_map(|entry| entry.ok().map(|entry| entry.path()))
        .filter(|path| path.is_file() && path.extension().is_some_and(|ext| ext.eq_ignore_ascii_case("docx")))
        .collect();
    files.sort();
    let mut failed = Vec::new();
    for path in files {
        let name = path.file_name().map(|name| name.to_string_lossy().into_owned()).unwrap_or_default();
        let result = std::fs::read(&path).map_err(|error| error.to_string()).and_then(|bytes| {
            let (saved, before) = matrix::round_trip(&name, &bytes)?;
            write(out, &name, &saved)?;
            matrix::reopens(&name, &saved, &before).map(|()| before.len())
        });
        match result {
            Ok(threads) => println!("wrote {name} ({threads} threads)"),
            Err(error) => {
                eprintln!("FAILED {name}: {error}");
                failed.push(name);
            }
        }
    }
    Ok(failed)
}
