//! The transition plan: A's last bars are sped up or slowed down so each of
//! its downbeats lands on the matching downbeat of B, which plays at speed 1.
//!
//! ```text
//! output time   0        t_ramp                              length
//!                |----------|----|----|----|----|----|----|----|----|
//! A speed        1 -> s0     s0   s1   ...                    s7
//! A downbeat              a[m] a[m+1] ...                    a[n]
//! B downbeat              b[j0] b[j0+1] ...                  b[j0+8]
//! A volume       1 ---------\ cos fade ----------------------> 0
//! B volume       0 ---------/ sin fade ----------------------> 1
//! bass           A 0 dB, B -24 dB  |  swap at bar 4 |  A -24 dB, B 0 dB
//! ```
//! `s_k` is A's bar length over B's, so A's bar k takes exactly as long as B's.

use kopuz_plugin_sdk::integration::{Bands, DeckCurves, TransitionPlan};

/// Bars of A that play against B's, and the ones before that ease A's
/// speed from 1 to the first bar's.
pub const MIX_BARS: usize = 8;
pub const RAMP_BARS: usize = 2;
/// A's speed stays within this of 1.
pub const MAX_TEMPO_SHIFT: f64 = 0.06;
/// A's speed changes by at most this from one bar to the next.
pub const MAX_BAR_STEP: f64 = 0.02;
/// Seconds between curve samples.
pub const STEP: f64 = 0.05;
pub const BASS_CUT_DB: f32 = -24.;

const BANDS: Bands = Bands {
    high_hz: 4_000.,
    mid_hz: 1_000.,
    mid_q: 0.7,
    bass_hz: 150.,
};

/// Where the mix falls, in output seconds from the transition's start.
struct Mix {
    /// Seconds into A where the transition starts.
    start: f64,
    /// Seconds into B where it starts playing.
    entry: f64,
    ramp: f64,
    /// A's speed in each mix bar.
    speeds: Vec<f64>,
    /// Output time of each mix bar's start, and of the end of the last.
    edges: Vec<f64>,
}

impl Mix {
    fn length(&self) -> f64 {
        self.edges[MIX_BARS]
    }

    /// Seconds of A played by output time `t`, past `start`; speed 1 before
    /// the transition and the last bar's speed after it.
    fn played(&self, t: f64) -> f64 {
        let first = self.speeds[0];
        if t <= 0. {
            return t;
        }
        if t <= self.ramp {
            return t + (first - 1.) * t * t / (2. * self.ramp);
        }

        let mut played = self.ramp * (1. + first) / 2.;
        for (k, speed) in self.speeds.iter().enumerate() {
            let end = self.edges[k + 1];
            if t <= end {
                return played + speed * (t - self.edges[k]);
            }
            played += speed * (end - self.edges[k]);
        }
        played + self.speeds[MIX_BARS - 1] * (t - self.length())
    }

    /// A's speed averaged over one step around `t`: the engine
    /// interpolates linearly between samples, so a plain sample at a bar's
    /// edge would put the whole step's error on one side.
    fn speed(&self, t: f64) -> f64 {
        let half = STEP / 2.;
        (self.played(t + half) - self.played(t - half)) / STEP
    }
}

fn median(mut values: Vec<f64>) -> Option<f64> {
    values.sort_by(|a, b| a.total_cmp(b));
    values.get(values.len() / 2).copied()
}

/// Lines up the bars, or `None` when they cannot be matched within the
/// tempo limits. `a` and `b` are downbeats in seconds into their tracks,
/// ascending: A's last ones, B's first ones.
fn align(a: &[f64], b: &[f64]) -> Option<Mix> {
    if a.len() <= MIX_BARS {
        return None;
    }
    let m = a.len() - 1 - MIX_BARS;

    let bar_b = median(b.windows(2).map(|pair| pair[1] - pair[0]).collect())?;
    if bar_b <= 0. {
        return None;
    }
    let ramp = RAMP_BARS as f64 * bar_b;
    let j0 = b.iter().position(|&time| time >= ramp)?;
    if b.len() <= j0 + MIX_BARS {
        return None;
    }

    let mut speeds: Vec<f64> = Vec::with_capacity(MIX_BARS);
    for k in 0..MIX_BARS {
        let a_bar = a[m + k + 1] - a[m + k];
        let b_bar = b[j0 + k + 1] - b[j0 + k];
        if a_bar <= 0. || b_bar <= 0. {
            return None;
        }

        let speed = a_bar / b_bar;
        if (speed - 1.).abs() > MAX_TEMPO_SHIFT {
            return None;
        }
        if speeds
            .last()
            .is_some_and(|last| (speed - last).abs() > MAX_BAR_STEP)
        {
            return None;
        }
        speeds.push(speed);
    }

    let start = a[m] - ramp * (1. + speeds[0]) / 2.;
    if start < 0. {
        return None;
    }

    Some(Mix {
        start,
        entry: b[j0] - ramp,
        ramp,
        speeds,
        edges: (0..=MIX_BARS).map(|k| ramp + b[j0 + k] - b[j0]).collect(),
    })
}

/// The plan for mixing out of A's tail into B's head, or `None`.
pub fn plan(a: &[f64], b: &[f64]) -> Option<TransitionPlan> {
    let mix = align(a, b)?;
    let length = mix.length();
    let samples = (length / STEP).ceil() as usize + 1;
    let times: Vec<f64> = (0..samples).map(|i| i as f64 * STEP).collect();
    let swap = mix.edges[MIX_BARS / 2];
    let quarter = std::f64::consts::FRAC_PI_2;

    // Fade position: 0 until A is the only one left to ramp, then 0..1 over the mix bars.
    let fade = |t: f64| ((t - mix.ramp) / (length - mix.ramp)).clamp(0., 1.);
    let bass = |t: f64, before: f32, after: f32| if t < swap { before } else { after };
    let flat = vec![0.; samples];

    let deck = |volume: Vec<f32>, speed: Vec<f32>, bass_db: Vec<f32>| DeckCurves {
        volume,
        speed,
        high_db: flat.clone(),
        mid_db: flat.clone(),
        bass_db,
        highpass_hz: None,
    };

    Some(TransitionPlan {
        start: mix.start,
        length,
        entry: mix.entry,
        step: STEP,
        bands: BANDS,
        outgoing: deck(
            times
                .iter()
                .map(|&t| {
                    if t < mix.ramp {
                        1.
                    } else {
                        (fade(t) * quarter).cos() as f32
                    }
                })
                .collect(),
            times.iter().map(|&t| mix.speed(t) as f32).collect(),
            times.iter().map(|&t| bass(t, 0., BASS_CUT_DB)).collect(),
        ),
        incoming: deck(
            times
                .iter()
                .map(|&t| {
                    if t < mix.ramp {
                        0.
                    } else {
                        (fade(t) * quarter).sin() as f32
                    }
                })
                .collect(),
            vec![1.; samples],
            times.iter().map(|&t| bass(t, BASS_CUT_DB, 0.)).collect(),
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const MATCH_TOLERANCE: f64 = 0.005;

    /// Downbeats `count` bars from `first`, bar length `bar` wobbling by
    /// up to `wobble` as a share, deterministically.
    fn bars(first: f64, bar: f64, wobble: f64, count: usize) -> Vec<f64> {
        let mut time = first;
        (0..count)
            .map(|i| {
                let at = time;
                time += bar * (1. + wobble * ((i as f64) * 2.3).sin());
                at
            })
            .collect()
    }

    fn a_tail() -> Vec<f64> {
        bars(200., 60. * 4. / 128., 0.005, 15)
    }

    fn b_head() -> Vec<f64> {
        bars(0.5, 60. * 4. / 125., 0.005, 14)
    }

    /// Seconds of A the engine plays by output time `t`: linear
    /// interpolation between samples, the last one held.
    fn integrate(speed: &[f32], t: f64) -> f64 {
        let whole = ((t / STEP) as usize).min(speed.len() - 1);
        let mut sum: f64 = speed
            .windows(2)
            .take(whole)
            .map(|pair| (pair[0] as f64 + pair[1] as f64) / 2. * STEP)
            .sum();
        let rest = t - whole as f64 * STEP;
        if whole + 1 < speed.len() {
            let from = speed[whole] as f64;
            let to = speed[whole + 1] as f64;
            sum += rest * (from + (to - from) * rest / STEP / 2.);
        } else {
            sum += rest * speed[whole] as f64;
        }
        sum
    }

    #[test]
    fn a_downbeats_land_on_b_downbeats() {
        let (a, b) = (a_tail(), b_head());
        let plan = plan(&a, &b).expect("a plan");
        let m = a.len() - 1 - MIX_BARS;
        let bar_b = {
            let mut bars: Vec<f64> = b.windows(2).map(|p| p[1] - p[0]).collect();
            bars.sort_by(|x, y| x.total_cmp(y));
            bars[bars.len() / 2]
        };
        let ramp = RAMP_BARS as f64 * bar_b;
        let j0 = b.iter().position(|&t| t >= ramp).expect("j0");

        assert!(plan.start >= 0.);
        assert!((plan.entry - (b[j0] - ramp)).abs() < 1e-9);
        for k in 0..=MIX_BARS {
            let output = ramp + b[j0 + k] - b[j0];
            let played = plan.start + integrate(&plan.outgoing.speed, output);
            assert!(
                (played - a[m + k]).abs() < MATCH_TOLERANCE,
                "bar {k}: A at {played}, wanted {}",
                a[m + k]
            );
        }
    }

    #[test]
    fn every_curve_has_one_length() {
        let plan = plan(&a_tail(), &b_head()).expect("a plan");
        let samples = plan.outgoing.volume.len();
        assert!(plan.length > 0. && samples as f64 * STEP >= plan.length);
        for deck in [&plan.outgoing, &plan.incoming] {
            assert_eq!(deck.volume.len(), samples);
            assert_eq!(deck.speed.len(), samples);
            assert_eq!(deck.high_db.len(), samples);
            assert_eq!(deck.mid_db.len(), samples);
            assert_eq!(deck.bass_db.len(), samples);
        }
    }

    #[test]
    fn the_fade_and_the_bass_swap_hand_over() {
        let plan = plan(&a_tail(), &b_head()).expect("a plan");
        let last = plan.outgoing.volume.len() - 1;
        assert_eq!(plan.outgoing.volume[0], 1.);
        assert_eq!(plan.incoming.volume[0], 0.);
        assert!(plan.outgoing.volume[last].abs() < 1e-6);
        assert!((plan.incoming.volume[last] - 1.).abs() < 1e-6);
        assert_eq!(plan.outgoing.bass_db[0], 0.);
        assert_eq!(plan.incoming.bass_db[0], BASS_CUT_DB);
        assert_eq!(plan.outgoing.bass_db[last], BASS_CUT_DB);
        assert_eq!(plan.incoming.bass_db[last], 0.);
    }

    #[test]
    fn a_tempo_beyond_the_limit_is_refused() {
        let slow_b = bars(0.5, 60. * 4. / 110., 0., 14);
        assert!(plan(&a_tail(), &slow_b).is_none());
    }

    #[test]
    fn a_jump_between_bars_is_refused() {
        let mut a = bars(200., 1.875, 0., 15);
        for time in a.iter_mut().skip(12) {
            *time += 0.1;
        }
        let b = bars(0.5, 1.875, 0., 14);
        assert!(plan(&a, &b).is_none());
        assert!(plan(&bars(200., 1.875, 0., 15), &b).is_some());
    }

    #[test]
    fn too_few_bars_are_refused() {
        let b = b_head();
        assert!(plan(&a_tail()[..MIX_BARS], &b).is_none());
        assert!(plan(&a_tail(), &b[..MIX_BARS + 2]).is_none());
        assert!(plan(&a_tail(), &[]).is_none());
    }

    #[test]
    fn a_start_before_the_track_is_refused() {
        let a = bars(2., 60. * 4. / 128., 0.005, MIX_BARS + 1);
        assert!(plan(&a, &b_head()).is_none());
    }
}
