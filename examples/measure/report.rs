//! Runs the plugin's analysis on files and prints what it says.

use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::analysis::{Reach, beats_at, doubt};
use crate::decode;
use crate::host::{Clip, End, Host};
use crate::key::{Key, Mode};
use crate::record::EndBeats;

pub const MIXED: &str = "mixed";
pub const NO_BEAT: &str = "no steady beat";
const NONE: &str = "-";
const TONICS: [&str; 12] = [
    "C", "C#", "D", "D#", "E", "F", "F#", "G", "G#", "A", "A#", "B",
];
const HEADINGS: [&str; 8] = [
    "End",
    "BPM",
    "Tag BPM",
    "Tempo conf",
    "Bar conf",
    "Downbeat",
    "Key",
    "Result",
];

/// Files stand in for the library: a track's key is its path, and nothing is
/// kept, so every run analyses anew.
struct Files;

impl Host for Files {
    fn excerpt(&self, track: &str, end: End, seconds: f32) -> Result<Clip, String> {
        decode::excerpt(Path::new(track), end, seconds)
    }

    fn stored(&self, _: &str) -> Result<Option<Vec<u8>>, String> {
        Ok(None)
    }

    fn store(&self, _: &str, _: &[u8]) -> Result<(), String> {
        Ok(())
    }

    fn trim(&self, _: u32) -> Result<(), String> {
        Ok(())
    }

    fn tempos(&self, tracks: &[String]) -> Result<Vec<Option<f32>>, String> {
        let tag = |track: &String| decode::tagged_bpm(Path::new(track));
        Ok(tracks.iter().map(tag).collect())
    }
}

/// What the plugin makes of one end of a track.
pub struct Row {
    pub end: End,
    pub beats: Option<EndBeats>,
    pub tag: Option<f32>,
    /// `MIXED`, or why not.
    pub result: String,
}

/// The start and the end of the track in `path`.
pub fn measure(path: &Path) -> [Row; 2] {
    // The trait names tracks by text; a path that is none fails to open.
    let track = path.to_string_lossy().into_owned();
    let tempos = Files.tempos(std::slice::from_ref(&track));
    let tag = tempos
        .ok()
        .and_then(|tags| tags.into_iter().next().flatten());

    [End::Head, End::Tail].map(|end| {
        let found = beats_at(&Files, &track, end, Reach::Usual, 0);
        let result = match &found {
            Ok(Some(beats)) => doubt(beats, tag).map_or(MIXED.into(), |doubt| doubt.to_string()),
            Ok(None) => NO_BEAT.into(),
            Err(error) => error.clone(),
        };
        Row {
            end,
            beats: found.ok().flatten(),
            tag,
            result,
        }
    })
}

/// The table, a row as soon as it is measured, then a count per result.
pub fn print(files: &[PathBuf]) {
    let base = common_dir(files);
    let names: Vec<String> = files
        .iter()
        .map(|file| {
            file.strip_prefix(&base)
                .unwrap_or(file)
                .display()
                .to_string()
        })
        .collect();
    let width = names.iter().map(|name| name.chars().count()).max();
    let width = width.unwrap_or(0).max("File".len());

    println!("{}", line("File", width, HEADINGS.map(String::from)));
    let mut counts: BTreeMap<String, usize> = BTreeMap::new();
    for (file, name) in files.iter().zip(&names) {
        for row in measure(file) {
            println!("{}", line(name, width, cells(&row)));
            *counts.entry(row.result).or_default() += 1;
        }
    }

    println!("\nTrack ends by result ({} tracks):", files.len());
    for (result, count) in counts {
        println!("{count:>6}  {result}");
    }
}

/// The folder all `files` lie in, left out of the names.
fn common_dir(files: &[PathBuf]) -> PathBuf {
    let mut parents = files.iter().filter_map(|file| file.parent());
    let Some(first) = parents.next() else {
        return PathBuf::new();
    };
    parents.fold(first.to_path_buf(), |mut common, parent| {
        while !parent.starts_with(&common) && common.pop() {}
        common
    })
}

fn line(name: &str, width: usize, cells: [String; 8]) -> String {
    let [end, bpm, tag, tempo, bar, downbeat, key, result] = cells;
    format!(
        "{name:<width$}  {end:<5}  {bpm:>6}  {tag:>7}  {tempo:>10}  {bar:>8}  {downbeat:>8}  {key:<6}  {result}"
    )
}

fn cells(row: &Row) -> [String; 8] {
    let beats = row.beats.as_ref();
    let number = |value: Option<f32>, digits: usize| {
        value.map_or(NONE.into(), |value| format!("{value:.digits$}"))
    };
    // The downbeat next to the track's edge: the first one, or the last.
    let downbeat = beats.and_then(|beats| match row.end {
        End::Head => beats.downbeats.first(),
        End::Tail => beats.downbeats.last(),
    });
    let end = match row.end {
        End::Head => "start",
        End::Tail => "end",
    };

    [
        end.into(),
        number(beats.map(|beats| beats.bpm), 1),
        number(row.tag, 1),
        number(beats.map(|beats| beats.confidence), 2),
        number(beats.map(|beats| beats.downbeat_confidence), 2),
        downbeat.map_or(NONE.into(), |seconds| clock(*seconds)),
        beats
            .and_then(|beats| beats.key)
            .map_or(NONE.into(), key_name),
        row.result.clone(),
    ]
}

/// Seconds as m:ss.ss. Example: 125.5 is "2:05.50".
pub fn clock(seconds: f64) -> String {
    const PER_SECOND: u64 = 100;
    const PER_MINUTE: u64 = 60 * PER_SECOND;

    // Rounded first, so 59.999 s reads 1:00.00 and not 0:60.00.
    let total = (seconds.max(0.) * PER_SECOND as f64).round() as u64;
    let (minutes, rest) = (total / PER_MINUTE, total % PER_MINUTE);
    format!(
        "{minutes}:{:02}.{:02}",
        rest / PER_SECOND,
        rest % PER_SECOND
    )
}

fn key_name(key: Key) -> String {
    let mode = match key.mode {
        Mode::Major => "maj",
        Mode::Minor => "min",
    };
    let tonic = TONICS.get(usize::from(key.tonic)).unwrap_or(&NONE);
    format!("{tonic} {mode}")
}
