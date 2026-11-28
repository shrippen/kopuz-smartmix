//! Onset envelope: how sharply the energy rises, per frame, in two bands.

/// Target rate after decimation; plenty for kicks and hats.
const TARGET_RATE: f32 = 11_025.0;
/// Envelope frames per second (approximate; the hop is a whole sample count).
const FRAME_HZ: f32 = 150.0;
/// Corner of the bass band that carries kick drums.
const BASS_HZ: f64 = 150.0;
/// What is left above this corner carries snares and claps.
const HIGH_HZ: f64 = 1_500.0;
const BUTTERWORTH_Q: f64 = std::f64::consts::FRAC_1_SQRT_2;
/// Gain inside the log compression; makes quiet onsets count next to loud ones.
const LOG_GAIN: f32 = 1000.0;
/// Below this RMS the excerpt counts as silence (about -80 dB).
const SILENCE_RMS: f32 = 1e-4;

pub(crate) struct Envelope {
    /// Frames per second.
    pub rate: f32,
    /// Samples per frame, at the decimated rate.
    pub hop: usize,
    /// Decimated sample rate.
    pub sample_rate: f32,
    /// Bass and broadband flux, each scaled to a mean of 1, summed.
    pub onset: Vec<f32>,
    /// Bass flux alone, scaled to a mean of 1; marks bar accents.
    pub bass: Vec<f32>,
    /// Flux above `HIGH_HZ`, scaled to a mean of 1; marks backbeats.
    pub high: Vec<f32>,
    /// The decimated signal, for the harmony at each beat.
    pub samples: Vec<f32>,
}

/// `None` for silence.
pub(crate) fn compute(mono: &[f32], rate: u32) -> Option<Envelope> {
    let factor = ((rate as f32 / TARGET_RATE).round() as usize).max(1);
    let sample_rate = rate as f32 / factor as f32;
    let full = decimate(mono, factor);
    let rms = (full.iter().map(|x| x * x).sum::<f32>() / full.len().max(1) as f32).sqrt();
    if rms < SILENCE_RMS {
        return None;
    }

    let hop = (sample_rate / FRAME_HZ).round() as usize;
    let bass_signal = low_pass(&full, BASS_HZ, sample_rate as f64);
    let bass = unit_mean(flux(&bass_signal, hop));
    let broad = unit_mean(flux(&full, hop));
    if bass.is_empty() {
        return None;
    }
    let below_high = low_pass(&full, HIGH_HZ, sample_rate as f64);
    let high_signal: Vec<f32> = full
        .iter()
        .zip(&below_high)
        .map(|(x, low)| x - low)
        .collect();
    let high = unit_mean(flux(&high_signal, hop));

    let onset = bass.iter().zip(&broad).map(|(a, b)| a + b).collect();
    Some(Envelope {
        rate: sample_rate / hop as f32,
        hop,
        sample_rate,
        onset,
        bass,
        high,
        samples: full,
    })
}

/// Box filter + drop; cheap low-pass, aliasing above 5 kHz does not matter here.
fn decimate(x: &[f32], factor: usize) -> Vec<f32> {
    x.chunks_exact(factor)
        .map(|c| c.iter().sum::<f32>() / factor as f32)
        .collect()
}

/// Second-order Butterworth low-pass (RBJ cookbook), run in f64 because the
/// corner is far below the sample rate.
fn low_pass(x: &[f32], corner: f64, rate: f64) -> Vec<f32> {
    let w = 2.0 * std::f64::consts::PI * corner / rate;
    let alpha = w.sin() / (2.0 * BUTTERWORTH_Q);
    let a0 = 1.0 + alpha;
    let b1 = (1.0 - w.cos()) / a0;
    let b0 = b1 / 2.0;
    let a1 = -2.0 * w.cos() / a0;
    let a2 = (1.0 - alpha) / a0;

    let (mut x1, mut x2, mut y1, mut y2) = (0.0, 0.0, 0.0, 0.0);
    x.iter()
        .map(|&s| {
            let s = s as f64;
            let y = b0 * (s + x2) + b1 * x1 - a1 * y1 - a2 * y2;
            (x2, x1, y2, y1) = (x1, s, y1, y);
            y as f32
        })
        .collect()
}

/// Half-wave rectified rise of log frame energy. Frame `i` covers samples
/// `i*hop..(i+1)*hop`; its value is the rise from frame `i - 1`.
fn flux(x: &[f32], hop: usize) -> Vec<f32> {
    let energy: Vec<f32> = x
        .chunks_exact(hop)
        .map(|c| c.iter().map(|s| s * s).sum::<f32>() / hop as f32)
        .collect();
    let mean = energy.iter().sum::<f32>() / energy.len().max(1) as f32;
    if mean <= 0.0 {
        return Vec::new();
    }

    let log: Vec<f32> = energy
        .iter()
        .map(|e| (1.0 + LOG_GAIN * e / mean).ln())
        .collect();
    let mut out = vec![0.0];
    out.extend(log.windows(2).map(|w| (w[1] - w[0]).max(0.0)));
    out
}

fn unit_mean(mut x: Vec<f32>) -> Vec<f32> {
    let mean = x.iter().sum::<f32>() / x.len().max(1) as f32;
    if mean <= 0.0 {
        return Vec::new();
    }
    x.iter_mut().for_each(|v| *v /= mean);
    x
}
