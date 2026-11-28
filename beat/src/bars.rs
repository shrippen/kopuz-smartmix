//! Which tracked beat starts a bar, and how sure that is.
//!
//! ```text
//! parity   bass on even beats vs odd   minus   highs on even beats vs odd
//!          (kick on 1 and 3)                   (snare on 2 and 4)
//!          -> the bar starts on an even or an odd beat
//! 1 or 3   within that parity, the beat with more bass
//! ```
//! A wrong parity puts kick on snare, so it is decided on its own, from two
//! features that agree in most 4/4 music. Each half of the excerpt votes
//! separately: a bar of 3 or a skipped beat flips the count past it, and
//! then the half at the edge the mix plays wins and the answer counts as
//! unsure.

use crate::Edge;
use crate::peaks::peak_near;

pub(crate) const BEATS_PER_BAR: usize = 4;
/// Accent lookup window around a beat, as a share of the period.
const ACCENT_SHARE: f64 = 0.1;
/// A parity score this far from 0 is certain: one feature fully one-sided.
const CERTAIN_SCORE: f32 = 1.0;
/// Below this score a half has no opinion, so it cannot disagree.
const OPINION_SCORE: f32 = 0.1;
/// Confidence kept when the far half counts the bar the other way.
const SPLIT_KEEP: f32 = 0.5;

pub(crate) struct BarStart {
    /// Index (0..4) of the first tracked beat that starts a bar.
    pub first: usize,
    /// 0..=1, how clearly the bar's first beat stands apart from its second.
    pub confidence: f32,
}

/// Onset strength at each tracked beat; 0 where there is none.
fn accents(band: &[f32], frames: &[f64], period: f64) -> Vec<f32> {
    let half = (period * ACCENT_SHARE).max(2.0);
    frames
        .iter()
        .map(|&f| peak_near(band, f, half).map_or(0.0, |(_, v)| v))
        .collect()
}

/// (even - odd) / (even + odd) over beats `range`, counted from beat 0.
fn contrast(accents: &[f32], range: std::ops::Range<usize>) -> f32 {
    let (mut even, mut odd) = (0f32, 0f32);
    for k in range {
        if k % 2 == 0 {
            even += accents[k];
        } else {
            odd += accents[k];
        }
    }
    let total = even + odd;
    if total <= f32::EPSILON {
        return 0.0;
    }
    (even - odd) / total
}

/// Above 0 when bars start on even beats: bass there, highs on the others.
fn parity_score(bass: &[f32], high: &[f32], range: std::ops::Range<usize>) -> f32 {
    contrast(bass, range.clone()) - contrast(high, range)
}

/// Mean of `accents` at beats `phase`, `phase + 4`, ... within `range`.
fn phase_mean(accents: &[f32], range: std::ops::Range<usize>, phase: usize) -> f32 {
    let picked: Vec<f32> = range
        .filter(|k| k % BEATS_PER_BAR == phase)
        .map(|k| accents[k])
        .collect();
    picked.iter().sum::<f32>() / picked.len().max(1) as f32
}

/// The first beat of the bars nearest `edge`.
pub(crate) fn bar_start(
    bass_env: &[f32],
    high_env: &[f32],
    frames: &[f64],
    period: f64,
    edge: Edge,
) -> BarStart {
    let bass = accents(bass_env, frames, period);
    let high = accents(high_env, frames, period);
    let half = frames.len() / 2;
    let (near, far) = match edge {
        Edge::Start => (0..half, half..frames.len()),
        Edge::End => (half..frames.len(), 0..half),
    };

    let score = parity_score(&bass, &high, near.clone());
    let parity = usize::from(score < 0.0);
    let other = parity + 2;
    let first = if phase_mean(&bass, near.clone(), other) > phase_mean(&bass, near, parity) {
        other
    } else {
        parity
    };

    let mut confidence = (score.abs() / CERTAIN_SCORE).min(1.0);
    let far_score = parity_score(&bass, &high, far);
    if far_score.abs() >= OPINION_SCORE && far_score.signum() != score.signum() {
        confidence *= SPLIT_KEEP;
    }
    BarStart { first, confidence }
}
