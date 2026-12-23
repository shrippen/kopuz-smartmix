//! Measures what the plugin would hear in audio files on disk.
//!
//! ```text
//! files, folders, lists -> decode (as kopuz does) -> analysis::beats_at
//!                       -> analysis::doubt -> table, then a count per result
//! ```
//! The plugin is a cdylib, so its modules are compiled in here by path.

// A command-line tool: its output is the point.
#![allow(clippy::print_stdout, clippy::print_stderr)]
// The plugin's modules hold much that measuring does not call.
#![allow(dead_code)]

#[path = "../../src/analysis.rs"]
mod analysis;
#[path = "../../src/host.rs"]
mod host;
#[path = "../../src/key.rs"]
mod key;
#[path = "../../src/record.rs"]
mod record;
#[path = "../../src/style.rs"]
mod style;

// A module loaded by path looks for its children next to itself. Declared
// inside this one, audiomuse.rs finds them in src/audiomuse/ as in the plugin.
#[path = "../../src"]
mod plugin {
    pub mod audiomuse;
}
use plugin::audiomuse;

mod decode;
mod inputs;
mod report;
#[cfg(test)]
mod tests;

use std::env;
use std::path::PathBuf;
use std::process::ExitCode;

const USAGE: &str =
    "Usage: cargo run --release --example measure -- <file|folder|list.m3u|list.txt> ...
Prints tempo, bars, key and whether the plugin would mix, for both ends of each track.";
const USAGE_ERROR: u8 = 2;

fn main() -> ExitCode {
    let args: Vec<PathBuf> = env::args_os().skip(1).map(PathBuf::from).collect();
    if args.is_empty() {
        eprintln!("{USAGE}");
        return ExitCode::from(USAGE_ERROR);
    }

    report::print(&inputs::collect(&args));
    ExitCode::SUCCESS
}
