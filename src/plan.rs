//! The transition plan: A's last bars are sped up or slowed down so each of
//! its downbeats lands on the matching downbeat of B, which plays at speed 1.
//!
//! ```text
//! output time   0        t_ramp          swap                  length
//!                |----------|----|----|----|----|----|----|----|
//! A speed        1 -> s0     s0   s1   ...                    s(n-1)
//! A downbeat              a[m] a[m+1] ...                    a[m+n]
//! B downbeat              b[j0] b[j0+1] ...                  b[j0+n]
//! A volume       1 ---------\ cos fade ----------------------> 0
//! B volume       0 ---------/ sin fade ----------------------> 1
//! bass           A 0 dB, B -24 dB      | A -24 dB, B 0 dB
//! B mids         dip ------------\ 0   |   (or A mids 0 --> dip, held)
//! A highs        0 dB                  | --------------------> -12 dB
//! A high-pass    20 Hz ------ rising exponentially ----------> sweep
//! ```
//! `s_k` is A's bar length over B's, so A's bar k takes exactly as long as
//! B's. `n` and `m` come from `phrase`: the first that lines up wins.

use kopuz_plugin_sdk::integration::{Bands, DeckCurves, TransitionPlan};

use crate::grid;
use crate::phrase;
use crate::record::EndBeats;
use crate::style::{HighSwap, MidDip, Style};

/// Bars before the mix that ease A's speed from 1 to the first bar's.
pub const RAMP_BARS: usize = 2;
/// A's speed stays within this of 1.
pub const MAX_TEMPO_SHIFT: f64 = 0.06;
/// A's speed changes by at most this from one bar to the next.
pub const MAX_BAR_STEP: f64 = 0.02;
/// Seconds between curve samples.
pub const STEP: f64 = 0.05;
pub const BASS_CUT_DB: f32 = -24.;
/// Where A's highs end up once B's have taken over.
pub const HIGH_CUT_DB: f32 = -12.;
/// A's high-pass corner before the sweep, below anything audible.
const SWEEP_FLOOR_HZ: f32 = 20.;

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
    fn bars(&self) -> usize {
        self.speeds.len()
    }

    fn length(&self) -> f64 {
        self.edges[self.bars()]
    }

    /// Where bass, mids and highs change hands: halfway through the bars.
    fn swap(&self) -> f64 {
        self.edges[self.bars() / 2]
    }

    /// 0 until the ramp is over, then 0..1 across the mix bars.
    fn fade(&self, t: f64) -> f64 {
        ((t - self.ramp) / (self.length() - self.ramp)).clamp(0., 1.)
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
        played + self.speeds[self.bars() - 1] * (t - self.length())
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

/// Where B's mix bars start: its first bar after the ramp.
struct Entry {
    ramp: f64,
    bar: usize,
}

fn entry(b: &[f64]) -> Option<Entry> {
    let bar_b = median(b.windows(2).map(|pair| pair[1] - pair[0]).collect())?;
    if bar_b <= 0. {
        return None;
    }
    let ramp = RAMP_BARS as f64 * bar_b;
    let bar = b.iter().position(|&time| time >= ramp)?;
    Some(Entry { ramp, bar })
}

/// Lines up A's bars `m..m + bars` with B's from `entry`, or `None` when
/// they cannot be matched within the tempo limits. `a` and `b` are
/// downbeats in seconds into their tracks, ascending.
fn align(a: &[f64], b: &[f64], m: usize, bars: usize, entry: &Entry) -> Option<Mix> {
    let j0 = entry.bar;
    if a.len() <= m + bars || b.len() <= j0 + bars {
        return None;
    }

    let mut speeds: Vec<f64> = Vec::with_capacity(bars);
    for k in 0..bars {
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

    let ramp = entry.ramp;
    let start = a[m] - ramp * (1. + speeds[0]) / 2.;
    if start < 0. {
        return None;
    }

    Some(Mix {
        start,
        entry: b[j0] - ramp,
        ramp,
        speeds,
        edges: (0..=bars).map(|k| ramp + b[j0 + k] - b[j0]).collect(),
    })
}

/// A plan and what it was made of, for the log and the key check.
pub struct Planned {
    pub plan: TransitionPlan,
    pub bars: usize,
    /// A's mean speed across the mix bars.
    pub speed: f64,
    /// How many bars of A are left out after the mix.
    pub cut_bars: usize,
}

/// The plan for mixing out of A's tail into B's head, or `None`.
pub fn plan(a: &EndBeats, b: &EndBeats, style: &Style) -> Option<Planned> {
    let (a_bars, b_bars) = (grid::steady(a), grid::steady(b));
    let entry = entry(&b_bars)?;
    for bars in phrase::lengths(a, b, entry.bar, style) {
        for m in phrase::starts(a, bars, style.phrases) {
            let Some(mix) = align(&a_bars, &b_bars, m, bars, &entry) else {
                continue;
            };
            return Some(Planned {
                plan: curves(&mix, style),
                bars,
                speed: mix.speeds.iter().sum::<f64>() / bars as f64,
                cut_bars: a.downbeats.len() - 1 - (m + bars),
            });
        }
    }
    None
}

/// A: fades out on the beat, its bass gone at the swap, then its highs,
/// its high-pass sweeping up all the while; its mids make way for B's
/// on their way to the swap when the style says so.
fn outgoing(mix: &Mix, times: &[f64], style: &Style) -> DeckCurves {
    let swap = mix.swap();
    let quarter = std::f64::consts::FRAC_PI_2;
    let after_swap = |t: f64| ((t - swap) / (mix.length() - swap)).clamp(0., 1.) as f32;
    let to_swap = |t: f64| ((t - mix.ramp) / (swap - mix.ramp)).clamp(0., 1.) as f32;

    DeckCurves {
        volume: times
            .iter()
            .map(|&t| (mix.fade(t) * quarter).cos() as f32)
            .collect(),
        speed: times.iter().map(|&t| mix.speed(t) as f32).collect(),
        high_db: times
            .iter()
            .map(|&t| match style.high_swap {
                HighSwap::On => HIGH_CUT_DB * after_swap(t),
                HighSwap::Off => 0.,
            })
            .collect(),
        mid_db: times
            .iter()
            .map(|&t| match style.mid_dip {
                MidDip::Outgoing => style.mid_dip_db * to_swap(t),
                MidDip::Incoming => 0.,
            })
            .collect(),
        bass_db: times
            .iter()
            .map(|&t| if t < swap { 0. } else { BASS_CUT_DB })
            .collect(),
        highpass_hz: style.sweep_hz.map(|top| {
            times
                .iter()
                .map(|&t| SWEEP_FLOOR_HZ * (top / SWEEP_FLOOR_HZ).powf(mix.fade(t) as f32))
                .collect()
        }),
    }
}

/// B: fades in with its bass cut and its mids dipped, so its highs come
/// first; the mids rise over the bar before the swap, the bass comes at it.
fn incoming(mix: &Mix, times: &[f64], style: &Style) -> DeckCurves {
    let swap = mix.swap();
    let rise = mix.edges[mix.bars() / 2 - 1];
    let quarter = std::f64::consts::FRAC_PI_2;
    let dipped = |t: f64| ((swap - t) / (swap - rise)).clamp(0., 1.) as f32;

    DeckCurves {
        volume: times
            .iter()
            .map(|&t| (mix.fade(t) * quarter).sin() as f32)
            .collect(),
        speed: vec![1.; times.len()],
        high_db: vec![0.; times.len()],
        mid_db: times
            .iter()
            .map(|&t| match style.mid_dip {
                MidDip::Incoming => style.mid_dip_db * dipped(t),
                MidDip::Outgoing => 0.,
            })
            .collect(),
        bass_db: times
            .iter()
            .map(|&t| if t < swap { BASS_CUT_DB } else { 0. })
            .collect(),
        highpass_hz: None,
    }
}

fn curves(mix: &Mix, style: &Style) -> TransitionPlan {
    let length = mix.length();
    let samples = (length / STEP).ceil() as usize + 1;
    let times: Vec<f64> = (0..samples).map(|i| i as f64 * STEP).collect();

    TransitionPlan {
        start: mix.start,
        length,
        entry: mix.entry,
        step: STEP,
        bands: BANDS,
        outgoing: outgoing(mix, &times, style),
        incoming: incoming(mix, &times, style),
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::style::{Bars, Phrases};

    const MATCH_TOLERANCE: f64 = 0.005;
    const BARS: usize = 8;
    const FLAT_DB: f32 = -10.;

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

    fn grid(downbeats: Vec<f64>) -> EndBeats {
        EndBeats {
            bpm: 120.,
            confidence: 1.,
            residual_ms: 5.,
            downbeat_confidence: 1.,
            key: None,
            loudness_db: vec![FLAT_DB; downbeats.len().saturating_sub(1)],
            downbeats,
        }
    }

    fn a_tail() -> EndBeats {
        grid(bars(200., 60. * 4. / 128., 0.005, 15))
    }

    fn b_head() -> EndBeats {
        grid(bars(0.5, 60. * 4. / 125., 0.005, 14))
    }

    /// Eight bars at A's very end, as before phrases.
    fn fixed() -> Style {
        Style {
            bars: Bars::Fixed(BARS),
            phrases: Phrases::Ignore,
            ..Style::default()
        }
    }

    fn plan_of(a: &EndBeats, b: &EndBeats) -> Option<TransitionPlan> {
        plan(a, b, &fixed()).map(|planned| planned.plan)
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

    /// A's downbeats from bar `m` land on B's from its entry, both as the
    /// planner steadies them.
    fn assert_lands(a: &EndBeats, b: &EndBeats, plan: &TransitionPlan, m: usize, bars: usize) {
        let (a, b) = (grid::steady(a), grid::steady(b));
        let entry = entry(&b).expect("an entry");
        let j0 = entry.bar;
        assert!(plan.start >= 0.);
        assert!((plan.entry - (b[j0] - entry.ramp)).abs() < 1e-9);
        for k in 0..=bars {
            let output = entry.ramp + b[j0 + k] - b[j0];
            let played = plan.start + integrate(&plan.outgoing.speed, output);
            assert!(
                (played - a[m + k]).abs() < MATCH_TOLERANCE,
                "bar {k}: A at {played}, wanted {}",
                a[m + k]
            );
        }
    }

    #[test]
    fn a_downbeats_land_on_b_downbeats() {
        let (a, b) = (a_tail(), b_head());
        let plan = plan_of(&a, &b).expect("a plan");
        assert_lands(&a, &b, &plan, a.downbeats.len() - 1 - BARS, BARS);
    }

    #[test]
    fn every_curve_has_one_length() {
        let plan = plan_of(&a_tail(), &b_head()).expect("a plan");
        let samples = plan.outgoing.volume.len();
        assert!(plan.length > 0. && samples as f64 * STEP >= plan.length);
        for deck in [&plan.outgoing, &plan.incoming] {
            assert_eq!(deck.volume.len(), samples);
            assert_eq!(deck.speed.len(), samples);
            assert_eq!(deck.high_db.len(), samples);
            assert_eq!(deck.mid_db.len(), samples);
            assert_eq!(deck.bass_db.len(), samples);
        }
        let sweep = plan.outgoing.highpass_hz.as_ref().expect("a sweep");
        assert_eq!(sweep.len(), samples);
    }

    #[test]
    fn the_fade_and_the_bass_swap_hand_over() {
        let plan = plan_of(&a_tail(), &b_head()).expect("a plan");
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
    fn b_mids_dip_until_the_swap_and_a_highs_leave_after_it() {
        let style = fixed();
        let plan = plan_of(&a_tail(), &b_head()).expect("a plan");
        let last = plan.outgoing.volume.len() - 1;
        let swap = plan
            .incoming
            .bass_db
            .iter()
            .position(|&db| db == 0.)
            .expect("a swap");

        assert_eq!(plan.incoming.mid_db[0], style.mid_dip_db);
        assert_eq!(plan.incoming.mid_db[swap], 0.);
        assert!(
            plan.incoming.mid_db[swap - 1] > style.mid_dip_db,
            "rises before the swap"
        );
        assert_eq!(plan.outgoing.high_db[swap - 1], 0., "full until the swap");
        assert!((plan.outgoing.high_db[last] - HIGH_CUT_DB).abs() < 1e-6);
        assert!(plan.incoming.high_db.iter().all(|&db| db == 0.));
    }

    #[test]
    fn the_playing_track_can_make_room_instead() {
        let style = Style {
            mid_dip: MidDip::Outgoing,
            ..fixed()
        };
        let plan = plan(&a_tail(), &b_head(), &style).expect("a plan").plan;
        let last = plan.outgoing.mid_db.len() - 1;
        let swap = plan
            .incoming
            .bass_db
            .iter()
            .position(|&db| db == 0.)
            .expect("a swap");

        assert_eq!(plan.outgoing.mid_db[0], 0.);
        assert_eq!(plan.outgoing.mid_db[swap], style.mid_dip_db);
        assert_eq!(
            plan.outgoing.mid_db[last], style.mid_dip_db,
            "held to the end"
        );
        assert!(plan.incoming.mid_db.iter().all(|&db| db == 0.));
    }

    #[test]
    fn a_high_pass_sweeps_up_to_the_setting() {
        let plan = plan_of(&a_tail(), &b_head()).expect("a plan");
        let sweep = plan.outgoing.highpass_hz.expect("a sweep");
        let top = fixed().sweep_hz.expect("a top");
        assert_eq!(sweep[0], SWEEP_FLOOR_HZ);
        assert!((sweep[sweep.len() - 1] - top).abs() < 1e-3);
        assert!(sweep.windows(2).all(|pair| pair[0] <= pair[1]));
        assert!(plan.incoming.highpass_hz.is_none());
    }

    #[test]
    fn switched_off_shaping_leaves_the_bands_flat() {
        let style = Style {
            sweep_hz: None,
            mid_dip_db: 0.,
            high_swap: HighSwap::Off,
            ..fixed()
        };
        let plan = plan(&a_tail(), &b_head(), &style).expect("a plan").plan;
        assert!(plan.outgoing.highpass_hz.is_none());
        assert!(plan.incoming.mid_db.iter().all(|&db| db == 0.));
        assert!(plan.outgoing.high_db.iter().all(|&db| db == 0.));
    }

    #[test]
    fn a_mix_starts_at_a_outro_and_lands_there() {
        // 24 bars of A, quiet from bar 12: the 8-bar mix starts there and
        // leaves A's last 4 bars out.
        let mut a = grid(bars(200., 1.875, 0., 25));
        for loudness in a.loudness_db.iter_mut().skip(12) {
            *loudness = FLAT_DB - 10.;
        }
        let b = grid(bars(0.5, 1.875, 0., 14));
        let style = Style {
            phrases: Phrases::Follow,
            ..fixed()
        };

        let planned = plan(&a, &b, &style).expect("a plan");
        assert_eq!((planned.bars, planned.cut_bars), (BARS, 4));
        assert_lands(&a, &b, &planned.plan, 12, BARS);
    }

    #[test]
    fn a_shorter_mix_is_tried_when_the_tail_is_too_short() {
        // B starts quiet, so a long mix comes first; A has 6 bars for it.
        let a = grid(bars(200., 1.875, 0., 7));
        let mut b = grid(bars(0.5, 1.875, 0., 14));
        for loudness in b.loudness_db.iter_mut().take(6) {
            *loudness = FLAT_DB - 10.;
        }
        let style = Style {
            phrases: Phrases::Ignore,
            ..Style::default()
        };
        let entry = entry(&b.downbeats).expect("an entry");
        assert_eq!(phrase::lengths(&a, &b, entry.bar, &style)[0], 16);

        let planned = plan(&a, &b, &style).expect("a plan");
        assert_eq!(planned.bars, 4);
        assert!((planned.speed - 1.).abs() < 1e-9);
    }

    #[test]
    fn a_jittery_grid_of_one_tempo_still_mixes() {
        // Downbeats up to 30 ms around a steady 120 BPM, as a tracker reports
        // them: bar to bar that is up to 3 %, past the 2 % step limit.
        let jitter = |i: usize| 0.03 * (i as f64 * 1.7).sin();
        let a: Vec<f64> = (0..15).map(|i| 200. + i as f64 * 2. + jitter(i)).collect();
        let b: Vec<f64> = (0..14)
            .map(|i| 0.5 + i as f64 * 2. + jitter(i + 5))
            .collect();
        assert!(plan_of(&grid(a), &grid(b)).is_some());
    }

    #[test]
    fn a_tempo_beyond_the_limit_is_refused() {
        let slow_b = grid(bars(0.5, 60. * 4. / 110., 0., 14));
        assert!(plan_of(&a_tail(), &slow_b).is_none());
    }

    #[test]
    fn a_jump_between_bars_is_refused() {
        let mut a = bars(200., 1.875, 0., 15);
        for time in a.iter_mut().skip(12) {
            *time += 0.1;
        }
        let b = grid(bars(0.5, 1.875, 0., 14));
        assert!(plan_of(&grid(a), &b).is_none());
        assert!(plan_of(&grid(bars(200., 1.875, 0., 15)), &b).is_some());
    }

    #[test]
    fn too_few_bars_are_refused() {
        let b = b_head();
        let short = |grid_of: &EndBeats, count: usize| grid(grid_of.downbeats[..count].to_vec());
        assert!(plan_of(&short(&a_tail(), BARS), &b).is_none());
        assert!(plan_of(&a_tail(), &short(&b, BARS + 2)).is_none());
        assert!(plan_of(&a_tail(), &grid(vec![])).is_none());
    }

    #[test]
    fn a_start_before_the_track_is_refused() {
        let a = grid(bars(2., 60. * 4. / 128., 0.005, BARS + 1));
        assert!(plan_of(&a, &b_head()).is_none());
    }
}
