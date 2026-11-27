//! Tempo from the autocorrelation of the onset envelope.

const MIN_BPM: f32 = 70.0;
const MAX_BPM: f32 = 180.0;
/// Soft preference for the middle of the range (geometric mean of 87 and 174,
/// so neither wins by the prior alone), so a tie between a tempo and
/// its double goes the usual way. Width in octaves.
const PRIOR_CENTER_BPM: f32 = 123.0;
const PRIOR_WIDTH_OCT: f32 = 1.0;
/// Autocorrelation excess over the range mean that counts as fully confident.
const CONFIDENCE_SCALE: f32 = 0.3;

/// Share of the slower peak at which the double tempo is taken.
const OCTAVE_RATIO: f32 = 0.9;
/// A rival tempo (not an octave of the pick) scoring this share of the pick
/// makes the result ambiguous, e.g. 3:2.
const AMBIGUITY_RATIO: f32 = 0.8;
/// Confidence ceiling when ambiguous; stays under `crate::CONFIDENT`.
const AMBIGUOUS_CONFIDENCE: f32 = 0.4;
/// Search band and step of `refine`, relative.
const REFINE_SPAN: f32 = 0.03;
const REFINE_STEP: f32 = 0.001;
/// Multiples of a lag that add to its score.
const HARMONICS: usize = 3;
const FAMILY_TOLERANCE: f32 = 0.08;
const WIDEN_PASSES: usize = 2;

pub(crate) struct Tempo {
    /// Beat period in envelope frames, fractional.
    pub period: f32,
    pub confidence: f32,
}

/// Picks the strongest lag in 70..180 BPM, then moves to the double tempo if
/// that peak is nearly as strong (174 stays 174 rather than 87).
pub(crate) fn estimate(env: &[f32], rate: f32) -> Option<Tempo> {
    let min_lag = (60.0 * rate / MAX_BPM).floor() as usize;
    let max_lag = (60.0 * rate / MIN_BPM).ceil() as usize;
    if env.len() < 4 * max_lag {
        return None;
    }

    let mean = env.iter().sum::<f32>() / env.len() as f32;
    let x = widen(&env.iter().map(|v| v - mean).collect::<Vec<_>>());
    let zero: f32 = x.iter().map(|v| v * v).sum();
    if zero <= 0.0 {
        return None;
    }

    let acf: Vec<f32> = (0..=3 * max_lag + 3)
        .map(|lag| x.iter().zip(&x[lag..]).map(|(a, b)| a * b).sum::<f32>() / zero)
        .collect();
    let lags = min_lag.max(1)..=max_lag;
    let score = |lag: usize| harmonic(&acf, lag) * prior(lag, rate);
    let best = lags
        .clone()
        .max_by(|&a, &b| score(a).total_cmp(&score(b)))?;
    let best = faster_octave(&acf, best, min_lag.max(2));
    let rival = lags
        .clone()
        .filter(|&l| !same_family(l, best))
        .map(score)
        .fold(f32::MIN, f32::max);

    let mean_acf = lags.clone().map(|l| acf[l]).sum::<f32>() / lags.count() as f32;
    let mut confidence = ((acf[best] - mean_acf) / CONFIDENCE_SCALE).clamp(0.0, 1.0);
    if rival >= AMBIGUITY_RATIO * score(best) {
        confidence = confidence.min(AMBIGUOUS_CONFIDENCE);
    }

    Some(Tempo {
        period: refine(&acf, parabolic(&acf, best)),
        confidence,
    })
}

/// Smooths one-frame spikes so a fractional lag does not lose the peak to
/// rounding (else 52 frames costs more than 103 and 174 BPM reads as 87).
fn widen(x: &[f32]) -> Vec<f32> {
    let mut out = x.to_vec();
    for _ in 0..WIDEN_PASSES {
        let prev = out.clone();
        for i in 1..prev.len() - 1 {
            out[i] = 0.25 * prev[i - 1] + 0.5 * prev[i] + 0.25 * prev[i + 1];
        }
    }
    out
}

/// The peak near half of `lag` if it is at least `OCTAVE_RATIO` of the one
/// at `lag` and still in range; else `lag`. Half a lag is double the tempo.
fn faster_octave(acf: &[f32], lag: usize, min_lag: usize) -> usize {
    let half = lag.div_ceil(2);
    if half < min_lag {
        return lag;
    }

    let near = half - 1..=half + 1;
    let peak = near
        .max_by(|&a, &b| acf[a].total_cmp(&acf[b]))
        .unwrap_or(lag);
    if acf[peak] >= OCTAVE_RATIO * acf[lag] {
        return peak;
    }
    lag
}

/// Autocorrelation at `lag` and its first multiples; a real beat repeats at
/// 2x and 3x, a 3:2 impostor mostly does not. Each peak is searched one frame
/// either side because the true lag is fractional.
fn harmonic(acf: &[f32], lag: usize) -> f32 {
    (1..=HARMONICS)
        .map(|m| {
            let l = m * lag;
            acf[l - 1].max(acf[l]).max(acf[l + 1])
        })
        .sum()
}

fn prior(lag: usize, rate: f32) -> f32 {
    let bpm = 60.0 * rate / lag as f32;
    let oct = (bpm / PRIOR_CENTER_BPM).log2() / PRIOR_WIDTH_OCT;
    (-0.5 * oct * oct).exp()
}

/// Whether `lag` is `best` or an octave of it, within `FAMILY_TOLERANCE`.
fn same_family(lag: usize, best: usize) -> bool {
    let ratio = lag as f32 / best as f32;
    [0.5, 1.0, 2.0]
        .iter()
        .any(|r| (ratio / r - 1.0).abs() < FAMILY_TOLERANCE)
}

/// Fractional period near `period` whose multiples best fit the
/// autocorrelation; the 2x and 3x peaks pin a fractional lag more tightly than
/// the first peak does.
fn refine(acf: &[f32], period: f32) -> f32 {
    let steps = (REFINE_SPAN / REFINE_STEP) as i32;
    let at = |lag: f32| {
        let i = lag.floor() as usize;
        let frac = lag - i as f32;
        acf[i] * (1.0 - frac) + acf[i + 1] * frac
    };
    let total = |p: f32| (1..=HARMONICS).map(|m| at(m as f32 * p)).sum::<f32>();

    (-steps..=steps)
        .map(|s| period * (1.0 + s as f32 * REFINE_STEP))
        .max_by(|&a, &b| total(a).total_cmp(&total(b)))
        .unwrap_or(period)
}

/// Sub-frame peak position from the neighbours of `lag`.
fn parabolic(acf: &[f32], lag: usize) -> f32 {
    let (a, b, c) = (acf[lag - 1], acf[lag], acf[lag + 1]);
    let denom = a - 2.0 * b + c;
    if denom >= 0.0 {
        return lag as f32;
    }
    lag as f32 + 0.5 * (a - c) / denom
}
