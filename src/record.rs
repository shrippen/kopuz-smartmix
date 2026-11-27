//! What is stored per track end, as a small versioned binary value.
//!
//! ```text
//! u8 version | u8 kind (0 failed, 1 beats)
//!   kind 1:  f32 bpm | f32 confidence | f32 residual_ms | u8 n | n x f64 downbeat
//! ```
//! All little endian. A value of another version or a damaged one decodes to
//! `None`, so the track is analysed again.

/// Bump when the analysis changes, so old values are redone.
const VERSION: u8 = 1;
const KIND_FAILED: u8 = 0;
const KIND_BEATS: u8 = 1;
const HEADER_LEN: usize = 2;
const BEATS_HEAD_LEN: usize = HEADER_LEN + 3 * 4 + 1;
const SECONDS_LEN: usize = 8;

/// The beat grid at one end of a track.
#[derive(Debug, Clone, PartialEq)]
pub struct EndBeats {
    pub bpm: f32,
    pub confidence: f32,
    pub residual_ms: f32,
    /// Seconds into the track, ascending.
    pub downbeats: Vec<f64>,
}

#[derive(Debug, Clone, PartialEq)]
pub enum Cached {
    Beats(EndBeats),
    /// Analysed before and nothing usable came out.
    Failed,
}

pub fn encode(cached: &Cached) -> Vec<u8> {
    let beats = match cached {
        Cached::Failed => return vec![VERSION, KIND_FAILED],
        Cached::Beats(beats) => beats,
    };

    let mut out = Vec::with_capacity(BEATS_HEAD_LEN + beats.downbeats.len() * SECONDS_LEN);
    out.extend([VERSION, KIND_BEATS]);
    out.extend(beats.bpm.to_le_bytes());
    out.extend(beats.confidence.to_le_bytes());
    out.extend(beats.residual_ms.to_le_bytes());
    out.push(beats.downbeats.len() as u8);
    for time in &beats.downbeats {
        out.extend(time.to_le_bytes());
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
    let count = *rest.get(12)? as usize;
    let times = rest.get(13..)?;
    if times.len() != count * SECONDS_LEN {
        return None;
    }

    Some(EndBeats {
        bpm: float(0)?,
        confidence: float(4)?,
        residual_ms: float(8)?,
        downbeats: times
            .as_chunks::<SECONDS_LEN>()
            .0
            .iter()
            .map(|chunk| f64::from_le_bytes(*chunk))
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
            downbeats: vec![10.5, 12.375, 14.25],
        }
    }

    #[test]
    fn beats_round_trip() {
        let cached = Cached::Beats(beats());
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
