//! Tempo, beats and downbeats of a mono PCM excerpt. Pure signal processing:
//! no I/O, no allocation beyond the analysis itself.
//!
//! ```text
//! pcm -> decimate -> bass + broadband log-energy flux (onset envelope)
//!     -> autocorrelation (tempo) -> pulse-train fit (beat grid)
//!     -> bass against snare per beat parity, chord changes within it
//!        (downbeats, only for 4/4)
//! ```

mod bars;
mod chroma;
mod envelope;
mod meter;
mod peaks;
mod quality;
mod tempo;
mod track;

/// Excerpts shorter than this (seconds) give no reliable tempo.
const MIN_SECONDS: f32 = 8.0;
/// Beats per bar; downbeats are picked among this many phases.
/// Fewer tracked beats than this give no tempo.
const MIN_BEATS: usize = 4;
use bars::BEATS_PER_BAR;
pub use chroma::{PITCH_CLASSES, chroma};
/// Confidence factor for music that is not in 4/4.
const OFF_METER: f32 = 0.3;
/// `Beats::confidence` at or above this is a steady tempo.
pub const CONFIDENT: f32 = 0.5;

#[derive(Debug, Clone, PartialEq)]
pub struct Beats {
    /// Median tempo of the tracked beats.
    pub bpm: f32,
    /// 0..=1, how clearly the excerpt has one steady tempo.
    pub confidence: f32,
    /// RMS deviation of the beats from a smoothly changing tempo, in ms.
    pub residual_ms: f32,
    /// Tracked beat times in seconds from the excerpt's first sample,
    /// ascending; the spacing follows the music and may vary.
    pub beats: Vec<f64>,
    /// The subset of `beats` that start a 4-beat bar.
    pub downbeats: Vec<f64>,
    /// 0..=1, how sure the bar's first beat is told from its second; 0
    /// without bars.
    pub downbeat_confidence: f32,
}

/// The side of an excerpt a mix plays: the start of a track's head, the end
/// of its tail. Where the bar count is in doubt, that side decides.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Edge {
    Start,
    End,
}

/// `None` when the excerpt is too short (< ~8 s) or has no onsets (silence).
pub fn analyze(mono: &[f32], rate: u32, edge: Edge) -> Option<Beats> {
    if rate == 0 || (mono.len() as f32) < MIN_SECONDS * rate as f32 {
        return None;
    }

    let env = envelope::compute(mono, rate)?;
    let tempo = tempo::estimate(&env.onset, env.rate)?;
    let frames = track::track(&env.onset, tempo.period as f64);
    if frames.len() < MIN_BEATS {
        return None;
    }

    let frame_s = env.hop as f64 / env.sample_rate as f64;
    let beats: Vec<f64> = frames.iter().map(|f| f * frame_s).collect();
    let residual_ms = quality::residual_ms(&beats);
    let mut confidence = tempo.confidence
        * quality::onset_share(&env.onset, &frames)
        * quality::steadiness(residual_ms)
        * quality::continuity(&beats);

    let mut downbeats = Vec::new();
    let mut downbeat_confidence = 0.0;
    if meter::is_four(&env, &frames, tempo.period as f64) {
        let start = bars::bar_start(&env, &frames, tempo.period as f64, edge);
        downbeat_confidence = start.confidence;
        downbeats = beats
            .iter()
            .skip(start.first)
            .step_by(BEATS_PER_BAR)
            .copied()
            .collect();
    } else {
        confidence *= OFF_METER;
    }

    Some(Beats {
        bpm: quality::bpm(&beats),
        confidence,
        residual_ms,
        beats,
        downbeats,
        downbeat_confidence,
    })
}
