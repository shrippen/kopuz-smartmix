//! Steadies a downbeat grid that keeps one tempo.
//!
//! The tracker places each beat on the music's onsets, so a steady track's
//! downbeats still scatter by some 10-30 ms. Bar to bar that is a few percent
//! of tempo, which the planner would play back as speed changes or refuse
//! outright. When the bars fit one tempo, a straight line through them is
//! nearer the truth than each of them:
//!
//! ```text
//! raw      |  |   | |  |   |       steady   |  |  |  |  |  |
//! ```
//! A track whose tempo drifts slowly gets a line through each five bars
//! instead; one whose grid jumps, or that a band plays freely, is left as
//! it is.

use crate::record::EndBeats;

/// The beats' deviation from a smoothly changing tempo at or below which a
/// track counts as steady.
const STEADY_RESIDUAL_MS: f32 = 12.;
/// How far a downbeat may sit from the line, in seconds; beyond it the grid
/// jumps or drifts and is kept as it is.
const LINE_DEVIATION: f64 = 0.04;
/// Bars on each side of a bar in its local line.
const LOCAL_SIDE: usize = 2;
/// How far a downbeat may sit from a local line, in seconds; a jump of
/// 100 ms sits 40 ms off one.
const LOCAL_DEVIATION: f64 = 0.03;

/// The least-squares line through `times`, indexed from 0.
fn fit(times: &[f64]) -> impl Fn(f64) -> f64 + use<> {
    let n = times.len() as f64;
    let mean_index = (n - 1.) / 2.;
    let mean_time = times.iter().sum::<f64>() / n;
    let (mut cross, mut square) = (0., 0.);
    for (i, &time) in times.iter().enumerate() {
        let x = i as f64 - mean_index;
        cross += x * (time - mean_time);
        square += x * x;
    }
    let bar = cross / square;
    move |index| mean_time + bar * (index - mean_index)
}

/// Each downbeat on the line through it and its `LOCAL_SIDE` neighbours,
/// or `None` when one of them sits too far off its line.
fn local(times: &[f64]) -> Option<Vec<f64>> {
    let mut out = Vec::with_capacity(times.len());
    for i in 0..times.len() {
        let from = i.saturating_sub(LOCAL_SIDE);
        let window = &times[from..(i + LOCAL_SIDE + 1).min(times.len())];
        let line = fit(window);
        let off = window
            .iter()
            .enumerate()
            .any(|(k, time)| (time - line(k as f64)).abs() > LOCAL_DEVIATION);
        if off {
            return None;
        }
        out.push(line((i - from) as f64));
    }
    Some(out)
}

/// The downbeats on their least-squares line, on local lines, or as they are.
pub fn steady(beats: &EndBeats) -> Vec<f64> {
    let times = &beats.downbeats;
    if beats.residual_ms > STEADY_RESIDUAL_MS || times.len() <= 2 * LOCAL_SIDE {
        return times.clone();
    }

    let line = fit(times);
    let fitted: Vec<f64> = (0..times.len()).map(|i| line(i as f64)).collect();
    let fits = times
        .iter()
        .zip(&fitted)
        .all(|(time, on_line)| (time - on_line).abs() <= LINE_DEVIATION);
    if fits {
        return fitted;
    }
    local(times).unwrap_or_else(|| times.clone())
}

#[cfg(test)]
mod tests {
    use super::*;

    fn grid(downbeats: Vec<f64>, residual_ms: f32) -> EndBeats {
        EndBeats {
            bpm: 120.,
            confidence: 1.,
            residual_ms,
            downbeat_confidence: 1.,
            key: None,
            loudness_db: vec![0.; downbeats.len().saturating_sub(1)],
            downbeats,
        }
    }

    #[test]
    fn scattered_bars_of_one_tempo_fall_on_a_line() {
        let times: Vec<f64> = (0..12)
            .map(|i| 10. + 2. * i as f64 + 0.02 * (i as f64 * 1.7).sin())
            .collect();
        let line = steady(&grid(times, 5.));
        let bars: Vec<f64> = line.windows(2).map(|pair| pair[1] - pair[0]).collect();
        assert!(
            bars.iter().all(|bar| (bar - bars[0]).abs() < 1e-9),
            "{bars:?}"
        );
        assert!((bars[0] - 2.).abs() < 0.01);
    }

    #[test]
    fn a_slow_drift_is_followed_without_its_scatter() {
        // Each bar 0.2 % longer than the last, downbeats scattered by 10 ms.
        let mut times = vec![200.];
        for k in 0..26 {
            times.push(times[k] + 2. * (1. + 0.002 * k as f64));
        }
        let scattered: Vec<f64> = times
            .iter()
            .enumerate()
            .map(|(i, t)| t + 0.01 * (i as f64 * 1.7).sin())
            .collect();

        let steadied = steady(&grid(scattered, 5.));
        let bars: Vec<f64> = steadied.windows(2).map(|pair| pair[1] - pair[0]).collect();
        let worst_step = bars
            .windows(2)
            .map(|pair| (pair[1] / pair[0] - 1.).abs())
            .fold(0., f64::max);
        assert!(worst_step < 0.01, "bar to bar {worst_step}");
        assert!(bars[bars.len() - 1] > bars[0] * 1.04, "the drift stays");
    }

    #[test]
    fn a_jumping_or_free_grid_is_kept() {
        let jump: Vec<f64> = (0..15)
            .map(|i| 200. + 1.875 * i as f64 + if i >= 12 { 0.1 } else { 0. })
            .collect();
        assert_eq!(steady(&grid(jump.clone(), 5.)), jump);

        let free: Vec<f64> = (0..12)
            .map(|i| 2. * i as f64 + 0.01 * (i as f64).sin())
            .collect();
        assert_eq!(steady(&grid(free.clone(), STEADY_RESIDUAL_MS + 1.)), free);
    }
}
