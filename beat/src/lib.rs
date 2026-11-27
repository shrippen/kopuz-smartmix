//! Tempo, beats and downbeats of a mono PCM excerpt. Pure signal processing:
//! no I/O, no allocation beyond the analysis itself.
//!
//! ```text
//! pcm -> decimate -> bass + broadband log-energy flux (onset envelope)
//!     -> autocorrelation (tempo) -> pulse-train fit (beat grid)
//!     -> bass accent per bar phase (downbeats)
//! ```

mod envelope;
mod phase;
mod tempo;

/// Excerpts shorter than this (seconds) give no reliable tempo.
const MIN_SECONDS: f32 = 8.0;
/// Beats per bar; downbeats are picked among this many phases.
const BEATS_PER_BAR: usize = 4;
/// Accent lookup window around a beat, as a share of the period.
const ACCENT_SHARE: f64 = 0.1;
/// Residual (ms) up to which the grid counts as exact, and from which it is
/// useless; confidence falls linearly in between.
const STEADY_MS: f32 = 8.0;
const UNSTEADY_MS: f32 = 20.0;
/// `Beats::confidence` at or above this is a steady tempo.
pub const CONFIDENT: f32 = 0.5;

#[derive(Debug, Clone, PartialEq)]
pub struct Beats {
    pub bpm: f32,
    /// 0..=1, how clearly the excerpt has one steady tempo.
    pub confidence: f32,
    /// RMS distance of the music's onsets from the grid, in milliseconds.
    pub residual_ms: f32,
    /// Beat times in seconds from the excerpt's first sample, ascending.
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
    let (grid, share, residual) = phase::fit(&env.onset, tempo.period as f64);

    let frame_s = env.hop as f64 / env.sample_rate as f64;
    let period_s = grid.period * frame_s;
    let residual_ms = (residual as f64 * frame_s * 1000.0) as f32;
    let duration = mono.len() as f64 / rate as f64;
    let count = ((duration - grid.offset * frame_s) / period_s)
        .ceil()
        .max(0.0) as usize;
    let beats: Vec<f64> = (0..count)
        .map(|k| (grid.offset + k as f64 * grid.period) * frame_s)
        .filter(|t| *t < duration)
        .collect();
    if beats.is_empty() {
        return None;
    }

    let bar_start = bar_start(&env.bass, &grid);
    let downbeats = beats
        .iter()
        .skip(bar_start)
        .step_by(BEATS_PER_BAR)
        .copied()
        .collect();

    Some(Beats {
        bpm: (60.0 / period_s) as f32,
        confidence: tempo.confidence * share * steadiness(residual_ms),
        residual_ms,
        beats,
        downbeats,
    })
}

/// Index (0..4) of the first downbeat: the bar phase whose beats carry the
/// most bass onset energy on average.
fn bar_start(bass: &[f32], grid: &phase::Grid) -> usize {
    let half = (grid.period * ACCENT_SHARE).max(2.0);
    let mut sums = [0.0f32; BEATS_PER_BAR];
    let mut counts = [0u32; BEATS_PER_BAR];
    let mut k = 0usize;
    let mut t = grid.offset;

    while t < (bass.len() - 2) as f64 {
        if let Some((_, v)) = phase::peak_near(bass, t, half) {
            sums[k % BEATS_PER_BAR] += v;
            counts[k % BEATS_PER_BAR] += 1;
        }
        k += 1;
        t += grid.period;
    }

    let mean = |p: usize| sums[p] / counts[p].max(1) as f32;
    (0..BEATS_PER_BAR)
        .max_by(|&a, &b| mean(a).total_cmp(&mean(b)))
        .unwrap_or(0)
}

/// 1 at `STEADY_MS` or less, 0 at `UNSTEADY_MS` or more.
fn steadiness(residual_ms: f32) -> f32 {
    ((UNSTEADY_MS - residual_ms) / (UNSTEADY_MS - STEADY_MS)).clamp(0.0, 1.0)
}
