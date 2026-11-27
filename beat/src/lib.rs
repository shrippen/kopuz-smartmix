//! Tempo, beats and downbeats of a mono PCM excerpt. Pure signal processing:
//! no I/O, no allocation beyond the analysis itself.
//!
//! ```text
//! pcm -> decimate -> bass + broadband log-energy flux (onset envelope)
//!     -> autocorrelation (tempo) -> pulse-train fit (beat grid)
//!     -> bass accent per bar phase (downbeats, only for 4/4)
//! ```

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
const BEATS_PER_BAR: usize = 4;
/// Accent lookup window around a beat, as a share of the period.
const ACCENT_SHARE: f64 = 0.1;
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
}

/// `None` when the excerpt is too short (< ~8 s) or has no onsets (silence).
pub fn analyze(mono: &[f32], rate: u32) -> Option<Beats> {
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
    if meter::is_four(&env.onset, &frames) {
        let start = bar_start(&accents(&env.bass, &frames, tempo.period as f64));
        downbeats = beats
            .iter()
            .skip(start)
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
    })
}

/// Bass onset strength at each tracked beat; 0 where there is no onset.
fn accents(bass: &[f32], frames: &[f64], period: f64) -> Vec<f32> {
    let half = (period * ACCENT_SHARE).max(2.0);
    frames
        .iter()
        .map(|&f| peaks::peak_near(bass, f, half).map_or(0.0, |(_, v)| v))
        .collect()
}

/// Index (0..4) of the first downbeat: the bar phase whose beats carry the
/// most bass onset energy on average.
fn bar_start(accents: &[f32]) -> usize {
    let mut sums = [0.0f32; BEATS_PER_BAR];
    let mut counts = [0u32; BEATS_PER_BAR];

    for (k, &v) in accents.iter().enumerate() {
        sums[k % BEATS_PER_BAR] += v;
        counts[k % BEATS_PER_BAR] += 1;
    }

    let mean = |p: usize| sums[p] / counts[p].max(1) as f32;
    (0..BEATS_PER_BAR)
        .max_by(|&a, &b| mean(a).total_cmp(&mean(b)))
        .unwrap_or(0)
}
