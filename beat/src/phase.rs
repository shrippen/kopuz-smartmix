//! Beat grid: fine period and phase by pulse-train correlation, then a
//! least-squares fit through the envelope peaks nearest each predicted beat.

/// Search band around the autocorrelation period, relative.
const PERIOD_SPAN: f64 = 0.04;
/// Period search step, relative. Over ~100 beats 0.04 % drifts under a frame.
const PERIOD_STEP: f64 = 0.0004;
/// Phase search step in frames.
const PHASE_STEP: f64 = 0.5;
/// A beat snaps to the envelope maximum within this share of the period.
const SNAP_SHARE: f64 = 0.1;
/// Snapped peaks weaker than this share of the mean beat strength are ignored.
const SNAP_MIN: f32 = 0.3;
const MIN_SNAPPED: usize = 4;
/// Largest relative move of the fitted period away from the comb period.
const FIT_BAND: f64 = 0.01;
/// A beat counts as on an onset above this multiple of the envelope mean.
const ONSET_MIN: f32 = 1.0;
const FIT_PASSES: usize = 2;

/// Beat `k` sits at `offset + k * period` frames; `offset` is in `0..period`.
pub(crate) struct Grid {
    pub period: f64,
    pub offset: f64,
}

/// The grid, the share (0..=1) of its beats that land on a real onset, and
/// the RMS distance in frames of those onsets from the grid.
pub(crate) fn fit(env: &[f32], coarse_period: f64) -> (Grid, f32, f32) {
    let smooth = smooth(env);
    let mut grid = comb(&smooth, coarse_period);
    let comb_period = grid.period;
    for _ in 0..FIT_PASSES {
        // A fit that wanders off the comb period snapped to off-beat peaks.
        let Some(g) = snap_fit(env, &grid) else {
            break;
        };
        if (g.period / comb_period - 1.0).abs() > FIT_BAND {
            break;
        }
        grid = g;
    }
    grid.offset = grid.offset.rem_euclid(grid.period);
    let share = onset_share(env, &grid);
    let residual = residual(env, &grid);
    (grid, share, residual)
}

/// RMS distance in frames between each beat and the closest onset peak.
/// A steady tempo gives a few milliseconds; a wandering one, tens.
fn residual(env: &[f32], grid: &Grid) -> f32 {
    let mean = env.iter().sum::<f32>() / env.len().max(1) as f32;
    let half = (grid.period * SNAP_SHARE).max(2.0);
    let mut sum = 0.0;
    let mut count = 0;
    let mut t = grid.offset;
    while t < (env.len() - 2) as f64 {
        let snapped = nearest_peak(env, t, half, ONSET_MIN * mean);
        if let Some((pos, _)) = snapped {
            sum += (pos - t).powi(2);
            count += 1;
        }
        t += grid.period;
    }
    if count == 0 {
        return f32::MAX;
    }
    (sum / count as f64).sqrt() as f32
}

/// Share of beats with an envelope peak of at least `ONSET_MIN` times the
/// envelope mean nearby; a grid off the music scores low.
fn onset_share(env: &[f32], grid: &Grid) -> f32 {
    let mean = env.iter().sum::<f32>() / env.len().max(1) as f32;
    let half = (grid.period * SNAP_SHARE).max(2.0);
    let mut hits = 0;
    let mut count = 0;
    let mut t = grid.offset;
    while t < (env.len() - 2) as f64 {
        count += 1;
        if peak_near(env, t, half).is_some_and(|(_, v)| v >= ONSET_MIN * mean) {
            hits += 1;
        }
        t += grid.period;
    }
    hits as f32 / count.max(1) as f32
}

/// Strongest envelope value within `half` frames of `at`, with its position.
pub(crate) fn peak_near(env: &[f32], at: f64, half: f64) -> Option<(f64, f32)> {
    let lo = (at - half).ceil().max(1.0) as usize;
    let hi = ((at + half).floor() as usize).min(env.len().saturating_sub(2));
    if lo > hi {
        return None;
    }

    let i = (lo..=hi).max_by(|&a, &b| env[a].total_cmp(&env[b]))?;
    let (a, b, c) = (env[i - 1], env[i], env[i + 1]);
    let denom = a - 2.0 * b + c;
    let shift = if denom < 0.0 {
        0.5 * (a - c) / denom
    } else {
        0.0
    };
    Some((i as f64 + shift as f64, b))
}

/// Local maximum above `min` closest to `at`, within `half` frames.
fn nearest_peak(env: &[f32], at: f64, half: f64, min: f32) -> Option<(f64, f32)> {
    let lo = (at - half).ceil().max(1.0) as usize;
    let hi = ((at + half).floor() as usize).min(env.len().saturating_sub(2));
    let i = (lo..=hi)
        .filter(|&i| env[i] >= min && env[i] >= env[i - 1] && env[i] > env[i + 1])
        .min_by(|&a, &b| (a as f64 - at).abs().total_cmp(&(b as f64 - at).abs()))?;
    let (a, b, c) = (env[i - 1], env[i], env[i + 1]);
    let denom = a - 2.0 * b + c;
    let shift = if denom < 0.0 {
        0.5 * (a - c) / denom
    } else {
        0.0
    };
    Some((i as f64 + shift as f64, b))
}

fn smooth(env: &[f32]) -> Vec<f32> {
    let mut out = env.to_vec();
    for i in 1..env.len().saturating_sub(1) {
        out[i] = 0.25 * env[i - 1] + 0.5 * env[i] + 0.25 * env[i + 1];
    }
    out
}

fn at(env: &[f32], t: f64) -> f32 {
    let i = t.floor() as usize;
    let frac = (t - i as f64) as f32;
    env[i] * (1.0 - frac) + env[i + 1] * frac
}

/// Mean envelope at the beats of the grid.
fn score(env: &[f32], period: f64, offset: f64) -> f32 {
    let last = (env.len() - 2) as f64;
    let mut sum = 0.0;
    let mut count = 0;
    let mut t = offset;
    while t < last {
        sum += at(env, t);
        count += 1;
        t += period;
    }
    sum / count.max(1) as f32
}

fn comb(env: &[f32], coarse: f64) -> Grid {
    let steps = (PERIOD_SPAN / PERIOD_STEP) as i32;
    let mut best = (
        f32::MIN,
        Grid {
            period: coarse,
            offset: 0.0,
        },
    );

    for s in -steps..=steps {
        let period = coarse * (1.0 + s as f64 * PERIOD_STEP);
        let phases = (period / PHASE_STEP) as usize;
        for p in 0..phases {
            let offset = p as f64 * PHASE_STEP;
            let v = score(env, period, offset);
            if v > best.0 {
                best = (v, Grid { period, offset });
            }
        }
    }
    best.1
}

/// Snaps each predicted beat to a nearby peak and fits a line through them.
fn snap_fit(env: &[f32], grid: &Grid) -> Option<Grid> {
    let half = (grid.period * SNAP_SHARE).max(2.0);
    let mut peaks = Vec::new();
    let mut t = grid.offset;
    let mut k = 0.0;
    while t < (env.len() - 2) as f64 {
        if let Some((pos, v)) = peak_near(env, t, half) {
            peaks.push((k, pos, v));
        }
        k += 1.0;
        t += grid.period;
    }

    let mean = peaks.iter().map(|p| p.2).sum::<f32>() / peaks.len().max(1) as f32;
    peaks.retain(|p| p.2 >= SNAP_MIN * mean);
    if peaks.len() < MIN_SNAPPED {
        return None;
    }

    let n = peaks.len() as f64;
    let (sk, sp) = peaks.iter().fold((0.0, 0.0), |a, p| (a.0 + p.0, a.1 + p.1));
    let (mk, mp) = (sk / n, sp / n);
    let var: f64 = peaks.iter().map(|p| (p.0 - mk).powi(2)).sum();
    let cov: f64 = peaks.iter().map(|p| (p.0 - mk) * (p.1 - mp)).sum();
    if var <= 0.0 {
        return None;
    }

    let period = cov / var;
    Some(Grid {
        period,
        offset: mp - period * mk,
    })
}
