//! Guard against non-4/4 music: beats are grouped into bars of 4 only if a
//! bar of 4 (or 2) beats repeats the onset pattern at least as clearly as a
//! bar of 3, 5, 6 or 7 beats does.

/// Bar lengths that count as 4/4: 2 folds into 4.
const FOUR_BEAT: [usize; 2] = [2, 4];
/// Other bar lengths a track may be in.
const OTHER: [usize; 4] = [3, 5, 6, 7];
/// Longest lag, in beats, the autocorrelation looks at.
const MAX_LAG: usize = 8;
/// Frames around a lag that count as the same lag: beats do not sit on whole
/// frames and the tempo drifts.
const LAG_SLACK: i64 = 2;
/// Another length must stand out this much more than 4/2 beats (peak in the
/// autocorrelation, 1 = identical to itself) to win. Tuned on real tracks:
/// Gorillaz' 5/4 head at 0.09; 4/4 tracks at most 0.08 (one at 0.12).
const MARGIN: f32 = 0.08;

/// Whether the `onset` envelope, with the beat positions `frames` in it,
/// fits 4-beat bars. Music without a clear bar counts as 4/4.
pub(crate) fn is_four(onset: &[f32], frames: &[f64]) -> bool {
    // The tracked spacing is exact; the tempo estimate is only frame-accurate.
    let mut gaps: Vec<f64> = frames.windows(2).map(|w| w[1] - w[0]).collect();
    gaps.sort_by(f64::total_cmp);
    let period = gaps[gaps.len() / 2];
    let mean = onset.iter().sum::<f32>() / onset.len().max(1) as f32;
    let x: Vec<f32> = onset.iter().map(|v| v - mean).collect();
    let energy = near_lag(&x, 0.0);
    if energy <= 0.0 {
        return true;
    }

    // ac[k] = similarity of the envelope to itself k beats later, 1 for k = 0.
    let ac: Vec<f32> = (0..=MAX_LAG)
        .map(|k| near_lag(&x, k as f64 * period) / energy)
        .collect();
    // A bar length stands out as a peak over its neighbouring lags.
    let peak = |k: usize| ac[k] - (ac[k - 1] + ac[k + 1]) / 2.0;
    let best = |lens: &[usize]| lens.iter().map(|&k| peak(k)).fold(f32::MIN, f32::max);

    best(&OTHER) < best(&FOUR_BEAT) + MARGIN
}

/// Mean product of `x` with itself `lag` frames later, summed over the lags
/// within `LAG_SLACK` frames: pulses a fraction of a frame off still match.
fn near_lag(x: &[f32], lag: f64) -> f32 {
    let centre = lag.round() as i64;
    let mut total = 0.0;
    for q in centre - LAG_SLACK..=centre + LAG_SLACK {
        let q = q.unsigned_abs() as usize;
        if q >= x.len() {
            continue;
        }

        let dot: f32 = x[..x.len() - q]
            .iter()
            .zip(&x[q..])
            .map(|(a, b)| a * b)
            .sum();
        total += dot / (x.len() - q) as f32;
    }
    total
}
