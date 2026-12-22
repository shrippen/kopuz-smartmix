//! The musical key of an excerpt, and whether two keys mix.
//!
//! ```text
//! pcm -> beat::chroma (12 pitch classes)
//!     -> correlate with the Krumhansl-Kessler profiles in all 24 keys -> best
//! ```
//! Keys mix when they sit next to each other on the Camelot wheel: the same
//! key, its relative major or minor, or one fifth up or down.

use beat::{PITCH_CLASSES, chroma};

/// A weaker fit than this to every profile leaves the key unknown.
const MIN_FIT: f32 = 0.6;
/// MIDI note 0 is a C, so a note's pitch class counts up from C.
const MAJOR_PROFILE: [f32; PITCH_CLASSES] = [
    6.35, 2.23, 3.48, 2.33, 4.38, 4.09, 2.52, 5.19, 2.39, 3.66, 2.29, 2.88,
];
const MINOR_PROFILE: [f32; PITCH_CLASSES] = [
    6.33, 2.68, 3.52, 5.38, 2.60, 3.53, 2.54, 4.75, 3.98, 2.69, 3.34, 3.17,
];
/// Semitones from a minor key's tonic to its relative major's.
const RELATIVE_MAJOR: u8 = 3;
/// Semitones in a fifth; seven of them walk the circle of fifths.
const FIFTH: u8 = 7;
/// Camelot number of C major, the wheel's origin.
const CAMELOT_C: u8 = 8;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Mode {
    Major,
    Minor,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct Key {
    /// Pitch class of the tonic, 0 for C.
    pub tonic: u8,
    pub mode: Mode,
}

impl Key {
    /// One byte: the tonic, plus 12 for minor.
    pub fn code(self) -> u8 {
        match self.mode {
            Mode::Major => self.tonic,
            Mode::Minor => self.tonic + PITCH_CLASSES as u8,
        }
    }

    pub fn from_code(code: u8) -> Option<Key> {
        let classes = PITCH_CLASSES as u8;
        match code {
            c if c < classes => Some(Key {
                tonic: c,
                mode: Mode::Major,
            }),
            c if c < 2 * classes => Some(Key {
                tonic: c - classes,
                mode: Mode::Minor,
            }),
            _ => None,
        }
    }

    /// The key named like `F#` or `Gb` and `major` or `minor`, `None` for any
    /// other word.
    pub fn named(tonic: &str, scale: &str) -> Option<Key> {
        let mode = match scale.trim().to_lowercase().as_str() {
            "major" => Mode::Major,
            "minor" => Mode::Minor,
            _ => return None,
        };

        let mut letters = tonic.trim().chars();
        let natural = match letters.next()?.to_ascii_uppercase() {
            'C' => 0,
            'D' => 2,
            'E' => 4,
            'F' => 5,
            'G' => 7,
            'A' => 9,
            'B' => 11,
            _ => return None,
        };
        let accidental = match letters.as_str() {
            "" => 0,
            "#" | "♯" => 1,
            "b" | "♭" => -1,
            _ => return None,
        };
        let key = Key {
            tonic: natural,
            mode,
        };
        Some(key.shifted(accidental))
    }

    /// The key `semitones` up (or down), as a turntable's pitch moves it.
    pub fn shifted(self, semitones: i32) -> Key {
        let classes = PITCH_CLASSES as i32;
        let tonic = (self.tonic as i32 + semitones).rem_euclid(classes) as u8;
        Key { tonic, ..self }
    }

    /// The Camelot number, 1..=12: C major and A minor are 8.
    fn camelot(self) -> u8 {
        let major = match self.mode {
            Mode::Major => self.tonic,
            Mode::Minor => (self.tonic + RELATIVE_MAJOR) % PITCH_CLASSES as u8,
        };
        let fifths = major * FIFTH % PITCH_CLASSES as u8;
        (fifths + CAMELOT_C - 1) % PITCH_CLASSES as u8 + 1
    }

    /// Whether the two sit next to each other on the Camelot wheel.
    pub fn mixes_with(self, other: Key) -> bool {
        let (a, b) = (self.camelot(), other.camelot());
        if self.mode != other.mode {
            return a == b;
        }
        let apart = a.abs_diff(b);
        apart <= 1 || apart == PITCH_CLASSES as u8 - 1
    }
}

/// Pearson correlation of `chroma` with `profile` rotated to `tonic`.
fn fit(chroma: &[f32; PITCH_CLASSES], profile: &[f32; PITCH_CLASSES], tonic: usize) -> f32 {
    let mean = |values: &mut dyn Iterator<Item = f32>| values.sum::<f32>() / PITCH_CLASSES as f32;
    let chroma_mean = mean(&mut chroma.iter().copied());
    let profile_mean = mean(&mut profile.iter().copied());

    let (mut cross, mut chroma_sq, mut profile_sq) = (0., 0., 0.);
    for (class, &value) in chroma.iter().enumerate() {
        let x = value - chroma_mean;
        let y = profile[(class + PITCH_CLASSES - tonic) % PITCH_CLASSES] - profile_mean;
        cross += x * y;
        chroma_sq += x * x;
        profile_sq += y * y;
    }
    let scale = (chroma_sq * profile_sq).sqrt();
    if scale <= f32::EPSILON {
        return 0.;
    }
    cross / scale
}

/// The key of `mono`, `None` when no key fits well (drums, noise, atonal).
pub fn detect(mono: &[f32], rate: u32) -> Option<Key> {
    let chroma = chroma(mono, rate as f32);
    let mut best: Option<(f32, Key)> = None;
    for (mode, profile) in [(Mode::Major, &MAJOR_PROFILE), (Mode::Minor, &MINOR_PROFILE)] {
        for tonic in 0..PITCH_CLASSES {
            let score = fit(&chroma, profile, tonic);
            if best.is_none_or(|(top, _)| score > top) {
                best = Some((
                    score,
                    Key {
                        tonic: tonic as u8,
                        mode,
                    },
                ));
            }
        }
    }
    best.filter(|(score, _)| *score >= MIN_FIT)
        .map(|(_, key)| key)
}

#[cfg(test)]
mod tests {
    use std::f32::consts::PI;

    use super::*;

    const A4_NOTE: f32 = 69.;
    const A4_HZ: f32 = 440.;

    fn note_hz(note: u8) -> f32 {
        A4_HZ * 2f32.powf((note as f32 - A4_NOTE) / PITCH_CLASSES as f32)
    }

    const RATE: u32 = 11_025;
    const C: u8 = 0;
    const A: u8 = 9;

    /// Two seconds per chord, each chord's MIDI notes as sines.
    fn chords(progression: &[&[u8]], rounds: usize) -> Vec<f32> {
        let per_chord = 2 * RATE as usize;
        let mut out = Vec::new();
        for _ in 0..rounds {
            for chord in progression {
                out.extend((0..per_chord).map(|n| {
                    let t = n as f32 / RATE as f32;
                    chord
                        .iter()
                        .map(|&note| (2. * PI * note_hz(note) * t).sin())
                        .sum::<f32>()
                        * 0.2
                }));
            }
        }
        out
    }

    #[test]
    fn a_major_cadence_is_its_key() {
        // C - F - G - C, with the bass an octave down.
        let cadence: [&[u8]; 4] = [
            &[48, 60, 64, 67],
            &[53, 65, 69, 72],
            &[55, 67, 71, 74],
            &[48, 60, 64, 67],
        ];
        let key = detect(&chords(&cadence, 4), RATE).expect("a key");
        assert_eq!(
            key,
            Key {
                tonic: C,
                mode: Mode::Major
            }
        );
    }

    #[test]
    fn a_minor_cadence_is_its_key() {
        // Am - Dm - E - Am.
        let cadence: [&[u8]; 4] = [
            &[45, 57, 60, 64],
            &[50, 62, 65, 69],
            &[52, 64, 68, 71],
            &[45, 57, 60, 64],
        ];
        let key = detect(&chords(&cadence, 4), RATE).expect("a key");
        assert_eq!(
            key,
            Key {
                tonic: A,
                mode: Mode::Minor
            }
        );
    }

    #[test]
    fn silence_has_no_key() {
        assert_eq!(detect(&vec![0.; 10 * RATE as usize], RATE), None);
    }

    #[test]
    fn the_wheel_mixes_neighbours_only() {
        let c_major = Key {
            tonic: C,
            mode: Mode::Major,
        };
        let a_minor = Key {
            tonic: A,
            mode: Mode::Minor,
        };
        let g_major = Key {
            tonic: 7,
            mode: Mode::Major,
        };
        let f_major = Key {
            tonic: 5,
            mode: Mode::Major,
        };
        let d_major = Key {
            tonic: 2,
            mode: Mode::Major,
        };
        let e_minor = Key {
            tonic: 4,
            mode: Mode::Minor,
        };

        assert_eq!(c_major.camelot(), 8);
        assert_eq!(a_minor.camelot(), 8);
        assert!(c_major.mixes_with(a_minor), "relative minor");
        assert!(
            c_major.mixes_with(g_major) && c_major.mixes_with(f_major),
            "a fifth"
        );
        assert!(!c_major.mixes_with(d_major), "two fifths");
        assert!(!c_major.mixes_with(e_minor), "minor of a neighbour");
        // E major is 12B and B major 1B: the wheel wraps around.
        let e_major = Key {
            tonic: 4,
            mode: Mode::Major,
        };
        let b_major = Key {
            tonic: 11,
            mode: Mode::Major,
        };
        assert_eq!((e_major.camelot(), b_major.camelot()), (12, 1));
        assert!(e_major.mixes_with(b_major));
    }

    #[test]
    fn a_named_key_is_read_with_sharps_and_flats() {
        let tonic = |name: &str| Key::named(name, "minor").map(|key| key.tonic);
        assert_eq!(tonic("C"), Some(0));
        assert_eq!((tonic("F#"), tonic("Gb")), (Some(6), Some(6)));
        assert_eq!((tonic("Cb"), tonic("B#")), (Some(11), Some(0)));
        assert_eq!((tonic("H"), tonic("F##"), tonic("")), (None, None, None));

        assert_eq!(
            Key::named("a", "Major").map(|key| key.mode),
            Some(Mode::Major)
        );
        assert_eq!(Key::named("A", "dorian"), None);
    }

    #[test]
    fn a_code_round_trips_and_a_shift_wraps() {
        for code in 0..24 {
            assert_eq!(Key::from_code(code).map(Key::code), Some(code));
        }
        assert_eq!(Key::from_code(24), None);
        let b = Key {
            tonic: 11,
            mode: Mode::Minor,
        };
        assert_eq!(b.shifted(1).tonic, 0);
        assert_eq!(b.shifted(-12), b);
    }
}
