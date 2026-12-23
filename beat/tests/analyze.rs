use beat::{CONFIDENT, Edge, analyze};

const BPM_TOLERANCE: f32 = 0.001;
const BEAT_TOLERANCE_S: f64 = 0.015;
const KICK_SECONDS: f32 = 0.25;
const HAT_SECONDS: f32 = 0.06;

struct Rng(u64);

impl Rng {
    /// White noise in -1..1 (xorshift).
    fn noise(&mut self) -> f32 {
        self.0 ^= self.0 << 13;
        self.0 ^= self.0 >> 7;
        self.0 ^= self.0 << 17;
        (self.0 >> 40) as f32 / (1u64 << 23) as f32 - 1.0
    }
}

/// Decaying sine with a downward pitch sweep and a 1 ms attack.
fn add_kick(x: &mut [f32], rate: u32, at: f64, amp: f32) {
    let start = (at * rate as f64) as usize;
    let mut phase = 0.0f32;
    for i in 0..(KICK_SECONDS * rate as f32) as usize {
        let Some(s) = x.get_mut(start + i) else {
            return;
        };
        let t = i as f32 / rate as f32;
        let freq = 50.0 + 70.0 * (-t / 0.03).exp();
        phase += std::f32::consts::TAU * freq / rate as f32;
        *s += amp * phase.sin() * (-t / 0.08).exp() * (1.0 - (-t / 0.001).exp());
    }
}

/// Differenced noise burst: bright, almost no bass.
fn add_hat(x: &mut [f32], rate: u32, rng: &mut Rng, at: f64, amp: f32) {
    let start = (at * rate as f64) as usize;
    let mut prev = 0.0;
    for i in 0..(HAT_SECONDS * rate as f32) as usize {
        let Some(s) = x.get_mut(start + i) else {
            return;
        };
        let t = i as f32 / rate as f32;
        let n = rng.noise();
        *s += amp * (n - prev) * 0.5 * (-t / 0.015).exp();
        prev = n;
    }
}

/// Kick on every beat (louder on beat 1 of each bar when `accent`), hat on
/// every off-beat.
fn track(bpm: f64, rate: u32, seconds: f64, offset: f64, accent: bool) -> Vec<f32> {
    let mut x = vec![0.0; (seconds * rate as f64) as usize];
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let period = 60.0 / bpm;
    let mut k = 0usize;
    while offset + k as f64 * period < seconds {
        let t = offset + k as f64 * period;
        let amp = if accent && !k.is_multiple_of(4) {
            0.5
        } else {
            1.0
        };
        add_kick(&mut x, rate, t, amp);
        add_hat(&mut x, rate, &mut rng, t + period / 2.0, 0.4);
        k += 1;
    }
    x
}

fn nearest(sorted: &[f64], t: f64) -> f64 {
    sorted
        .iter()
        .map(|b| (b - t).abs())
        .fold(f64::MAX, f64::min)
}

/// Largest distance from a true beat (inside the excerpt) to the closest
/// reported beat.
fn max_beat_error(found: &[f64], bpm: f64, offset: f64, seconds: f64) -> f64 {
    let period = 60.0 / bpm;
    (0..)
        .map(|k| offset + k as f64 * period)
        .take_while(|t| *t < seconds - 0.3)
        .map(|t| nearest(found, t))
        .fold(0.0, f64::max)
}

fn check(bpm: f64, rate: u32, seconds: f64) {
    let x = track(bpm, rate, seconds, 0.1, false);
    let r = analyze(&x, rate, Edge::End).expect("beats");
    let err = (r.bpm as f64 - bpm).abs() / bpm;
    let beat_err = max_beat_error(&r.beats, bpm, 0.1, seconds);
    assert!(err < BPM_TOLERANCE as f64, "bpm {} for {bpm}", r.bpm);
    assert!(beat_err < BEAT_TOLERANCE_S, "beat error {beat_err}");
    assert!(r.confidence >= CONFIDENT, "confidence {}", r.confidence);
}

#[test]
fn tempo_and_beats() {
    for (bpm, seconds) in [(128.0, 40.0), (87.0, 45.0), (174.0, 30.0), (140.0, 35.0)] {
        for rate in [44_100, 48_000] {
            check(bpm, rate, seconds);
        }
    }
}

#[test]
fn downbeats_hit_accents() {
    let (bpm, rate, seconds) = (128.0, 44_100, 40.0);
    let x = track(bpm, rate, seconds, 0.1, true);
    let r = analyze(&x, rate, Edge::End).expect("beats");
    let bar = 4.0 * 60.0 / bpm;
    assert!(r.downbeats.len() >= 15, "{} downbeats", r.downbeats.len());
    for d in &r.downbeats {
        let off = (d - 0.1).rem_euclid(bar);
        let err = off.min(bar - off);
        assert!(err < BEAT_TOLERANCE_S, "downbeat {d} off by {err}");
    }
}

#[test]
fn mid_beat_start() {
    let (bpm, rate, seconds, offset) = (120.0, 44_100, 30.0, 0.37);
    let x = track(bpm, rate, seconds, offset, false);
    let r = analyze(&x, rate, Edge::End).expect("beats");
    let err = max_beat_error(&r.beats, bpm, offset, seconds);
    assert!(err < BEAT_TOLERANCE_S);
}

#[test]
fn silence_is_none() {
    assert!(analyze(&vec![0.0; 44_100 * 30], 44_100, Edge::End).is_none());
}

#[test]
fn short_is_none() {
    let x = track(128.0, 44_100, 5.0, 0.0, false);
    assert!(analyze(&x, 44_100, Edge::End).is_none());
}

#[test]
fn noise_is_not_confident() {
    let mut rng = Rng(12345);
    let x: Vec<f32> = (0..44_100 * 40).map(|_| rng.noise() * 0.3).collect();
    let conf = analyze(&x, 44_100, Edge::End).map_or(0.0, |r| r.confidence);
    assert!(conf < CONFIDENT);
}

#[test]
fn octave_is_kept() {
    for (bpm, rate) in [
        (87.0, 44_100),
        (174.0, 44_100),
        (87.0, 48_000),
        (174.0, 48_000),
    ] {
        let x = track(bpm, rate, 40.0, 0.0, false);
        let r = analyze(&x, rate, Edge::End).expect("beats");
        assert!(
            (r.bpm as f64 - bpm).abs() / bpm < BPM_TOLERANCE as f64,
            "{bpm} -> {}",
            r.bpm
        );
    }
}

#[test]
fn the_slowest_tempos_do_not_crash() {
    // Their beat is as long as the search allows, so refining it looks
    // past the longest lag.
    for bpm in [69.0, 70.0, 71.0, 72.0] {
        let x = track(bpm, 11_025, 40.0, 0.1, true);
        assert!(analyze(&x, 11_025, Edge::End).is_some(), "{bpm} BPM");
    }
}

/// Tresillo kicks (3+3+2 sixteenths, twice per bar) with hats on the eighths
/// and a snare-like burst on beats 2 and 4. The kick spacing of 1.5 beats
/// invites a 3:2 tempo error.
fn syncopated(bpm: f64, rate: u32, seconds: f64) -> Vec<f32> {
    const KICKS: [usize; 6] = [0, 3, 6, 8, 11, 14];
    const SNARES: [usize; 2] = [4, 12];
    let mut x = vec![0.0; (seconds * rate as f64) as usize];
    let mut rng = Rng(777);
    let sixteenth = 60.0 / bpm / 4.0;
    let mut bar = 0.0;
    while bar < seconds {
        for step in 0..16 {
            let t = bar + step as f64 * sixteenth;
            if KICKS.contains(&step) {
                add_kick(&mut x, rate, t, 1.0);
            }
            if SNARES.contains(&step) {
                add_hat(&mut x, rate, &mut rng, t, 1.5);
            }
            if step % 2 == 0 {
                add_hat(&mut x, rate, &mut rng, t, 0.3);
            }
        }
        bar += 16.0 * sixteenth;
    }
    x
}

#[test]
fn three_two_is_not_confident() {
    let bpm = 121.0;
    let x = syncopated(bpm, 44_100, 45.0);
    let r = analyze(&x, 44_100, Edge::End).expect("beats");
    let right = (r.bpm as f64 - bpm).abs() / bpm < BPM_TOLERANCE as f64;
    assert!(
        right || r.confidence < CONFIDENT,
        "bpm {} confidence {}",
        r.bpm,
        r.confidence
    );
}

const STARTS_S: [f64; 3] = [0.0, 0.05, 0.37];
const RATES: [u32; 2] = [44_100, 48_000];

/// Funk-like bar of 16 steps: kick and snare steps, plus quiet ghost snares,
/// hats on every sixteenth (louder on the eighths).
struct Groove {
    kicks: &'static [usize],
    snares: &'static [usize],
    ghosts: &'static [usize],
}

const GROOVES: [Groove; 3] = [
    Groove {
        kicks: &[0, 4, 6, 8, 10, 13],
        snares: &[4, 12],
        ghosts: &[7, 9, 15],
    },
    Groove {
        kicks: &[0, 4, 5, 8, 11, 12],
        snares: &[4, 12],
        ghosts: &[1, 6, 14],
    },
    Groove {
        kicks: &[0, 4, 7, 8, 10],
        snares: &[4, 12, 15],
        ghosts: &[2, 8, 13],
    },
];

fn funk(g: &Groove, bpm: f64, rate: u32, start: f64) -> Vec<f32> {
    const SECONDS: f64 = 40.0;
    let mut x = vec![0.0; (SECONDS * rate as f64) as usize];
    let mut rng = Rng(4242);
    let sixteenth = 60.0 / bpm / 4.0;
    let mut bar = 0.0;
    while bar < SECONDS {
        for step in 0..16 {
            let t = bar + step as f64 * sixteenth;
            if g.kicks.contains(&step) {
                add_kick(&mut x, rate, t, 1.0);
            }
            if g.snares.contains(&step) {
                add_hat(&mut x, rate, &mut rng, t, 1.5);
            }
            if g.ghosts.contains(&step) {
                add_hat(&mut x, rate, &mut rng, t, 0.6);
            }
            add_hat(&mut x, rate, &mut rng, t, [0.6, 0.15, 0.3, 0.15][step % 4]);
        }
        bar += 16.0 * sixteenth;
    }
    x.drain(..(start * rate as f64) as usize);
    x
}

/// Tempos a groove reads as confident over all rates and starts. Panics on
/// a confident result that is neither right nor an octave of the truth.
fn confident_bpms(groove: &Groove, gi: usize, bpm: f64) -> Vec<f32> {
    let mut confident = Vec::new();
    for rate in RATES {
        for start in STARTS_S {
            let x = funk(groove, bpm, rate, start);
            let r = analyze(&x, rate, Edge::End).expect("beats");
            // Octaves are a judgement call, not drift; only others count.
            let wrong = [0.5, 1.0, 2.0]
                .iter()
                .all(|m| (r.bpm as f64 - bpm * m).abs() / (bpm * m) >= BPM_TOLERANCE as f64);
            assert!(
                !wrong || r.confidence < CONFIDENT,
                "{bpm} groove {gi} {rate} Hz start {start}: bpm {} confidence {}",
                r.bpm,
                r.confidence
            );
            if r.confidence >= CONFIDENT {
                confident.push(r.bpm);
            }
        }
    }
    confident
}

#[test]
fn syncopated_never_confidently_wrong() {
    for bpm in [147.0, 121.0, 100.0] {
        for (gi, g) in GROOVES.iter().enumerate() {
            let confident = confident_bpms(g, gi, bpm);

            // Stable: confident results of one groove agree across rates and starts.
            let lo = confident.iter().copied().fold(f32::MAX, f32::min);
            let hi = confident.iter().copied().fold(f32::MIN, f32::max);
            assert!(
                confident.is_empty() || (hi - lo) / lo < BPM_TOLERANCE,
                "{bpm} groove {gi}: confident bpm from {lo} to {hi}"
            );
        }
    }
}

/// Kick at each time, hat halfway to the next kick.
fn timed(times: &[f64], rate: u32, seconds: f64) -> Vec<f32> {
    let mut x = vec![0.0; (seconds * rate as f64) as usize];
    let mut rng = Rng(99);
    for w in times.windows(2) {
        add_kick(&mut x, rate, w[0], 1.0);
        add_hat(&mut x, rate, &mut rng, (w[0] + w[1]) / 2.0, 0.4);
    }
    x
}

const TRACK_SECONDS: f64 = 45.0;
const TRACK_RATE: u32 = 44_100;
const TRACK_TOLERANCE_S: f64 = 0.010;

/// Beat times from a tempo curve: `bpm_at(k)` gives the tempo of beat `k`.
fn beat_times(start: f64, bpm_at: impl Fn(usize, f64) -> f64) -> Vec<f64> {
    let mut times = Vec::new();
    let mut t = start;
    while t < TRACK_SECONDS {
        times.push(t);
        t += 60.0 / bpm_at(times.len() - 1, t);
    }
    times
}

/// Largest distance from a true beat (0.5 s away from the edges) to the
/// nearest tracked beat.
fn worst(found: &[f64], truth: &[f64]) -> f64 {
    truth
        .iter()
        .filter(|t| **t > 0.5 && **t < TRACK_SECONDS - 0.5)
        .map(|t| nearest(found, *t))
        .fold(0.0, f64::max)
}

#[test]
fn drifting_tempo_is_tracked() {
    const DRIFT: f64 = 0.015;
    let truth = beat_times(0.1, |_, t| {
        128.0 * (1.0 + DRIFT * (t / TRACK_SECONDS - 0.5))
    });
    let x = timed(&truth, TRACK_RATE, TRACK_SECONDS);
    let r = analyze(&x, TRACK_RATE, Edge::End).expect("beats");
    let err = worst(&r.beats, &truth);
    assert!(r.confidence >= CONFIDENT, "confidence {}", r.confidence);
    assert!(err < TRACK_TOLERANCE_S, "worst beat error {err}");
}

#[test]
fn tempo_step_is_tracked() {
    let truth = beat_times(0.1, |_, t| if t < 20.0 { 120.0 } else { 123.0 });
    let x = timed(&truth, TRACK_RATE, TRACK_SECONDS);
    let r = analyze(&x, TRACK_RATE, Edge::End).expect("beats");
    let err = worst(&r.beats, &truth);
    assert!(err < TRACK_TOLERANCE_S, "worst beat error {err}");
    assert!(r.confidence >= CONFIDENT, "confidence {}", r.confidence);
}

#[test]
fn jitter_stays_confident() {
    const JITTER_S: f64 = 0.003;
    const JITTER_TOLERANCE_S: f64 = 0.006;
    let bpm = 128.0;
    let mut rng = Rng(5);
    let steady = beat_times(0.1, |_, _| bpm);
    let truth: Vec<f64> = steady
        .iter()
        .map(|t| t + JITTER_S * rng.noise() as f64)
        .collect();
    let x = timed(&truth, TRACK_RATE, TRACK_SECONDS);
    let r = analyze(&x, TRACK_RATE, Edge::End).expect("beats");
    let err = worst(&r.beats, &truth);
    assert!(r.confidence >= CONFIDENT, "confidence {}", r.confidence);
    assert!(err < JITTER_TOLERANCE_S, "worst beat error {err}");
    assert!(
        (r.bpm as f64 - bpm).abs() / bpm < BPM_TOLERANCE as f64,
        "bpm {}",
        r.bpm
    );
}

#[test]
fn break_never_confidently_off() {
    const BREAK_TOLERANCE_S: f64 = 0.020;
    const BREAK_BEATS: std::ops::Range<usize> = 40..56;
    let truth = beat_times(0.1, |_, _| 128.0);
    let played: Vec<f64> = truth
        .iter()
        .enumerate()
        .filter(|(k, _)| !BREAK_BEATS.contains(k))
        .map(|(_, t)| *t)
        .collect();
    let mut x = timed(&truth, TRACK_RATE, TRACK_SECONDS);
    // Replace the break by a soft pad: sound, but no onsets.
    let (from, to) = (truth[BREAK_BEATS.start], truth[BREAK_BEATS.end]);
    let (a, b) = (
        (from * TRACK_RATE as f64) as usize,
        (to * TRACK_RATE as f64) as usize,
    );
    x[a..b].fill(0.0);
    for (i, s) in x[a..b].iter_mut().enumerate() {
        let t = i as f32 / TRACK_RATE as f32;
        *s = 0.2 * (std::f32::consts::TAU * 220.0 * t).sin();
    }
    let r = analyze(&x, TRACK_RATE, Edge::End).expect("beats");
    let err = worst(&r.beats, &truth);
    assert!(
        err < BREAK_TOLERANCE_S || r.confidence < CONFIDENT,
        "worst beat error {err}, confidence {}, played {}",
        r.confidence,
        played.len()
    );
}

/// Kick on every beat with the given amplitude per bar position, hat on
/// every off-beat.
fn metered(bpm: f64, rate: u32, seconds: f64, bar: &[f32]) -> Vec<f32> {
    let mut x = vec![0.0; (seconds * rate as f64) as usize];
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let period = 60.0 / bpm;
    let mut k = 0usize;
    while 0.1 + k as f64 * period < seconds {
        let t = 0.1 + k as f64 * period;
        add_kick(&mut x, rate, t, bar[k % bar.len()]);
        add_hat(&mut x, rate, &mut rng, t + period / 2.0, 0.4);
        k += 1;
    }
    x
}

/// Four-beat bars must not be claimed for music in another meter.
fn assert_no_bars(bar: &[f32]) {
    let x = metered(100.0, 44_100, 45.0, bar);
    let r = analyze(&x, 44_100, Edge::End).expect("beats");
    assert!(
        r.confidence < CONFIDENT || r.downbeats.is_empty(),
        "{}-beat bars: confidence {}, {} downbeats",
        bar.len(),
        r.confidence,
        r.downbeats.len()
    );
}

#[test]
fn five_four_is_not_four_bars() {
    assert_no_bars(&[1.0, 0.0, 0.6, 0.0, 0.6]);
}

#[test]
fn waltz_is_not_four_bars() {
    assert_no_bars(&[1.0, 0.1, 0.1]);
}

#[test]
fn four_four_groove_keeps_bars() {
    let x = metered(100.0, 44_100, 45.0, &[1.0, 0.1, 0.5, 0.1]);
    let r = analyze(&x, 44_100, Edge::End).expect("beats");
    assert!(r.confidence >= CONFIDENT, "confidence {}", r.confidence);
    assert!(r.downbeats.len() >= 15, "{} downbeats", r.downbeats.len());
}

/// Noise burst over a 180 Hz body: a snare, mostly above the kick's band.
fn add_snare(x: &mut [f32], rate: u32, rng: &mut Rng, at: f64, amp: f32) {
    let start = (at * rate as f64) as usize;
    for i in 0..(0.15 * rate as f32) as usize {
        let Some(s) = x.get_mut(start + i) else {
            return;
        };
        let t = i as f32 / rate as f32;
        let body = (std::f32::consts::TAU * 180.0 * t).sin() * (-t / 0.03).exp();
        *s += amp * (0.3 * body + rng.noise() * (-t / 0.05).exp());
    }
}

/// Repeats `bar`, a list of steps half a beat apart: `K` a kick, `S` a
/// snare, `h` a hat.
fn stepped(bpm: f64, bar: &[&str]) -> Vec<f32> {
    let step = 30.0 / bpm;
    let mut x = vec![0.0; (METER_SECONDS * METER_RATE as f64) as usize];
    let mut rng = Rng(bpm as u64 * 7919 + 13);
    let steps = ((METER_SECONDS - 0.1) / step) as usize;
    for k in 0..steps {
        let at = 0.1 + k as f64 * step;
        let sounds = bar[k % bar.len()];
        if sounds.contains('K') {
            add_kick(&mut x, METER_RATE, at, 1.0);
        }
        if sounds.contains('S') {
            add_snare(&mut x, METER_RATE, &mut rng, at, 0.5);
        }
        if sounds.contains('h') {
            add_hat(&mut x, METER_RATE, &mut rng, at, 0.3);
        }
    }
    x
}

const METER_RATE: u32 = 11_025;
const METER_SECONDS: f64 = 55.0;
/// Tempos the meter tests go through.
const METER_BPMS: std::ops::Range<u32> = 70..180;
const METER_BPM_STEP: usize = 7;

/// How many of `METER_BPMS` read `bar` as 4-beat bars, and how many there are.
fn read_as_four(bar: &[&str]) -> (usize, usize) {
    let tempos = METER_BPMS.step_by(METER_BPM_STEP);
    let four = tempos.clone().filter(|&bpm| {
        let x = stepped(bpm.into(), bar);
        analyze(&x, METER_RATE, Edge::End).is_some_and(|r| !r.downbeats.is_empty())
    });
    (four.count(), tempos.len())
}

#[test]
fn three_four_is_never_read_as_four_bars() {
    let grooves: [&[&str]; 4] = [
        &["K", "h", "S", "h", "S", "h"],
        &["K", "", "S", "", "S", ""],
        &["Kh", "", "h", "", "h", ""],
        // A kick on every beat, as in dance music.
        &["K", "h", "KS", "h", "KS", "h"],
    ];
    for bar in grooves {
        assert_eq!(read_as_four(bar).0, 0, "{bar:?}");
    }
}

#[test]
fn four_four_is_read_as_four_bars_at_every_tempo() {
    let grooves: [&[&str]; 2] = [
        &["K", "h", "S", "h", "K", "h", "S", "h"],
        &["K", "h", "KS", "h", "K", "h", "KS", "h"],
    ];
    for bar in grooves {
        let (four, all) = read_as_four(bar);
        assert_eq!(four, all, "{bar:?}");
    }
}

#[test]
fn equal_kicks_are_not_read_as_bars_of_three() {
    // At these tempos the beats drift against the envelope's frames in a
    // cycle of about three, which shows in how strong equal kicks measure.
    let house = ["K", "h", "KS", "h", "K", "h", "KS", "h"];
    for bpm in [85.0, 90.0, 106.0, 121.9, 126.5, 132.1] {
        let r = analyze(&stepped(bpm, &house), METER_RATE, Edge::End).expect("beats");
        assert!(!r.downbeats.is_empty(), "{bpm} BPM");
    }
}

#[test]
fn six_eight_counted_in_two_keeps_its_main_beats() {
    // Three eighths to a beat: kick on 1, snare on 4. Bars of 4 beats are
    // two bars of 6/8, so their downbeats are the kicks.
    let (bpm, eighth) = (100.0, 0.2);
    let mut x = vec![0.0; (METER_SECONDS * METER_RATE as f64) as usize];
    let mut rng = Rng(77);
    let mut kicks = Vec::new();
    for k in 0..(METER_SECONDS / eighth) as usize {
        let at = 0.1 + k as f64 * eighth;
        add_hat(&mut x, METER_RATE, &mut rng, at, 0.3);
        match k % 6 {
            0 => {
                add_kick(&mut x, METER_RATE, at, 1.0);
                kicks.push(at);
            }
            3 => add_snare(&mut x, METER_RATE, &mut rng, at, 0.5),
            _ => {}
        }
    }

    let r = analyze(&x, METER_RATE, Edge::End).expect("beats");
    assert!((r.bpm - bpm).abs() < 0.5, "bpm {}", r.bpm);
    assert!(r.downbeats.len() >= 15, "{} downbeats", r.downbeats.len());
    let err = downbeat_error(&r.downbeats, &kicks, 0.0);
    assert!(err < BEAT_TOLERANCE_S, "downbeat off by {err:.3} s");
}

/// Plays one bar per entry of `bars` (beats in that bar), from 0.1 s: a kick
/// as loud as `kick` says for each beat of the bar (0 for none), a snare on
/// 2 and 4, a hat on every off-beat. Returns the samples and the true
/// downbeat times.
fn groove(
    bpm: f64,
    rate: u32,
    bars: &[usize],
    kick: &dyn Fn(usize) -> f32,
) -> (Vec<f32>, Vec<f64>) {
    let period = 60.0 / bpm;
    let beats: usize = bars.iter().sum();
    let mut x = vec![0.0; ((0.1 + (beats as f64 + 1.0) * period) * rate as f64) as usize];
    let mut rng = Rng(0x9E37_79B9_7F4A_7C15);
    let mut downbeats = Vec::new();
    let mut k = 0usize;
    for &length in bars {
        for beat in 0..length {
            let t = 0.1 + k as f64 * period;
            if beat == 0 {
                downbeats.push(t);
            }
            if kick(beat) > 0.0 {
                add_kick(&mut x, rate, t, kick(beat));
            }
            if beat % 2 == 1 {
                add_snare(&mut x, rate, &mut rng, t, 0.5);
            }
            add_hat(&mut x, rate, &mut rng, t + period / 2.0, 0.3);
            k += 1;
        }
    }
    (x, downbeats)
}

/// The largest distance from a reported downbeat at or after `from`
/// seconds to the nearest true one.
fn downbeat_error(found: &[f64], truth: &[f64], from: f64) -> f64 {
    found
        .iter()
        .filter(|&&d| d >= from)
        .map(|&d| nearest(truth, d))
        .fold(0.0, f64::max)
}

#[test]
fn four_on_the_floor_keeps_its_bar_parity_in_every_window() {
    // A kick on every beat, a little louder under the snare on 2 and 4, as
    // a layered snare makes it: the bass points at the wrong beats, the
    // snare says which beats are not the bar's first.
    let (bpm, rate) = (120.0, 22_050);
    let (x, truth) = groove(bpm, rate, &[4; 36], &|beat| {
        if beat % 2 == 1 { 1.0 } else { 0.6 }
    });
    let total = x.len() as f64 / rate as f64;
    for seconds in [55.0, 50.0, 45.0, 40.0, 35.0] {
        let from = ((total - seconds) * rate as f64) as usize;
        let r = analyze(&x[from..], rate, Edge::End).expect("beats");
        let offset = from as f64 / rate as f64;
        let found: Vec<f64> = r.downbeats.iter().map(|d| d + offset).collect();
        assert!(found.len() >= 15, "{seconds} s: {} downbeats", found.len());
        // Beat 1 and beat 3 sound alike here; only a downbeat on 2 or 4 is wrong.
        let half_bar = 2.0 * 60.0 / bpm;
        let either: Vec<f64> = truth.iter().flat_map(|&t| [t, t + half_bar]).collect();
        let err = downbeat_error(&found, &either, 0.0);
        assert!(
            err < BEAT_TOLERANCE_S,
            "{seconds} s window: downbeat off by {err:.3} s"
        );
    }
}

#[test]
fn a_bar_of_three_far_from_the_edge_leaves_the_edge_bars() {
    // Kick on 1 and 3, snare on 2 and 4; a 3-beat bar 60 % in shifts every
    // bar after it by one beat. 1 and 3 sound alike, 2 or 4 would be wrong.
    let mut bars = vec![4; 13];
    bars.push(3);
    bars.extend([4; 9]);
    let (bpm, rate) = (120.0, 22_050);
    let (x, truth) = groove(bpm, rate, &bars, &|beat| {
        if beat % 2 == 0 { 1.0 } else { 0.0 }
    });
    let r = analyze(&x, rate, Edge::End).expect("beats");
    let slip = truth[14];
    let half_bar = 2.0 * 60.0 / bpm;
    let either: Vec<f64> = truth.iter().flat_map(|&t| [t, t + half_bar]).collect();
    let after = r.downbeats.iter().filter(|&&d| d >= slip + 1.0).count();
    assert!(
        after >= 5,
        "{after} downbeats after the slip, confidence {}",
        r.confidence
    );
    let err = downbeat_error(&r.downbeats, &either, slip + 1.0);
    assert!(
        err < BEAT_TOLERANCE_S,
        "downbeats after the slip off by {err:.3} s"
    );
}

/// Sustained chords, one per bar from each downbeat: C, F, G, A minor.
fn add_chords(x: &mut [f32], rate: u32, downbeats: &[f64], bar: f64) {
    const CHORDS: [[f32; 3]; 4] = [
        [261.6, 329.6, 392.0],
        [349.2, 440.0, 523.3],
        [392.0, 493.9, 587.3],
        [220.0, 261.6, 329.6],
    ];
    for (i, &at) in downbeats.iter().enumerate() {
        let start = (at * rate as f64) as usize;
        for n in 0..(bar * rate as f64) as usize {
            let Some(s) = x.get_mut(start + n) else {
                break;
            };
            let t = n as f32 / rate as f32;
            let tone: f32 = CHORDS[i % 4]
                .iter()
                .map(|f| (std::f32::consts::TAU * f * t).sin())
                .sum();
            *s += 0.08 * tone;
        }
    }
}

#[test]
fn chords_mark_the_first_beat_where_the_drums_cannot() {
    // Kick on every beat, snare on 2 and 4: beat 1 and beat 3 drum alike,
    // the chord changes only on 1.
    let (bpm, rate) = (120.0, 22_050);
    let (mut x, mut truth) = groove(bpm, rate, &[4; 36], &|_| 1.0);
    let bar = 4.0 * 60.0 / bpm;
    add_chords(&mut x, rate, &truth, bar);
    // The tracker may mark the bar line after the last bar too.
    truth.push(truth[truth.len() - 1] + bar);
    let total = x.len() as f64 / rate as f64;
    for seconds in [55.0, 50.0, 45.0, 40.0, 35.0] {
        let from = ((total - seconds) * rate as f64) as usize;
        let r = analyze(&x[from..], rate, Edge::End).expect("beats");
        let offset = from as f64 / rate as f64;
        let found: Vec<f64> = r.downbeats.iter().map(|d| d + offset).collect();
        assert!(found.len() >= 15, "{seconds} s: {} downbeats", found.len());
        let err = downbeat_error(&found, &truth, 0.0);
        assert!(
            err < BEAT_TOLERANCE_S,
            "{seconds} s window: downbeat off by {err:.3} s"
        );
    }
}
