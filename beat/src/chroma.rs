//! Energy per pitch class: what the key is, and where the chord changes.
//!
//! ```text
//! pcm -> Hann blocks of 4096 -> Goertzel per semitone E2..E6 -> 12 classes
//! ```

use std::f32::consts::PI;

pub const PITCH_CLASSES: usize = 12;
/// Samples per analysis block: 0.37 s at 11 kHz, fine enough to tell E2 from F2.
const BLOCK: usize = 4_096;
/// MIDI notes analysed, E2 to E6.
const LOWEST_NOTE: u8 = 40;
const HIGHEST_NOTE: u8 = 88;
const A4_NOTE: f32 = 69.;
const A4_HZ: f32 = 440.;

fn note_hz(note: u8) -> f32 {
    A4_HZ * 2f32.powf((note as f32 - A4_NOTE) / PITCH_CLASSES as f32)
}

/// Magnitude of `frequency` in `block`, by the Goertzel recurrence.
fn goertzel(block: &[f32], frequency: f32, rate: f32) -> f32 {
    let coefficient = 2. * (2. * PI * frequency / rate).cos();
    let (mut s1, mut s2) = (0f32, 0f32);
    for &sample in block {
        let s0 = sample + coefficient * s1 - s2;
        s2 = s1;
        s1 = s0;
    }
    (s1 * s1 + s2 * s2 - coefficient * s1 * s2).max(0.).sqrt()
}

/// Energy per pitch class (index 0 is C) of `mono` at `rate` Hz, each
/// 4096-sample block weighted alike so loud passages do not outvote the
/// rest; a shorter excerpt has none.
pub fn chroma(mono: &[f32], rate: f32) -> [f32; PITCH_CLASSES] {
    let window: Vec<f32> = (0..BLOCK)
        .map(|n| 0.5 - 0.5 * (2. * PI * n as f32 / BLOCK as f32).cos())
        .collect();
    let mut sum = [0f32; PITCH_CLASSES];
    let mut block = vec![0f32; BLOCK];

    for chunk in mono.as_chunks::<BLOCK>().0 {
        for ((out, sample), weight) in block.iter_mut().zip(chunk).zip(&window) {
            *out = sample * weight;
        }

        let mut classes = [0f32; PITCH_CLASSES];
        for note in LOWEST_NOTE..=HIGHEST_NOTE {
            classes[note as usize % PITCH_CLASSES] += goertzel(&block, note_hz(note), rate);
        }
        let total: f32 = classes.iter().sum();
        if total <= f32::EPSILON {
            continue;
        }
        for (sum, class) in sum.iter_mut().zip(classes) {
            *sum += class / total;
        }
    }
    sum
}
