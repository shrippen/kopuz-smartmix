//! The beat grid at one end of a track, from the host's decoded excerpt,
//! kept in the plugin's store so a track is analysed once.
//!
//! ```text
//! store "v2:<end>:<track>" --hit--> grid      ("<end>-long" for Reach::Long)
//!        | miss
//!        v
//! excerpt 60 s -> trim silence -> 55 s next to the music -> beat::analyze
//!        -> last/first 32 downbeats, each bar's loudness, the key -> store -> grid
//! ```

use std::fmt;
use std::ops::Range;

use kopuz_plugin_sdk::warn;

use crate::host::{Clip, End, Host};
use crate::key;
use crate::record::{Cached, EndBeats, decode, encode, store_key};
use crate::style::{Bars, EXTRA_LONG, LONG, LOOKBACK_BARS};

/// Room in the excerpt for silence before or after the music.
const SILENCE_SECONDS: f32 = 5.;
const SILENCE_WINDOW_SECONDS: f64 = 0.05;
const SILENCE_DB: f32 = -50.;
/// Confidence a tempo the track's tag confirms must reach.
pub const CONFIRMED_MIN: f32 = 0.2;
/// How far the analysed tempo may be from the tag, as a share.
const TAG_TOLERANCE: f32 = 0.02;
/// Tempos the tag may state at half or double time.
const TAG_MULTIPLES: [f32; 3] = [0.5, 1., 2.];
/// Below this the bar's first beat may be its second, which puts kick on snare.
pub const DOWNBEAT_MIN: f32 = 0.08;
/// Each track has a head and a tail entry.
const ENTRIES_PER_TRACK: u32 = 2;
/// Loudness of a bar with no signal, so the log stays finite.
const QUIET_DB: f32 = -120.;

/// RMS in dBFS, `QUIET_DB` for no signal.
fn level_db(samples: &[f32]) -> f32 {
    if samples.is_empty() {
        return QUIET_DB;
    }
    let mean_square = samples.iter().map(|s| s * s).sum::<f32>() / samples.len() as f32;
    (10. * mean_square.log10()).max(QUIET_DB)
}

/// How far into the track from its edge an analysis reaches.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Reach {
    Usual,
    /// Enough bars for a mix of `EXTRA_LONG`.
    Long,
}

impl Reach {
    /// What a mix of `bars` needs.
    pub fn of(bars: Bars) -> Reach {
        match bars {
            Bars::Fixed(bars) if bars > LONG => Reach::Long,
            _ => Reach::Usual,
        }
    }

    /// Seconds of audio asked for; kopuz gives at most 120.
    fn excerpt_seconds(self) -> f32 {
        match self {
            Reach::Usual => 60.,
            Reach::Long => 120.,
        }
    }

    /// Seconds next to the music's edge that are analysed.
    fn analysis_seconds(self) -> f64 {
        (self.excerpt_seconds() - SILENCE_SECONDS).into()
    }

    /// Downbeats kept next to the edge: the longest mix, and room before it
    /// to find a phrase.
    fn keep_downbeats(self) -> usize {
        let longest = match self {
            Reach::Usual => LONG,
            Reach::Long => EXTRA_LONG,
        };
        longest + LOOKBACK_BARS
    }

    /// The store entry for `end` of `track`: each reach has its own, so a
    /// short analysis is not taken for a long one.
    fn entry(self, track: &str, end: End) -> String {
        match self {
            Reach::Usual => store_key(end.name(), track),
            Reach::Long => store_key(&format!("{}-long", end.name()), track),
        }
    }
}

/// The span of samples between the first and last 50 ms window above -50 dBFS.
fn music_span(samples: &[f32], rate: u32) -> Option<Range<usize>> {
    let window = ((rate as f64 * SILENCE_WINDOW_SECONDS) as usize).max(1);
    let loud = |chunk: &[f32]| level_db(chunk) >= SILENCE_DB;

    let first = samples.chunks(window).position(loud)?;
    let last = samples.chunks(window).rposition(loud)?;
    Some(first * window..((last + 1) * window).min(samples.len()))
}

/// Loudness of each bar of `clip` between consecutive `downbeats`
/// (seconds into the track).
fn bar_loudness(clip: &Clip, downbeats: &[f64]) -> Vec<f32> {
    let index = |time: f64| {
        let at = ((time - clip.offset) * clip.rate as f64).max(0.) as usize;
        at.min(clip.samples.len())
    };
    downbeats
        .windows(2)
        .map(|bar| level_db(&clip.samples[index(bar[0])..index(bar[1])]))
        .collect()
}

/// The downbeats nearest the music's edge in `clip`, in seconds into the track.
fn analyze_clip(clip: &Clip, end: End, reach: Reach) -> Option<EndBeats> {
    let span = music_span(&clip.samples, clip.rate)?;
    let longest = (reach.analysis_seconds() * clip.rate as f64) as usize;
    let segment = match end {
        End::Tail => span.end.saturating_sub(longest).max(span.start)..span.end,
        End::Head => span.start..span.end.min(span.start + longest),
    };

    let edge = match end {
        End::Tail => beat::Edge::End,
        End::Head => beat::Edge::Start,
    };
    let found = beat::analyze(&clip.samples[segment.clone()], clip.rate, edge)?;
    let origin = clip.offset + segment.start as f64 / clip.rate as f64;
    let times: Vec<f64> = found.downbeats.iter().map(|t| origin + t).collect();
    let keep = reach.keep_downbeats();
    let kept = match end {
        End::Tail => &times[times.len().saturating_sub(keep)..],
        End::Head => &times[..times.len().min(keep)],
    };

    Some(EndBeats {
        bpm: found.bpm,
        confidence: found.confidence,
        residual_ms: found.residual_ms,
        downbeat_confidence: found.downbeat_confidence,
        key: key::detect(&clip.samples[segment], clip.rate),
        loudness_db: bar_loudness(clip, kept),
        downbeats: kept.to_vec(),
    })
}

/// What the store holds for `end` of `track`; `None` for a track not
/// analysed yet, or by another version.
fn stored<H: Host>(host: &H, track: &str, end: End, reach: Reach) -> Option<Cached> {
    let bytes = host.stored(&reach.entry(track, end)).ok()??;
    decode(&bytes)
}

/// Whether `beats_at` answers from the store, without decoding anything.
pub fn known<H: Host>(host: &H, track: &str, end: End, reach: Reach) -> bool {
    stored(host, track, end, reach).is_some()
}

/// The grid at `end` of `track`, `Ok(None)` when it has none. An `Err`
/// means no audio was to be had yet; nothing is stored then, so a later
/// call tries again.
pub fn beats_at<H: Host>(
    host: &H,
    track: &str,
    end: End,
    reach: Reach,
    keep: u32,
) -> Result<Option<EndBeats>, String> {
    match stored(host, track, end, reach) {
        Some(Cached::Beats(beats)) => return Ok(Some(beats)),
        Some(Cached::Failed) => return Ok(None),
        None => {}
    }

    let clip = host.excerpt(track, end, reach.excerpt_seconds())?;
    let beats = analyze_clip(&clip, end, reach);
    let cached = match &beats {
        Some(beats) => Cached::Beats(beats.clone()),
        None => Cached::Failed,
    };

    let saved = host
        .store(&reach.entry(track, end), &encode(&cached))
        .and_then(|()| host.trim(keep.saturating_mul(ENTRIES_PER_TRACK)));
    if let Err(error) = saved {
        warn!("smartmix could not keep an analysis: {error}");
    }
    Ok(beats)
}

/// Why a grid is not mixed on.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Doubt {
    /// 3/4, 5/4 or another bar that is not four beats.
    NotFourBeats,
    UnsureBars,
    TagDisagrees,
    UnsteadyTempo,
}

impl fmt::Display for Doubt {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.write_str(match self {
            Doubt::NotFourBeats => "not in bars of four beats",
            Doubt::UnsureBars => "not sure where a bar starts",
            Doubt::TagDisagrees => "the tempo is not the one in the tag",
            Doubt::UnsteadyTempo => "no steady tempo",
        })
    }
}

/// Why `beats` cannot be trusted, `None` when it can: its bars must be sure,
/// a tempo the tag confirms needs little confidence, a contradicted one none
/// is enough, and a track with no tag has to sound steady on its own.
pub fn doubt(beats: &EndBeats, tag: Option<f32>) -> Option<Doubt> {
    // `beat` names no bar start only where it hears another meter.
    if beats.downbeats.is_empty() {
        return Some(Doubt::NotFourBeats);
    }
    if beats.downbeat_confidence < DOWNBEAT_MIN {
        return Some(Doubt::UnsureBars);
    }
    let Some(tag) = tag.filter(|tag| *tag > 0.) else {
        return (beats.confidence < beat::CONFIDENT).then_some(Doubt::UnsteadyTempo);
    };

    let confirmed = TAG_MULTIPLES.iter().any(|multiple| {
        let expected = tag * multiple;
        (beats.bpm - expected).abs() <= expected * TAG_TOLERANCE
    });
    if !confirmed {
        return Some(Doubt::TagDisagrees);
    }
    (beats.confidence < CONFIRMED_MIN).then_some(Doubt::UnsteadyTempo)
}

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    use super::*;

    const RATE: u32 = 11_025;

    /// A kick on every beat, louder on each bar's first, and a hat between.
    fn clicks(bpm: f32, seconds: f32, tail_silence: f32) -> Vec<f32> {
        let total = ((seconds + tail_silence) * RATE as f32) as usize;
        let mut out = vec![0.; total];
        let beat = 60. / bpm;
        let mut index = 0;
        loop {
            let at = (index as f32 * beat * RATE as f32) as usize;
            if at >= (seconds * RATE as f32) as usize {
                break;
            }

            let gain = if index % 4 == 0 { 1. } else { 0.6 };
            for n in 0..(0.12 * RATE as f32) as usize {
                let t = n as f32 / RATE as f32;
                let tone = (2. * std::f32::consts::PI * (50. + 60. * (-t * 30.).exp()) * t).sin();
                if let Some(sample) = out.get_mut(at + n) {
                    *sample += gain * tone * (-t * 25.).exp();
                }
            }

            let hat = at + (beat * RATE as f32 / 2.) as usize;
            for n in 0..(0.03 * RATE as f32) as usize {
                let noise = ((n * 7919 + 13) % 201) as f32 / 100. - 1.;
                if let Some(sample) = out.get_mut(hat + n) {
                    *sample += 0.2 * noise * (1. - n as f32 / (0.03 * RATE as f32));
                }
            }
            index += 1;
        }
        out
    }

    #[derive(Default)]
    struct Fake {
        clip: RefCell<Option<Clip>>,
        store: RefCell<HashMap<String, Vec<u8>>>,
        excerpts: Cell<u32>,
        trimmed: Cell<Option<u32>>,
    }

    impl Host for Fake {
        fn excerpt(&self, _: &str, _: End, _: f32) -> Result<Clip, String> {
            self.excerpts.set(self.excerpts.get() + 1);
            let clip = self.clip.borrow();
            let clip = clip.as_ref().ok_or("no copy yet")?;
            Ok(Clip {
                rate: clip.rate,
                samples: clip.samples.clone(),
                offset: clip.offset,
            })
        }

        fn stored(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
            Ok(self.store.borrow().get(key).cloned())
        }

        fn store(&self, key: &str, value: &[u8]) -> Result<(), String> {
            self.store.borrow_mut().insert(key.into(), value.to_vec());
            Ok(())
        }

        fn trim(&self, keep: u32) -> Result<(), String> {
            self.trimmed.set(Some(keep));
            Ok(())
        }

        fn tempos(&self, tracks: &[String]) -> Result<Vec<Option<f32>>, String> {
            Ok(vec![None; tracks.len()])
        }
    }

    fn beats(bpm: f32, confidence: f32) -> EndBeats {
        EndBeats {
            bpm,
            confidence,
            downbeats: vec![0., 2.],
            ..EndBeats::fixture()
        }
    }

    #[test]
    fn silence_at_both_ends_is_trimmed() {
        let mut samples = vec![0.; RATE as usize];
        samples.extend(vec![0.5; 2 * RATE as usize]);
        samples.extend(vec![0.; RATE as usize]);

        let span = music_span(&samples, RATE).expect("music");
        let window = (RATE as f64 * SILENCE_WINDOW_SECONDS) as usize;
        assert!(span.start.abs_diff(RATE as usize) <= window);
        assert!(span.end.abs_diff(3 * RATE as usize) <= window);
        assert_eq!(music_span(&vec![0.001; 5 * RATE as usize], RATE), None);
    }

    #[test]
    fn a_click_clip_is_analysed_once() {
        let host = Fake::default();
        host.clip.replace(Some(Clip {
            rate: RATE,
            samples: clicks(128., 60., 4.),
            offset: 100.,
        }));

        let first = beats_at(&host, "t1", End::Tail, Reach::Usual, 5000)
            .expect("audio")
            .expect("a grid");
        assert!((first.bpm - 128.).abs() < 2., "bpm {}", first.bpm);
        assert!(
            first.downbeats.len() <= Reach::Usual.keep_downbeats() && first.downbeats.len() > 8
        );
        assert!(first.downbeats.windows(2).all(|p| p[0] < p[1]));
        assert_eq!(first.loudness_db.len(), first.downbeats.len() - 1);
        assert!(first.loudness_db.iter().all(|db| (-40. ..0.).contains(db)));

        // The music ends 60 s into the clip, 160 s into the track.
        let last = *first.downbeats.last().expect("downbeats");
        assert!(last <= 160. + 1e-6 && last > 150., "last {last}");
        assert_eq!(host.trimmed.get(), Some(10_000));

        let second = beats_at(&host, "t1", End::Tail, Reach::Usual, 5000).expect("audio");
        assert_eq!(second, Some(first));
        assert_eq!(host.excerpts.get(), 1);
    }

    #[test]
    fn a_head_keeps_the_first_downbeats_after_the_music_starts() {
        let host = Fake::default();
        let mut samples = vec![0.; 2 * RATE as usize];
        samples.extend(clicks(128., 58., 0.));
        host.clip.replace(Some(Clip {
            rate: RATE,
            samples,
            offset: 0.,
        }));

        let grid = beats_at(&host, "t1", End::Head, Reach::Usual, 5000)
            .expect("audio")
            .expect("a grid");
        assert!(grid.downbeats[0] >= 1.9, "first {}", grid.downbeats[0]);
        assert!(grid.downbeats[0] < 2. + 60. * 4. / 128.);
    }

    #[test]
    fn a_long_reach_finds_the_bars_of_an_extra_long_mix() {
        let host = Fake::default();
        host.clip.replace(Some(Clip {
            rate: RATE,
            samples: clicks(128., 116., 4.),
            offset: 100.,
        }));
        let bars = |reach| {
            let found = beats_at(&host, "t1", End::Tail, reach, 5000).expect("audio");
            found.expect("a grid").downbeats.len()
        };

        assert!(bars(Reach::Usual) <= EXTRA_LONG);
        // Kept apart: the short analysis does not stand in for the long one.
        assert_eq!(bars(Reach::Long), EXTRA_LONG + LOOKBACK_BARS);
        assert_eq!(host.excerpts.get(), 2);
    }

    #[test]
    fn only_an_extra_long_mix_needs_the_long_reach() {
        assert_eq!(Reach::of(Bars::Auto), Reach::Usual);
        assert_eq!(Reach::of(Bars::Fixed(LONG)), Reach::Usual);
        assert_eq!(Reach::of(Bars::Fixed(EXTRA_LONG)), Reach::Long);
    }

    #[test]
    fn a_failed_analysis_is_stored_and_not_retried() {
        let host = Fake::default();
        host.clip.replace(Some(Clip {
            rate: RATE,
            samples: vec![0.; 30 * RATE as usize],
            offset: 0.,
        }));

        assert_eq!(
            beats_at(&host, "t1", End::Head, Reach::Usual, 5000),
            Ok(None)
        );
        assert_eq!(
            beats_at(&host, "t1", End::Head, Reach::Usual, 5000),
            Ok(None)
        );
        assert_eq!(host.excerpts.get(), 1);
    }

    #[test]
    fn no_audio_yet_is_not_stored() {
        let host = Fake::default();
        assert!(beats_at(&host, "t1", End::Head, Reach::Usual, 5000).is_err());
        assert!(host.store.borrow().is_empty());
    }

    #[test]
    fn an_old_version_is_analysed_again() {
        let host = Fake::default();
        host.clip.replace(Some(Clip {
            rate: RATE,
            samples: vec![0.; 30 * RATE as usize],
            offset: 0.,
        }));
        host.store
            .borrow_mut()
            .insert(store_key("head", "t1"), vec![0, 1]);

        assert_eq!(
            beats_at(&host, "t1", End::Head, Reach::Usual, 5000),
            Ok(None)
        );
        assert_eq!(host.excerpts.get(), 1);
    }

    #[test]
    fn a_tag_confirms_a_tempo_at_half_or_double_time() {
        assert_eq!(doubt(&beats(128.5, 0.25), Some(128.)), None);
        assert_eq!(doubt(&beats(64., 0.25), Some(128.)), None);
        assert_eq!(doubt(&beats(256., 0.25), Some(128.)), None);
        assert_eq!(
            doubt(&beats(128., 0.1), Some(128.)),
            Some(Doubt::UnsteadyTempo)
        );
    }

    #[test]
    fn a_contradicting_tag_rejects() {
        assert_eq!(
            doubt(&beats(140., 0.9), Some(128.)),
            Some(Doubt::TagDisagrees)
        );
        assert_eq!(
            doubt(&beats(131., 0.9), Some(128.)),
            Some(Doubt::TagDisagrees)
        );
    }

    #[test]
    fn unsure_bars_are_not_trusted() {
        let unsure = EndBeats {
            downbeat_confidence: DOWNBEAT_MIN - 0.01,
            ..beats(128., 0.9)
        };
        assert_eq!(doubt(&unsure, None), Some(Doubt::UnsureBars));
        assert_eq!(doubt(&unsure, Some(128.)), Some(Doubt::UnsureBars));
    }

    #[test]
    fn another_meter_is_not_trusted_even_with_a_tag() {
        let waltz = EndBeats {
            downbeats: vec![],
            loudness_db: vec![],
            downbeat_confidence: 0.,
            ..beats(128., 0.9)
        };
        assert_eq!(doubt(&waltz, Some(128.)), Some(Doubt::NotFourBeats));
    }

    #[test]
    fn no_tag_needs_a_steady_tempo() {
        assert_eq!(doubt(&beats(128., beat::CONFIDENT), None), None);
        assert_eq!(
            doubt(&beats(128., beat::CONFIDENT - 0.01), None),
            Some(Doubt::UnsteadyTempo)
        );
        assert_eq!(doubt(&beats(128., 0.9), Some(0.)), None);
    }
}
