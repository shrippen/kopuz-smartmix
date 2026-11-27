//! Dynamic-programming beat tracker (Ellis 2007, as in librosa `beat_track`):
//! beats follow the onsets while staying near the target period.

use crate::peaks;

/// Weight of the interval penalty against onset strength (Ellis used 680; the
/// librosa default of 100 wanders ±15 % on live tracks). High keeps beats near
/// the target period, low lets them follow the music.
const TIGHTNESS: f32 = 700.0;
/// Allowed gap to the previous beat, in periods.
const MIN_GAP: f64 = 0.5;
const MAX_GAP: f64 = 2.0;
/// The path ends at the last score peak above this share of the median peak.
const END_SHARE: f32 = 0.5;
/// A beat is on an onset if the raw envelope peaks at least this multiple of
/// its mean there.
const SUPPORT_MIN: f32 = 1.0;
/// A tracked beat moves to the raw onset peak within this many frames.
const REFINE_FRAMES: f64 = 2.0;

/// Beat positions in (fractional) frames, ascending, for target `period`
/// frames. Empty when the envelope is flat.
pub(crate) fn track(env: &[f32], period: f64) -> Vec<f64> {
    let strength = normalize(&peaks::smooth(env));
    let (score, from) = accumulate(&strength, period);
    let Some(end) = last_peak(&score) else {
        return Vec::new();
    };

    let mut frames = Vec::new();
    let mut at = Some(end);
    while let Some(i) = at {
        frames.push(i);
        at = from[i];
    }
    frames.reverse();

    refine(env, &frames)
}

/// Onset strength in units of its standard deviation, so `TIGHTNESS` does not
/// depend on the loudness of the track.
fn normalize(x: &[f32]) -> Vec<f32> {
    let mean = x.iter().sum::<f32>() / x.len().max(1) as f32;
    let var = x.iter().map(|v| (v - mean).powi(2)).sum::<f32>() / x.len().max(1) as f32;
    let std = var.sqrt().max(f32::EPSILON);
    x.iter().map(|v| v / std).collect()
}

/// Best score of a beat path ending at each frame, and its previous beat.
fn accumulate(x: &[f32], period: f64) -> (Vec<f32>, Vec<Option<usize>>) {
    let lo = (MIN_GAP * period).round().max(1.0) as usize;
    let hi = (MAX_GAP * period).round() as usize;
    let penalty: Vec<f32> = (0..=hi)
        .map(|d| TIGHTNESS * ((d as f64 / period).ln() as f32).powi(2))
        .collect();

    let mut score = x.to_vec();
    let mut from = vec![None; x.len()];
    for t in lo..x.len() {
        let mut best = 0.0;
        for d in lo..=hi.min(t) {
            let c = score[t - d] - penalty[d];
            if c > best {
                best = c;
                from[t] = Some(t - d);
            }
        }
        score[t] += best;
    }
    (score, from)
}

/// Last local maximum of the score that is not much weaker than typical ones.
fn last_peak(score: &[f32]) -> Option<usize> {
    let maxima: Vec<usize> = (1..score.len().saturating_sub(1))
        .filter(|&i| score[i] >= score[i - 1] && score[i] > score[i + 1])
        .collect();
    let mut values: Vec<f32> = maxima.iter().map(|&i| score[i]).collect();
    values.sort_by(f32::total_cmp);
    let median = *values.get(values.len() / 2)?;

    maxima
        .into_iter()
        .rev()
        .find(|&i| score[i] >= END_SHARE * median)
}

/// Moves each beat to the sub-frame peak of the raw envelope next to it.
/// Beats with no real onset there (a break) are spaced evenly between the
/// beats that have one: the path itself moves in whole frames, which would
/// drift by a fraction of a frame per beat.
fn refine(env: &[f32], frames: &[usize]) -> Vec<f64> {
    let mean = env.iter().sum::<f32>() / env.len().max(1) as f32;
    let mut at: Vec<f64> = frames.iter().map(|&f| f as f64).collect();
    let mut anchored = vec![false; at.len()];

    for (i, &f) in frames.iter().enumerate() {
        let Some((pos, v)) = peaks::peak_near(env, f as f64, REFINE_FRAMES) else {
            continue;
        };
        if v < SUPPORT_MIN * mean {
            continue;
        }
        at[i] = pos;
        anchored[i] = true;
    }

    fill_gaps(&mut at, &anchored);
    at.dedup_by(|b, a| *b <= *a);
    at
}

/// Spreads unanchored beats evenly between their anchored neighbours; beyond
/// the outermost anchors, at the spacing of the nearest anchored pair.
fn fill_gaps(at: &mut [f64], anchored: &[bool]) {
    let anchors: Vec<usize> = (0..at.len()).filter(|&i| anchored[i]).collect();
    let [first, .., last] = anchors[..] else {
        return;
    };

    for w in anchors.windows(2) {
        let (a, b) = (w[0], w[1]);
        for i in a + 1..b {
            at[i] = at[a] + (at[b] - at[a]) * (i - a) as f64 / (b - a) as f64;
        }
    }

    let head = (at[anchors[1]] - at[first]) / (anchors[1] - first) as f64;
    for i in 0..first {
        at[i] = at[first] - head * (first - i) as f64;
    }
    let n = anchors.len();
    let tail = (at[last] - at[anchors[n - 2]]) / (last - anchors[n - 2]) as f64;
    for i in last + 1..at.len() {
        at[i] = at[last] + tail * (i - last) as f64;
    }
}
