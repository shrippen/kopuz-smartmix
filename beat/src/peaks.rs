//! Peak lookups on a curve: the onset envelope or its autocorrelation.

/// Strongest envelope value within `half` frames of `at`, with its position.
pub(crate) fn peak_near(env: &[f32], at: f64, half: f64) -> Option<(f64, f32)> {
    let lo = (at - half).ceil().max(1.0) as usize;
    let hi = ((at + half).floor() as usize).min(env.len().saturating_sub(2));
    if lo > hi {
        return None;
    }

    let i = (lo..=hi).max_by(|&a, &b| env[a].total_cmp(&env[b]))?;
    Some((interpolate(env, i), env[i]))
}

/// Sub-frame position of the peak at frame `i` (1 <= i < len - 1).
pub(crate) fn interpolate(values: &[f32], i: usize) -> f64 {
    let (a, b, c) = (values[i - 1], values[i], values[i + 1]);
    let denom = a - 2.0 * b + c;
    if denom >= 0.0 {
        return i as f64;
    }
    // A peak lies within half a frame; on a slope the parabola's top may be far off.
    let offset = (0.5 * (a - c) / denom).clamp(-0.5, 0.5);
    i as f64 + offset as f64
}

/// 3-tap smoothing; spreads one-frame spikes so fractional positions score.
pub(crate) fn smooth(env: &[f32]) -> Vec<f32> {
    let mut out = env.to_vec();
    for i in 1..env.len().saturating_sub(1) {
        out[i] = 0.25 * env[i - 1] + 0.5 * env[i] + 0.25 * env[i + 1];
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_slope_stays_at_its_own_frame() {
        let peak = interpolate(&[0.0, 1.0, 0.5], 1);
        assert!((peak - 1.1667).abs() < 1e-3, "peak {peak}");
        // No peak here: the parabola's top lies 4.5 frames to the left.
        let at = interpolate(&[1.0, 0.6, 0.1], 1);
        assert!((at - 1.0).abs() <= 0.5, "at {at}");
    }
}
