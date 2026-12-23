//! What the tracked beats say about the music: tempo and how trustworthy.

use crate::peaks;

/// Tempo is measured over this many beats, which averages out the one-frame
/// quantization of single beat times.
const TEMPO_SPAN: usize = 8;
/// Residual (ms) up to which beats count as exact, and from which they are
/// useless; confidence falls linearly in between.
const STEADY_MS: f32 = 8.0;
const UNSTEADY_MS: f32 = 20.0;
/// An interval differing from its neighbours' median by more than this share
/// is a jump (a dropped or doubled beat is about 2x or 0.5x).
const JUMP_TOLERANCE: f64 = 0.08;
/// Neighbouring intervals (each side) that define "normal" for an interval.
const NEIGHBOURS: usize = 2;
/// Share of jumps at which continuity is zero.
const MAX_JUMP_SHARE: f64 = 0.15;
/// A beat is on an onset if the envelope peaks above this multiple of its
/// mean within `ONSET_FRAMES`.
const ONSET_MIN: f32 = 1.0;
const ONSET_FRAMES: f64 = 2.0;

/// 0 for no values.
pub(crate) fn mean(x: &[f32]) -> f32 {
    x.iter().sum::<f32>() / x.len().max(1) as f32
}

pub(crate) fn median(mut x: Vec<f64>) -> f64 {
    x.sort_by(f64::total_cmp);
    x[x.len() / 2]
}

/// Median tempo of the beats; `beats` needs at least two entries.
pub(crate) fn bpm(beats: &[f64]) -> f32 {
    let span = TEMPO_SPAN.min(beats.len() - 1);
    let periods: Vec<f64> = beats
        .windows(span + 1)
        .map(|w| (w[span] - w[0]) / span as f64)
        .collect();
    (60.0 / median(periods)) as f32
}

/// RMS deviation (ms) of each beat from the midpoint of its neighbours. A
/// steady or smoothly changing tempo gives a few ms; wrong beats, tens.
pub(crate) fn residual_ms(beats: &[f64]) -> f32 {
    // Independent jitter s on every beat shows as s * sqrt(1.5) here.
    const JITTER_GAIN: f64 = 1.224_744_871_391_589;
    let dev: Vec<f64> = beats
        .windows(3)
        .map(|w| w[1] - 0.5 * (w[0] + w[2]))
        .collect();
    if dev.is_empty() {
        return f32::MAX;
    }

    let rms = (dev.iter().map(|d| d * d).sum::<f64>() / dev.len() as f64).sqrt();
    (rms / JITTER_GAIN * 1000.0) as f32
}

/// 1 at `STEADY_MS` or less, 0 at `UNSTEADY_MS` or more.
pub(crate) fn steadiness(residual_ms: f32) -> f32 {
    ((UNSTEADY_MS - residual_ms) / (UNSTEADY_MS - STEADY_MS)).clamp(0.0, 1.0)
}

/// 1 when every beat interval is close to its neighbours', falling to 0 as
/// the share of jumps reaches `MAX_JUMP_SHARE`.
pub(crate) fn continuity(beats: &[f64]) -> f32 {
    let iv: Vec<f64> = beats.windows(2).map(|w| w[1] - w[0]).collect();
    if iv.is_empty() {
        return 0.0;
    }

    let jumps = (0..iv.len())
        .filter(|&k| {
            let lo = k.saturating_sub(NEIGHBOURS);
            let hi = (k + NEIGHBOURS + 1).min(iv.len());
            let normal = median(iv[lo..hi].to_vec());
            (iv[k] / normal - 1.0).abs() > JUMP_TOLERANCE
        })
        .count();
    (1.0 - jumps as f64 / iv.len() as f64 / MAX_JUMP_SHARE).clamp(0.0, 1.0) as f32
}

/// Share of beats (frames) that sit on an onset; beats carried across a
/// silent stretch do not.
pub(crate) fn onset_share(env: &[f32], frames: &[f64]) -> f32 {
    let mean = mean(env);
    let hits = frames
        .iter()
        .filter(|&&f| {
            peaks::peak_near(env, f, ONSET_FRAMES).is_some_and(|p| p.1 >= ONSET_MIN * mean)
        })
        .count();
    hits as f32 / frames.len().max(1) as f32
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_mean_of_nothing_is_zero() {
        assert_eq!(mean(&[]), 0.0);
        assert_eq!(mean(&[1.0, 2.0, 6.0]), 3.0);
    }
}
