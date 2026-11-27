//! Beat mix: mixes out of a track into the next on the beat, easing the
//! outgoing track's tempo onto the incoming one's, bass swapped halfway.

mod analysis;
mod host;
mod plan;
mod record;

use kopuz_plugin_sdk::integration::{Integration, Settings, Song, TransitionPlan};

use analysis::{beats_at, trusted};
use host::{End, Host, Wasm};

const DEFAULT_KEEP: u32 = 5_000;

pub struct BeatMix {
    keep: u32,
}

/// The plan for `outgoing` into `incoming`, `None` when they do not
/// mix or one's grid is not to be trusted.
fn transition_with<H: Host>(
    host: &H,
    keep: u32,
    outgoing: &Song,
    incoming: &Song,
) -> Result<Option<TransitionPlan>, String> {
    let Some(tail) = beats_at(host, &outgoing.key, End::Tail, keep)? else {
        return Ok(None);
    };
    let Some(head) = beats_at(host, &incoming.key, End::Head, keep)? else {
        return Ok(None);
    };

    let keys = [outgoing.key.clone(), incoming.key.clone()];
    let tags = host.tempos(&keys)?;
    let tag = |index: usize| tags.get(index).copied().flatten();
    if !trusted(&tail, tag(0)) || !trusted(&head, tag(1)) {
        return Ok(None);
    }

    Ok(plan::plan(&tail.downbeats, &head.downbeats))
}

impl Integration for BeatMix {
    fn open(settings: Settings) -> Self {
        let keep = settings
            .get("max-analyses")
            .and_then(|value| value.trim().parse().ok())
            .filter(|keep| *keep > 0)
            .unwrap_or(DEFAULT_KEEP);
        BeatMix { keep }
    }

    /// An audio error means the track has no copy on disk yet: no plan, and
    /// the daemon crossfades as usual.
    fn transition(&self, outgoing: Song, incoming: Song) -> Result<Option<TransitionPlan>, String> {
        Ok(transition_with(&Wasm, self.keep, &outgoing, &incoming).unwrap_or(None))
    }
}

kopuz_plugin_sdk::export_integration!(BeatMix);
