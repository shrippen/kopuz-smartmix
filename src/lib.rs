//! Smart mix: mixes out of a track into the next on the beat.
//!
//! ```text
//! transition(A, B)
//!   AudioMuse-AI ready  ─▶ its plan, unless its keys clash and the
//!                          setting asks for matching ones
//!   pending             ─▶ the local plan for now, ask again in AGAIN_MS
//!   unavailable / off   ─▶ the local plan: A's tempo eased onto B's, from
//!                          where A's outro starts for as long as B's intro
//!                          lasts, the bands handed over halfway
//!   neither             ─▶ kopuz's own crossfade
//!
//! local plan, both tracks new
//!   1st call  A's end analysed and stored    ─▶ ask again in NEXT_END_MS
//!   2nd call  B's start analysed and stored  ─▶ the plan
//! ```
//! The setting `source` keeps it to AudioMuse-AI (a phone's default, to
//! spare the battery) or to this device.

mod analysis;
mod audiomuse;
mod grid;
mod host;
mod key;
mod phrase;
mod plan;
mod record;
mod style;

use kopuz_plugin_sdk::info;
use kopuz_plugin_sdk::integration::{
    Integration, Settings, Song, TransitionAnswer, TransitionPlan,
};

use analysis::{Reach, beats_at, known, trusted};
use host::{End, Host, MuseAnswer, Wasm};
use key::Key;
use plan::Planned;
use style::{KeyRule, Style};

/// Semitones per octave, for the pitch a turntable's speed change moves.
const SEMITONES: f64 = 12.;
/// How long until kopuz asks again while AudioMuse-AI is still analysing.
const AGAIN_MS: u32 = 5_000;
/// How long until kopuz asks again when the next track's start is still to
/// be analysed. kopuz stops a call after 7 s, and one track end means
/// decoding a whole file: on a slow device two may not fit.
const NEXT_END_MS: u32 = 100;

pub struct SmartMix {
    style: Style,
    host: Wasm,
}

/// Whether the keys clash, with A moved by the pitch its speed change
/// brings; unknown keys never clash.
fn keys_clash(tail: Option<Key>, head: Option<Key>, speed: f64) -> bool {
    let (Some(a), Some(b)) = (tail, head) else {
        return false;
    };
    let shift = (SEMITONES * speed.log2()).round() as i32;
    !a.shifted(shift).mixes_with(b)
}

/// Whether AudioMuse-AI's `plan` plays clashing keys together, by the keys it
/// measured of both songs.
fn served_keys_clash<H: Host>(
    host: &H,
    outgoing: &Song,
    incoming: &Song,
    plan: &TransitionPlan,
) -> bool {
    let key = |song: &Song| {
        let named = host.audiomuse_key(&song.key)?;
        Key::named(&named.tonic, &named.scale)
    };
    // Either deck may be sped up; halfway through, both are heard.
    let halfway = |speeds: &[f32]| speeds.get(speeds.len() / 2).copied().unwrap_or(1.);
    let speed = halfway(&plan.outgoing.speed) / halfway(&plan.incoming.speed);

    keys_clash(key(outgoing), key(incoming), speed.into())
}

/// What came of planning on this device.
// One value per call; a box would only add a step for the reader.
#[allow(clippy::large_enum_variant)]
enum Local {
    Plan(TransitionPlan),
    /// The two do not mix, or one's grid is not to be trusted.
    Crossfade,
    /// One track end is analysed and stored, the other is left to a call of its own.
    Unfinished,
}

/// This device's plan for `outgoing` into `incoming`. Analyses at most one
/// new track end, unless the host cannot store it.
fn transition_with<H: Host>(
    host: &H,
    style: &Style,
    outgoing: &Song,
    incoming: &Song,
) -> Result<Local, String> {
    // Each way out says why, so a transition that only crossfades can be told apart.
    let reach = Reach::of(style.bars);
    let tail_was_known = known(host, &outgoing.key, End::Tail, reach);
    let Some(tail) = beats_at(host, &outgoing.key, End::Tail, reach, style.keep)? else {
        info!("smartmix: no steady beat at the end of {}", outgoing.title);
        return Ok(Local::Crossfade);
    };
    let just_stored = !tail_was_known && known(host, &outgoing.key, End::Tail, reach);
    if just_stored && !known(host, &incoming.key, End::Head, reach) {
        return Ok(Local::Unfinished);
    }
    let Some(head) = beats_at(host, &incoming.key, End::Head, reach, style.keep)? else {
        info!(
            "smartmix: no steady beat at the start of {}",
            incoming.title
        );
        return Ok(Local::Crossfade);
    };

    // The file's tag first, else what AudioMuse-AI measured.
    let tracks = [outgoing.key.clone(), incoming.key.clone()];
    let (tags, measured) = (host.tempos(&tracks)?, host.audiomuse_tempos(&tracks));
    let tag = |index: usize| {
        let held = |found: &[Option<f32>]| found.get(index).copied().flatten();
        held(&tags).or_else(|| held(&measured))
    };
    if !trusted(&tail, tag(0)) || !trusted(&head, tag(1)) {
        info!(
            "smartmix: not sure of the beat: {} {:.1} BPM ({:.2}, tag {:?}), {} {:.1} BPM ({:.2}, tag {:?})",
            outgoing.title,
            tail.bpm,
            tail.confidence,
            tag(0),
            incoming.title,
            head.bpm,
            head.confidence,
            tag(1),
        );
        return Ok(Local::Crossfade);
    }

    let Some(Planned {
        plan,
        bars,
        speed,
        cut_bars,
    }) = plan::plan(&tail, &head, style)
    else {
        info!(
            "smartmix: {} ({:.1} BPM) and {} ({:.1} BPM) do not line up within the tempo limits",
            outgoing.title, tail.bpm, incoming.title, head.bpm
        );
        return Ok(Local::Crossfade);
    };

    if style.key_rule == KeyRule::Match && keys_clash(tail.key, head.key, speed) {
        info!(
            "smartmix: the keys of {} ({:?}) and {} ({:?}) clash",
            outgoing.title, tail.key, incoming.title, head.key
        );
        return Ok(Local::Crossfade);
    }

    info!(
        "smartmix: mixing {} ({:.1} BPM) into {} ({:.1} BPM) from {:.1} s, {bars} bars, {cut_bars} bars of the outro left out",
        outgoing.title, tail.bpm, incoming.title, head.bpm, plan.start
    );
    Ok(Local::Plan(plan))
}

/// AudioMuse-AI's plan when it has one, else this device's, and whether to
/// ask again for AudioMuse-AI's. An audio error means a track has no copy
/// on disk yet: no local plan for now, and kopuz asks again once it has.
fn answer_with<H: Host>(
    host: &H,
    style: &Style,
    outgoing: &Song,
    incoming: &Song,
) -> TransitionAnswer {
    let mut again_ms = None;
    if style.source.asks_audiomuse() {
        match host.audiomuse_mix(&outgoing.key, &incoming.key) {
            // No plan from here either: the keys are the songs', whoever plans.
            MuseAnswer::Ready(plan)
                if style.key_rule == KeyRule::Match
                    && served_keys_clash(host, outgoing, incoming, &plan) =>
            {
                info!(
                    "smartmix: the keys of {} and {} clash, as AudioMuse-AI measured them",
                    outgoing.title, incoming.title
                );
                return TransitionAnswer {
                    plan: None,
                    again_ms: None,
                };
            }
            MuseAnswer::Ready(plan) => {
                info!(
                    "smartmix: mixing {} into {} as AudioMuse-AI plans, from {:.1} s",
                    outgoing.title, incoming.title, plan.start
                );
                return TransitionAnswer {
                    plan: Some(plan),
                    again_ms: None,
                };
            }
            MuseAnswer::Pending => again_ms = Some(AGAIN_MS),
            MuseAnswer::Unavailable => {}
        }
    }
    if !style.source.plans_here() {
        return TransitionAnswer {
            plan: None,
            again_ms,
        };
    }

    let plan = match transition_with(host, style, outgoing, incoming) {
        Ok(Local::Plan(plan)) => Some(plan),
        Ok(Local::Crossfade) => None,
        Ok(Local::Unfinished) => {
            again_ms = Some(NEXT_END_MS);
            None
        }
        Err(error) => {
            info!("smartmix: no plan for {}: {error}", incoming.title);
            None
        }
    };
    TransitionAnswer { plan, again_ms }
}

impl Integration for SmartMix {
    fn open(settings: Settings) -> Self {
        let style = Style::from_settings(&settings);
        SmartMix {
            host: Wasm::new(&style.server.url, &style.server.token),
            style,
        }
    }

    fn transition(&self, outgoing: Song, incoming: Song) -> Result<TransitionAnswer, String> {
        Ok(answer_with(&self.host, &self.style, &outgoing, &incoming))
    }
}

kopuz_plugin_sdk::export_integration!(SmartMix);

#[cfg(test)]
mod tests {
    use std::cell::{Cell, RefCell};
    use std::collections::HashMap;

    use kopuz_plugin_sdk::integration::{Bands, DeckCurves};

    use super::*;
    use host::{Clip, NamedKey};
    use key::Mode;
    use style::Source;

    /// A host whose AudioMuse-AI answers `mix`; counts what is asked. It has
    /// no audio and keeps nothing unless a test says so.
    struct Fake {
        mix: RefCell<Option<MuseAnswer>>,
        excerpts: Cell<u32>,
        asked: Cell<u32>,
        /// The keys of `a` and `b` in AudioMuse-AI's words.
        keys: [Option<(&'static str, &'static str)>; 2],
        /// Every excerpt, `None` while no track has a copy.
        audio: Option<Vec<f32>>,
        store: Option<RefCell<HashMap<String, Vec<u8>>>>,
    }

    impl Fake {
        fn answering(mix: MuseAnswer) -> Fake {
            Fake {
                mix: RefCell::new(Some(mix)),
                excerpts: Cell::new(0),
                asked: Cell::new(0),
                keys: [None; 2],
                audio: None,
                store: None,
            }
        }

        /// Tracks with a beat, and no AudioMuse-AI.
        fn with_audio() -> Fake {
            Fake {
                audio: Some(pulse()),
                store: Some(RefCell::default()),
                ..Fake::answering(MuseAnswer::Unavailable)
            }
        }
    }

    impl Host for Fake {
        fn excerpt(&self, _: &str, _: End, _: f32) -> Result<Clip, String> {
            self.excerpts.set(self.excerpts.get() + 1);
            Ok(Clip {
                rate: RATE,
                samples: self.audio.clone().ok_or("no copy yet")?,
                offset: 0.,
            })
        }
        fn stored(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
            let store = self.store.as_ref();
            Ok(store.and_then(|store| store.borrow().get(key).cloned()))
        }
        fn store(&self, key: &str, value: &[u8]) -> Result<(), String> {
            let store = self.store.as_ref().ok_or("the disk is full")?;
            store.borrow_mut().insert(key.into(), value.to_vec());
            Ok(())
        }
        fn trim(&self, _: u32) -> Result<(), String> {
            Ok(())
        }
        fn tempos(&self, tracks: &[String]) -> Result<Vec<Option<f32>>, String> {
            Ok(vec![None; tracks.len()])
        }
        fn audiomuse_mix(&self, _: &str, _: &str) -> MuseAnswer {
            self.asked.set(self.asked.get() + 1);
            self.mix
                .borrow_mut()
                .take()
                .unwrap_or(MuseAnswer::Unavailable)
        }
        fn audiomuse_key(&self, track: &str) -> Option<NamedKey> {
            let (tonic, scale) = self.keys[usize::from(track == "b")]?;
            Some(NamedKey {
                tonic: tonic.into(),
                scale: scale.into(),
            })
        }
    }

    const RATE: u32 = 11_025;

    /// 30 s of a low thump every half second.
    fn pulse() -> Vec<f32> {
        (0..30 * RATE)
            .map(|n| (n % (RATE / 2)) as f32 / RATE as f32)
            .map(|t| (2. * std::f32::consts::PI * 80. * t).sin() * (-t * 30.).exp())
            .collect()
    }

    fn song(track: &str) -> Song {
        Song {
            key: track.into(),
            title: track.into(),
            artist: "Ada".into(),
            album: String::new(),
            duration_ms: Some(200_000),
        }
    }

    fn served_plan() -> TransitionPlan {
        let flat = DeckCurves {
            volume: vec![1., 0.],
            speed: vec![1.; 2],
            high_db: vec![0.; 2],
            mid_db: vec![0.; 2],
            bass_db: vec![0.; 2],
            highpass_hz: None,
        };
        TransitionPlan {
            start: 180.,
            length: 1.,
            entry: 0.,
            step: 1.,
            bands: Bands {
                high_hz: 4_000.,
                mid_hz: 1_000.,
                mid_q: 0.7,
                bass_hz: 150.,
            },
            outgoing: flat.clone(),
            incoming: flat,
        }
    }

    fn with(source: Source) -> Style {
        Style {
            source,
            ..Style::default()
        }
    }

    #[test]
    fn audiomuse_plan_is_taken_and_nothing_is_analysed() {
        let host = Fake::answering(MuseAnswer::Ready(served_plan()));
        let answer = answer_with(&host, &with(Source::Auto), &song("a"), &song("b"));
        assert_eq!(answer.plan, Some(served_plan()));
        assert_eq!(answer.again_ms, None);
        assert_eq!(host.excerpts.get(), 0);
    }

    #[test]
    fn a_call_analyses_one_new_track_end_and_asks_for_another_call() {
        let host = Fake::with_audio();
        let ask = || answer_with(&host, &with(Source::Local), &song("a"), &song("b"));

        assert!(ask().again_ms.is_some(), "the next track is still to do");
        assert_eq!(host.excerpts.get(), 1);
        assert_eq!(ask().again_ms, None);
        assert_eq!(host.excerpts.get(), 2);
        ask();
        assert_eq!(host.excerpts.get(), 2, "both ends are kept");
    }

    #[test]
    fn a_host_that_keeps_nothing_is_not_asked_forever() {
        let host = Fake {
            store: None,
            ..Fake::with_audio()
        };
        let answer = answer_with(&host, &with(Source::Local), &song("a"), &song("b"));
        assert_eq!(answer.again_ms, None);
        assert_eq!(host.excerpts.get(), 2);
    }

    /// What becomes of AudioMuse-AI's plan for songs in these keys, with A
    /// played at `speed`.
    fn served_in(
        keys: [Option<(&'static str, &'static str)>; 2],
        key_rule: KeyRule,
        speed: f32,
    ) -> Option<TransitionPlan> {
        let mut plan = served_plan();
        plan.outgoing.speed = vec![speed; 2];
        let host = Fake {
            keys,
            ..Fake::answering(MuseAnswer::Ready(plan))
        };
        let style = Style {
            key_rule,
            ..with(Source::AudioMuse)
        };

        let answer = answer_with(&host, &style, &song("a"), &song("b"));
        assert_eq!(answer.again_ms, None);
        answer.plan
    }

    const IN_C: Option<(&str, &str)> = Some(("C", "major"));
    const IN_D: Option<(&str, &str)> = Some(("D", "major"));

    #[test]
    fn matching_only_drops_an_audiomuse_plan_whose_keys_clash() {
        assert_eq!(served_in([IN_C, IN_D], KeyRule::Match, 1.), None);
        assert!(served_in([IN_C, IN_D], KeyRule::Ignore, 1.).is_some());
        assert!(served_in([IN_C, Some(("A", "minor"))], KeyRule::Match, 1.).is_some());
    }

    #[test]
    fn an_audiomuse_plan_is_judged_at_the_pitch_a_plays_at() {
        // 6 % faster lifts C major by a semitone, onto D flat.
        assert_eq!(served_in([IN_C, IN_C], KeyRule::Match, 1.06), None);
        assert!(served_in([IN_C, Some(("Db", "major"))], KeyRule::Match, 1.06).is_some());
    }

    #[test]
    fn an_audiomuse_plan_with_an_unknown_key_plays() {
        assert!(served_in([IN_C, None], KeyRule::Match, 1.).is_some());
        assert!(served_in([IN_C, Some(("H", "locrian"))], KeyRule::Match, 1.).is_some());
    }

    #[test]
    fn while_audiomuse_analyses_the_local_plan_stands_in_and_kopuz_asks_again() {
        let host = Fake::answering(MuseAnswer::Pending);
        let answer = answer_with(&host, &with(Source::Auto), &song("a"), &song("b"));
        assert_eq!(answer.again_ms, Some(AGAIN_MS));
        assert!(host.excerpts.get() > 0, "planned here meanwhile");
    }

    #[test]
    fn only_audiomuse_never_analyses_here() {
        let host = Fake::answering(MuseAnswer::Pending);
        let answer = answer_with(&host, &with(Source::AudioMuse), &song("a"), &song("b"));
        assert_eq!((answer.plan, answer.again_ms), (None, Some(AGAIN_MS)));
        assert_eq!(host.excerpts.get(), 0);
    }

    #[test]
    fn only_this_device_never_asks_audiomuse() {
        let host = Fake::answering(MuseAnswer::Ready(served_plan()));
        let answer = answer_with(&host, &with(Source::Local), &song("a"), &song("b"));
        assert_eq!(answer.plan, None, "no audio here yet");
        assert_eq!(host.asked.get(), 0);
    }

    const C_MAJOR: Key = Key {
        tonic: 0,
        mode: Mode::Major,
    };
    const D_MAJOR: Key = Key {
        tonic: 2,
        mode: Mode::Major,
    };
    const C_SHARP_MAJOR: Key = Key {
        tonic: 1,
        mode: Mode::Major,
    };

    #[test]
    fn a_clash_is_judged_at_the_pitch_a_plays_at() {
        assert!(keys_clash(Some(C_MAJOR), Some(D_MAJOR), 1.));
        assert!(!keys_clash(Some(C_MAJOR), Some(C_MAJOR), 1.));
        // 6 % faster lifts C major by a semitone, onto C sharp.
        assert!(keys_clash(Some(C_MAJOR), Some(C_MAJOR), 1.06));
        assert!(!keys_clash(Some(C_MAJOR), Some(C_SHARP_MAJOR), 1.06));
    }

    #[test]
    fn an_unknown_key_never_clashes() {
        assert!(!keys_clash(None, Some(D_MAJOR), 1.));
        assert!(!keys_clash(Some(C_MAJOR), None, 1.));
    }
}
