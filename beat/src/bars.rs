//! Which tracked beat starts a bar, and how sure that is.
//!
//! ```text
//! parity   bass on even beats vs odd   minus   highs on even beats vs odd
//!          (kick on 1 and 3)                   (snare on 2 and 4)
//!          -> the bar starts on an even or an odd beat
//! 1 or 3   within that parity, the beat where the chord changes more,
//!          or with more bass when the harmony does not tell
//! ```
//! A wrong parity puts kick on snare, so it is decided on its own, from two
//! features that agree in most 4/4 music. Each half of the excerpt votes
//! separately: a bar of 3 or a skipped beat flips the count past it, and
//! then the half at the edge the mix plays wins and the answer counts as
//! unsure.

use crate::Edge;
use crate::chroma::{PITCH_CLASSES, chroma};
use crate::envelope::Envelope;
use crate::peaks::peak_near;
use crate::quality::mean;

/// Downbeats are picked among this many phases.
pub(crate) const BEATS_PER_BAR: usize = 4;
/// Accent lookup window around a beat, as a share of the period.
const ACCENT_SHARE: f64 = 0.1;
/// A parity score this far from 0 is certain: one feature fully one-sided.
const CERTAIN_SCORE: f32 = 1.0;
/// Below this score a half has no opinion, so it cannot disagree.
const OPINION_SCORE: f32 = 0.1;
/// Confidence kept when the far half counts the bar the other way.
const SPLIT_KEEP: f32 = 0.5;
/// Beats of harmony compared on each side of a beat.
const HARMONY_BEATS: usize = 2;
/// The chord must change this much more, as a share, on one of beat 1 and
/// beat 3 to decide between them.
const HARMONY_MARGIN: f32 = 0.2;

pub(crate) struct BarStart {
    /// Index (0..4) of the first tracked beat that starts a bar.
    pub first: usize,
    /// 0..=1, how clearly the bar's first beat stands apart from its second.
    pub confidence: f32,
}

/// Onset strength at each tracked beat; 0 where there is none.
pub(crate) fn accents(band: &[f32], frames: &[f64], period: f64) -> Vec<f32> {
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
    mean(&picked)
}

fn cosine(a: &[f32; PITCH_CLASSES], b: &[f32; PITCH_CLASSES]) -> f32 {
    let dot: f32 = a.iter().zip(b).map(|(x, y)| x * y).sum();
    let norms =
        a.iter().map(|x| x * x).sum::<f32>().sqrt() * b.iter().map(|y| y * y).sum::<f32>().sqrt();
    if norms <= f32::EPSILON {
        return 1.0;
    }
    dot / norms
}

/// How much the harmony changes at each tracked beat: the pitch classes of
/// the two beats before it against the two from it; 0 at the edges.
fn harmony_change(env: &Envelope, frames: &[f64]) -> Vec<f32> {
    let at = |frame: f64| ((frame * env.hop as f64) as usize).min(env.samples.len());
    let spans: Vec<[f32; PITCH_CLASSES]> = frames
        .windows(HARMONY_BEATS + 1)
        .map(|beats| {
            chroma(
                &env.samples[at(beats[0])..at(beats[HARMONY_BEATS])],
                env.sample_rate,
            )
        })
        .collect();

    (0..frames.len())
        .map(|k| {
            let (Some(before), Some(after)) = (
                k.checked_sub(HARMONY_BEATS).and_then(|i| spans.get(i)),
                spans.get(k),
            ) else {
                return 0.0;
            };
            1.0 - cosine(before, after)
        })
        .collect()
}

/// Of the two beats of `parity` in a bar, the one that starts it: where the
/// chord changes clearly more, else where the bass is stronger.
fn first_of(
    env: &Envelope,
    frames: &[f64],
    bass: &[f32],
    near: std::ops::Range<usize>,
    parity: usize,
) -> usize {
    let other = parity + 2;
    let change = harmony_change(env, frames);
    let (here, there) = (
        phase_mean(&change, near.clone(), parity),
        phase_mean(&change, near.clone(), other),
    );
    if (here - there).abs() >= HARMONY_MARGIN * here.max(there) {
        return if there > here { other } else { parity };
    }
    if phase_mean(bass, near.clone(), other) > phase_mean(bass, near, parity) {
        other
    } else {
        parity
    }
}

/// The first beat of the bars nearest `edge`.
pub(crate) fn bar_start(env: &Envelope, frames: &[f64], period: f64, edge: Edge) -> BarStart {
    let bass = accents(&env.bass, frames, period);
    let high = accents(&env.high, frames, period);
    let half = frames.len() / 2;
    let (near, far) = match edge {
        Edge::Start => (0..half, half..frames.len()),
        Edge::End => (half..frames.len(), 0..half),
    };

    let score = parity_score(&bass, &high, near.clone());
    let parity = usize::from(score < 0.0);
    let first = first_of(env, frames, &bass, near, parity);

    let mut confidence = (score.abs() / CERTAIN_SCORE).min(1.0);
    let far_score = parity_score(&bass, &high, far);
    if far_score.abs() >= OPINION_SCORE && far_score.signum() != score.signum() {
        confidence *= SPLIT_KEEP;
    }
    BarStart { first, confidence }
}
