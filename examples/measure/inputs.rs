//! The files the arguments name. What cannot be read stays in the list, so
//! it shows up as a failed row instead of ending the run.

use std::fs;
use std::path::{Path, PathBuf};

/// Endings looked for in folders. Opus is among them to be reported.
const AUDIO: [&str; 13] = [
    "aac", "aif", "aiff", "caf", "flac", "m4a", "mka", "mp3", "mp4", "oga", "ogg", "opus", "wav",
];
const LISTS: [&str; 3] = ["m3u", "m3u8", "txt"];
const COMMENT: char = '#';

pub fn collect(args: &[PathBuf]) -> Vec<PathBuf> {
    let mut files = Vec::new();
    for arg in args {
        if arg.is_dir() {
            walk(arg, &mut files);
        } else if has_ending(arg, &LISTS) {
            read_list(arg, &mut files);
        } else {
            files.push(arg.clone());
        }
    }
    files
}

fn has_ending(path: &Path, endings: &[&str]) -> bool {
    let Some(ending) = path.extension().and_then(|ending| ending.to_str()) else {
        return false;
    };
    endings
        .iter()
        .any(|known| ending.eq_ignore_ascii_case(known))
}

/// The audio files below `dir`, sorted. Linked folders are not followed, so
/// a loop cannot occur.
fn walk(dir: &Path, files: &mut Vec<PathBuf>) {
    let Ok(entries) = fs::read_dir(dir) else {
        files.push(dir.to_path_buf());
        return;
    };
    let mut entries: Vec<_> = entries.flatten().collect();
    entries.sort_by_key(|entry| entry.file_name());

    for entry in entries {
        let path = entry.path();
        if entry.file_type().is_ok_and(|kind| kind.is_dir()) {
            walk(&path, files);
        } else if has_ending(&path, &AUDIO) {
            files.push(path);
        }
    }
}

/// One path per line, relative ones from the list's folder. `#` starts a
/// comment line, which covers m3u's directives.
fn read_list(list: &Path, files: &mut Vec<PathBuf>) {
    let Ok(bytes) = fs::read(list) else {
        files.push(list.to_path_buf());
        return;
    };
    let text = String::from_utf8_lossy(&bytes);
    let base = list.parent().unwrap_or(Path::new(""));

    let lines = text.trim_start_matches('\u{feff}').lines().map(str::trim);
    for line in lines.filter(|line| !line.is_empty() && !line.starts_with(COMMENT)) {
        files.push(base.join(line));
    }
}
