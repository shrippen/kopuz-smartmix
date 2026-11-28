//! Beat mix: mixes out of a track into the next on the beat, easing the
//! outgoing track's tempo onto the incoming one's, from where A's outro
//! starts for as long as B's intro lasts, with the bands handed over halfway.

mod analysis;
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

use analysis::{beats_at, trusted};
use host::{End, Host, Wasm};
use plan::Planned;
use record::EndBeats;
use style::{KeyRule, Style};

/// Semitones per octave, for the pitch a turntable's speed change moves.
const SEMITONES: f64 = 12.;

pub struct BeatMix {
    style: Style,
}

/// Whether the keys clash, with A moved by the pitch its speed change
/// brings; unknown keys never clash.
fn keys_clash(tail: &EndBeats, head: &EndBeats, speed: f64) -> bool {
    let (Some(a), Some(b)) = (tail.key, head.key) else {
        return false;
    };
    let shift = (SEMITONES * speed.log2()).round() as i32;
    !a.shifted(shift).mixes_with(b)
}

/// The plan for `outgoing` into `incoming`, `None` when they do not
/// mix or one's grid is not to be trusted.
fn transition_with<H: Host>(
    host: &H,
    style: &Style,
    outgoing: &Song,
    incoming: &Song,
) -> Result<Option<TransitionPlan>, String> {
    // Each way out says why, so a transition that only crossfades can be told apart.
    let Some(tail) = beats_at(host, &outgoing.key, End::Tail, style.keep)? else {
        info!("beatmix: no steady beat at the end of {}", outgoing.title);
        return Ok(None);
    };
    let Some(head) = beats_at(host, &incoming.key, End::Head, style.keep)? else {
        info!("beatmix: no steady beat at the start of {}", incoming.title);
        return Ok(None);
    };

    let keys = [outgoing.key.clone(), incoming.key.clone()];
    let tags = host.tempos(&keys)?;
    let tag = |index: usize| tags.get(index).copied().flatten();
    if !trusted(&tail, tag(0)) || !trusted(&head, tag(1)) {
        info!(
            "beatmix: not sure of the beat: {} {:.1} BPM ({:.2}, tag {:?}), {} {:.1} BPM ({:.2}, tag {:?})",
            outgoing.title,
            tail.bpm,
            tail.confidence,
            tag(0),
            incoming.title,
            head.bpm,
            head.confidence,
            tag(1),
        );
        return Ok(None);
    }

    let Some(Planned {
        plan,
        bars,
        speed,
        cut_bars,
    }) = plan::plan(&tail, &head, style)
    else {
        info!(
            "beatmix: {} ({:.1} BPM) and {} ({:.1} BPM) do not line up within the tempo limits",
            outgoing.title, tail.bpm, incoming.title, head.bpm
        );
        return Ok(None);
    };

    if style.key == KeyRule::Match && keys_clash(&tail, &head, speed) {
        info!(
            "beatmix: the keys of {} ({:?}) and {} ({:?}) clash",
            outgoing.title, tail.key, incoming.title, head.key
        );
        return Ok(None);
    }

    info!(
        "beatmix: mixing {} ({:.1} BPM) into {} ({:.1} BPM) from {:.1} s, {bars} bars, {cut_bars} bars of the outro left out",
        outgoing.title, tail.bpm, incoming.title, head.bpm, plan.start
    );
    Ok(Some(plan))
}

impl Integration for BeatMix {
    fn open(settings: Settings) -> Self {
        BeatMix {
            style: Style::from_settings(&settings),
        }
    }

    /// An audio error means the track has no copy on disk yet: no plan, and
    /// the daemon crossfades as usual.
    fn transition(&self, outgoing: Song, incoming: Song) -> Result<TransitionAnswer, String> {
        let plan = match transition_with(&Wasm, &self.style, &outgoing, &incoming) {
            Ok(plan) => plan,
            Err(error) => {
                info!("beatmix: no plan for {}: {error}", incoming.title);
                None
            }
        };
        Ok(TransitionAnswer {
            plan,
            again_ms: None,
        })
    }
}

kopuz_plugin_sdk::export_integration!(BeatMix);

#[cfg(test)]
mod tests {
    use super::*;
    use key::{Key, Mode};

    fn end(key: Option<Key>) -> EndBeats {
        EndBeats {
            bpm: 120.,
            confidence: 1.,
            residual_ms: 5.,
            downbeat_confidence: 1.,
            key,
            downbeats: vec![],
            loudness_db: vec![],
        }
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
        assert!(keys_clash(&end(Some(C_MAJOR)), &end(Some(D_MAJOR)), 1.));
        assert!(!keys_clash(&end(Some(C_MAJOR)), &end(Some(C_MAJOR)), 1.));
        // 6 % faster lifts C major by a semitone, onto C sharp.
        assert!(keys_clash(&end(Some(C_MAJOR)), &end(Some(C_MAJOR)), 1.06));
        assert!(!keys_clash(
            &end(Some(C_MAJOR)),
            &end(Some(C_SHARP_MAJOR)),
            1.06
        ));
    }

    #[test]
    fn an_unknown_key_never_clashes() {
        assert!(!keys_clash(&end(None), &end(Some(D_MAJOR)), 1.));
        assert!(!keys_clash(&end(Some(C_MAJOR)), &end(None), 1.));
    }
}
