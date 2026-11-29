//! What is stored per track end, as a small versioned binary value.
//!
//! ```text
//! u8 version | u8 kind (0 failed, 1 beats)
//!   kind 1:  f32 bpm | f32 confidence | f32 residual_ms
//!            | f32 downbeat_confidence | u8 key (255 none)
//!            | u8 n | n x f64 downbeat | max(n - 1, 0) x f32 bar loudness
//! ```
//! All little endian. A value of another version or a damaged one decodes to
//! `None`, so the track is analysed again.

use crate::key::Key;

/// Bump when the analysis changes, so old values are redone.
const VERSION: u8 = 1;
const KIND_FAILED: u8 = 0;
const KIND_BEATS: u8 = 1;
const HEADER_LEN: usize = 2;
const BEATS_HEAD_LEN: usize = HEADER_LEN + 4 * 4 + 2;
const SECONDS_LEN: usize = 8;
const LOUDNESS_LEN: usize = 4;
const NO_KEY: u8 = u8::MAX;
/// Offsets into what follows the header.
const KEY_AT: usize = 16;
const COUNT_AT: usize = 17;
const TIMES_AT: usize = 18;

/// The beat grid at one end of a track.
#[derive(Debug, Clone, PartialEq)]
pub struct EndBeats {
    pub bpm: f32,
    pub confidence: f32,
    pub residual_ms: f32,
    /// 0..=1, how sure the bar's first beat is; see `beat::Beats`.
    pub downbeat_confidence: f32,
    pub key: Option<Key>,
    /// Seconds into the track, ascending.
    pub downbeats: Vec<f64>,
    /// RMS in dBFS of each bar, from one downbeat to the next.
    pub loudness_db: Vec<f32>,
}

#[cfg(test)]
impl EndBeats {
    /// A plain grid for tests to vary with `..`: 120 bpm, sure, no key,
    /// no bars.
    pub fn fixture() -> EndBeats {
        EndBeats {
            bpm: 120.,
            confidence: 1.,
            residual_ms: 5.,
            downbeat_confidence: 1.,
            key: None,
            downbeats: vec![],
            loudness_db: vec![],
        }
    }
}

#[derive(Debug, Clone, PartialEq)]
pub enum Cached {
    Beats(EndBeats),
    /// Analysed before and nothing usable came out.
    Failed,
}

/// Store key of `track`'s `end` entry. Carries `VERSION`, so a new format
/// reads and writes under new keys.
pub fn store_key(end: &str, track: &str) -> String {
    format!("v{VERSION}:{end}:{track}")
}

pub fn encode(cached: &Cached) -> Vec<u8> {
    let beats = match cached {
        Cached::Failed => return vec![VERSION, KIND_FAILED],
        Cached::Beats(beats) => beats,
    };

    let bars = beats.downbeats.len().saturating_sub(1);
    let mut out = Vec::with_capacity(
        BEATS_HEAD_LEN + beats.downbeats.len() * SECONDS_LEN + bars * LOUDNESS_LEN,
    );
    out.extend([VERSION, KIND_BEATS]);
    out.extend(beats.bpm.to_le_bytes());
    out.extend(beats.confidence.to_le_bytes());
    out.extend(beats.residual_ms.to_le_bytes());
    out.extend(beats.downbeat_confidence.to_le_bytes());
    out.push(beats.key.map_or(NO_KEY, Key::code));
    out.push(beats.downbeats.len() as u8);
    for time in &beats.downbeats {
        out.extend(time.to_le_bytes());
    }
    for loudness in beats.loudness_db.iter().take(bars) {
        out.extend(loudness.to_le_bytes());
    }
    out
}

pub fn decode(bytes: &[u8]) -> Option<Cached> {
    let [version, kind, rest @ ..] = bytes else {
        return None;
    };
    if *version != VERSION {
        return None;
    }
    match *kind {
        KIND_FAILED if rest.is_empty() => Some(Cached::Failed),
        KIND_BEATS => decode_beats(rest).map(Cached::Beats),
        _ => None,
    }
}

fn decode_beats(rest: &[u8]) -> Option<EndBeats> {
    let float = |at: usize| Some(f32::from_le_bytes(rest.get(at..at + 4)?.try_into().ok()?));
    let count = *rest.get(COUNT_AT)? as usize;
    let bars = count.saturating_sub(1);
    let times = rest.get(TIMES_AT..TIMES_AT + count * SECONDS_LEN)?;
    let loudness = rest.get(TIMES_AT + count * SECONDS_LEN..)?;
    if loudness.len() != bars * LOUDNESS_LEN {
        return None;
    }

    Some(EndBeats {
        bpm: float(0)?,
        confidence: float(4)?,
        residual_ms: float(8)?,
        downbeat_confidence: float(12)?,
        key: Key::from_code(*rest.get(KEY_AT)?),
        downbeats: times
            .as_chunks::<SECONDS_LEN>()
            .0
            .iter()
            .map(|chunk| f64::from_le_bytes(*chunk))
            .collect(),
        loudness_db: loudness
            .as_chunks::<LOUDNESS_LEN>()
            .0
            .iter()
            .map(|chunk| f32::from_le_bytes(*chunk))
            .collect(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    fn beats() -> EndBeats {
        EndBeats {
            bpm: 127.5,
            confidence: 0.75,
            residual_ms: 4.25,
            downbeat_confidence: 0.5,
            key: Some(Key {
                tonic: 9,
                mode: crate::key::Mode::Minor,
            }),
            downbeats: vec![10.5, 12.375, 14.25],
            loudness_db: vec![-14.5, -12.],
        }
    }

    #[test]
    fn the_key_carries_the_version() {
        assert_eq!(store_key("head", "t1"), format!("v{VERSION}:head:t1"));
    }

    #[test]
    fn beats_round_trip() {
        let cached = Cached::Beats(beats());
        assert_eq!(decode(&encode(&cached)), Some(cached));
    }

    #[test]
    fn no_key_and_no_bars_round_trip() {
        let cached = Cached::Beats(EndBeats {
            key: None,
            downbeats: vec![],
            loudness_db: vec![],
            ..beats()
        });
        assert_eq!(decode(&encode(&cached)), Some(cached));
    }

    #[test]
    fn a_failed_analysis_round_trips() {
        assert_eq!(decode(&encode(&Cached::Failed)), Some(Cached::Failed));
    }

    #[test]
    fn another_version_is_analysed_again() {
        let mut bytes = encode(&Cached::Beats(beats()));
        bytes[0] = VERSION + 1;
        assert_eq!(decode(&bytes), None);
    }

    #[test]
    fn damage_decodes_to_nothing() {
        let bytes = encode(&Cached::Beats(beats()));
        assert_eq!(decode(&bytes[..bytes.len() - 1]), None);
        assert_eq!(decode(&[]), None);
        assert_eq!(decode(&[VERSION, 9]), None);
        assert_eq!(decode(&[VERSION, KIND_FAILED, 0]), None);
    }
}
