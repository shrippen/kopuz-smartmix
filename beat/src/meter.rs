//! Guard against non-4/4 music: beats are grouped into bars of 4 only if a
//! bar of 4 (or 2) beats repeats the onset pattern at least as clearly as a
//! bar of 3, 5, 6 or 7 beats does.

use crate::bars::{BEATS_PER_BAR, accents};
use crate::envelope::Envelope;
use crate::quality::{mean, median};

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

/// Beats in a bar of 3/4.
const THREE: usize = 3;
/// Bars of 3 win when they explain this much more of the accents than bars of
/// 4 do, as a share.
const THREE_MARGIN: f32 = 0.1;
/// How far the accents of a bar of 3 must lie apart, as a share of their mean.
/// Equal kicks differ too, by where they fall in the envelope's frames, and
/// at some tempos in a cycle of 3 beats. On generated grooves at 70 to 180
/// BPM that reaches 0.11; a snare on 2 of 3 beats gives 0.17 or more.
const THREE_SPREAD: f32 = 0.15;

/// Whether the music, with the beat positions `frames` in its envelope, fits
/// 4-beat bars. Music without a clear bar counts as 4/4.
pub(crate) fn is_four(env: &Envelope, frames: &[f64], period: f64) -> bool {
    pattern_fits_four(&env.onset, frames) && !accents_in_threes(env, frames, period)
}

/// Whether the kicks or the snares come back every 3 beats rather than every 4.
///
/// ```text
/// beat    1 2 3 1 2 3 1 2 3 1 2 3
/// snare   . x x . x x . x x . x x    the same in each bar of 3,
/// by 4    |. x x .|x x . x|x . x x|  another one in each bar of 4
/// ```
fn accents_in_threes(env: &Envelope, frames: &[f64], period: f64) -> bool {
    [&env.bass, &env.high].into_iter().any(|band| {
        let accents = accents(band, frames, period);
        let (three, four) = (spread(&accents, THREE), spread(&accents, BEATS_PER_BAR));
        let whole = variance(&accents);
        three > four + THREE_MARGIN * whole && three.sqrt() > THREE_SPREAD * mean(&accents)
    })
}

fn variance(x: &[f32]) -> f32 {
    let whole = mean(x);
    mean(&x.iter().map(|v| (v - whole).powi(2)).collect::<Vec<f32>>())
}

/// The part of the variance of `accents` that a bar of `beats` explains: all
/// of it when every bar is accented alike.
fn spread(accents: &[f32], beats: usize) -> f32 {
    let whole = mean(accents);
    let between: f32 = (0..beats)
        .map(|phase| {
            let same: Vec<f32> = accents.iter().copied().skip(phase).step_by(beats).collect();
            same.len() as f32 * (mean(&same) - whole).powi(2)
        })
        .sum();
    between / accents.len().max(1) as f32
}

/// Whether the `onset` envelope repeats after 4 or 2 beats at least as
/// clearly as after another number.
fn pattern_fits_four(onset: &[f32], frames: &[f64]) -> bool {
    // The tracked spacing is exact; the tempo estimate is only frame-accurate.
    let period = median(frames.windows(2).map(|w| w[1] - w[0]).collect());
    let mean = mean(onset);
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
