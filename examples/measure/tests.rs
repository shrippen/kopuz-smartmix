//! Runs the tool on WAV files made here, so no music sits in the repository.

use std::f32::consts::TAU;
use std::fs;
use std::path::{Path, PathBuf};

use crate::analysis::Doubt;
use crate::inputs::collect;
use crate::report::{MIXED, clock, measure};

const RATE: u32 = 44_100;
const SECONDS: f64 = 90.;
const BPM: f32 = 128.;

/// A folder of its own for one test, removed when the test ends.
struct Scratch(PathBuf);

impl Scratch {
    fn new(name: &str) -> Scratch {
        let dir = std::env::temp_dir().join(format!("measure-{name}-{}", std::process::id()));
        fs::create_dir_all(&dir).expect("temp folder");
        Scratch(dir)
    }
}

impl Drop for Scratch {
    fn drop(&mut self) {
        let _ = fs::remove_dir_all(&self.0);
    }
}

/// White noise in -1..1 (xorshift).
fn noise(state: &mut u64) -> f32 {
    *state ^= *state << 13;
    *state ^= *state >> 7;
    *state ^= *state << 17;
    (*state >> 40) as f32 / (1u64 << 23) as f32 - 1.
}

/// Decaying sine with a downward pitch sweep and a 1 ms attack.
fn add_kick(x: &mut [f32], at: f64) {
    let start = (at * f64::from(RATE)) as usize;
    let mut phase = 0.;
    for (i, sample) in x.iter_mut().skip(start).take(RATE as usize / 4).enumerate() {
        let t = i as f32 / RATE as f32;
        phase += TAU * (50. + 70. * (-t / 0.03).exp()) / RATE as f32;
        *sample += 0.6 * phase.sin() * (-t / 0.08).exp() * (1. - (-t / 0.001).exp());
    }
}

/// Noise burst over a 180 Hz body.
fn add_snare(x: &mut [f32], state: &mut u64, at: f64) {
    let start = (at * f64::from(RATE)) as usize;
    for (i, sample) in x.iter_mut().skip(start).take(RATE as usize / 7).enumerate() {
        let t = i as f32 / RATE as f32;
        let body = (TAU * 180. * t).sin() * (-t / 0.03).exp();
        *sample += 0.3 * (0.3 * body + noise(state) * (-t / 0.05).exp());
    }
}

/// Kick on the beats of `bar` marked `K`, snare on those marked `S`.
fn groove(bar: &[&str]) -> Vec<f32> {
    let beat = 60. / f64::from(BPM);
    let mut x = vec![0.; (SECONDS * f64::from(RATE)) as usize];
    let mut state = 77;
    for (at, sounds) in (0..(SECONDS / beat) as usize).zip(bar.iter().cycle()) {
        let at = 0.1 + at as f64 * beat;
        if sounds.contains('K') {
            add_kick(&mut x, at);
        }
        if sounds.contains('S') {
            add_snare(&mut x, &mut state, at);
        }
    }
    x
}

fn four_four() -> Vec<f32> {
    groove(&["K", "KS", "K", "KS"])
}

/// A mono 16-bit WAV.
fn wav(samples: &[f32]) -> Vec<u8> {
    let data = samples.len() as u32 * 2;
    let mut bytes = Vec::new();
    bytes.extend(b"RIFF");
    bytes.extend((36 + data).to_le_bytes());
    bytes.extend(b"WAVEfmt ");
    bytes.extend(16u32.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(1u16.to_le_bytes());
    bytes.extend(RATE.to_le_bytes());
    bytes.extend((RATE * 2).to_le_bytes());
    bytes.extend(2u16.to_le_bytes());
    bytes.extend(16u16.to_le_bytes());
    bytes.extend(b"data");
    bytes.extend(data.to_le_bytes());
    for sample in samples {
        let value = sample.clamp(-1., 1.) * f32::from(i16::MAX);
        bytes.extend((value as i16).to_le_bytes());
    }
    bytes
}

fn write(dir: &Path, name: &str, bytes: &[u8]) -> PathBuf {
    let path = dir.join(name);
    fs::write(&path, bytes).expect("write");
    path
}

/// An ID3v2.3 tag holding only the tempo, to go before a file.
fn id3_bpm(bpm: &str) -> Vec<u8> {
    let mut frame = b"TBPM".to_vec();
    frame.extend((bpm.len() as u32 + 1).to_be_bytes());
    frame.extend([0, 0, 0]);
    frame.extend(bpm.as_bytes());

    // The size is under 128, so its syncsafe form is the plain one.
    let mut tag = b"ID3\x03\0\0\0\0\0".to_vec();
    tag.push(frame.len() as u8);
    tag.extend(frame);
    tag
}

#[test]
fn four_four_is_mixed() {
    let dir = Scratch::new("four");
    let path = write(&dir.0, "four.wav", &wav(&four_four()));

    for row in measure(&path) {
        assert_eq!(row.result, MIXED);
        let bpm = row.beats.expect("a grid").bpm;
        assert!((bpm - BPM).abs() <= 1., "bpm {bpm}");
    }
}

#[test]
fn three_four_is_not_in_fours() {
    let dir = Scratch::new("three");
    let path = write(&dir.0, "three.wav", &wav(&groove(&["K", "S", "S"])));

    for row in measure(&path) {
        assert_eq!(row.result, Doubt::NotFourBeats.to_string());
    }
}

#[test]
fn silence_and_noise_are_not_mixed() {
    let dir = Scratch::new("noise");
    let mut state = 5;
    let samples = vec![0.; 30 * RATE as usize];
    let silence = write(&dir.0, "silence.wav", &wav(&samples));
    let hiss: Vec<f32> = samples.iter().map(|_| 0.3 * noise(&mut state)).collect();
    let hiss = write(&dir.0, "noise.wav", &wav(&hiss));

    for row in [measure(&silence), measure(&hiss)].into_iter().flatten() {
        assert_ne!(row.result, MIXED);
    }
}

#[test]
fn a_tag_is_read_and_judged() {
    let dir = Scratch::new("tag");
    let mut bytes = id3_bpm("100");
    bytes.extend(wav(&four_four()));
    let path = write(&dir.0, "tagged.wav", &bytes);

    for row in measure(&path) {
        assert_eq!(row.tag, Some(100.));
        assert_eq!(row.result, Doubt::TagDisagrees.to_string());
    }
}

#[test]
fn a_list_names_files_next_to_it() {
    let dir = Scratch::new("list");
    let list = write(&dir.0, "set.m3u", b"#EXTM3U\n\n# a comment\nsub/a.wav\r\n");

    assert_eq!(collect(&[list]), [dir.0.join("sub/a.wav")]);
}

#[test]
fn a_folder_is_searched_sorted_for_audio() {
    let dir = Scratch::new("folder");
    fs::create_dir(dir.0.join("b")).expect("folder");
    for name in ["c.FLAC", "b/x.mp3", "a.wav", "cover.jpg"] {
        write(&dir.0, name, b"");
    }

    let expected = ["a.wav", "b/x.mp3", "c.FLAC"].map(|name| dir.0.join(name));
    assert_eq!(collect(std::slice::from_ref(&dir.0)), expected);
}

#[test]
fn a_broken_file_is_a_row_and_the_rest_runs() {
    let dir = Scratch::new("broken");
    let broken = write(&dir.0, "broken.wav", b"words, not sound");
    let good = write(&dir.0, "good.wav", &wav(&four_four()));

    let [bad, fine] = [broken, good].map(|path| measure(&path));
    assert!(bad.iter().all(|row| row.result.starts_with("cannot")));
    assert!(fine.iter().all(|row| row.result == MIXED));
}

#[test]
fn a_time_reads_as_minutes_and_seconds() {
    assert_eq!(clock(125.5), "2:05.50");
    assert_eq!(clock(59.999), "1:00.00");
}
