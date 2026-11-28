//! Where in A's tail the mix starts and how many bars it lasts, from each
//! bar's loudness.
//!
//! ```text
//! A loudness  ████████████████▆▆▆▃▃▃▃▃▃▃▂▂     B loudness  ▃▃▃▃▃▃▃▃████████
//!                             ^ outro starts                        ^ intro ends
//!                             mix starts here                       mix ends here
//! ```
//! A section starts where the bars after it are `SECTION_DB` louder or
//! quieter than the bars before. With no section to follow, a track that
//! fades out or builds up gets a long mix, two that stay loud a short one.

use crate::record::EndBeats;
use crate::style::{Bars, Phrases, Style};

/// Bars averaged on each side of a possible section start.
const SIDE_BARS: usize = 4;
/// Loudness step between two sections.
const SECTION_DB: f32 = 4.;
/// How close to its loudest a track's edge must stay to count as full.
const FULL_DB: f32 = 1.5;
/// How far before A's last bars the mix may start, to meet its outro.
const LOOKBACK_BARS: usize = 16;
/// Mix lengths, shortest first.
const SHORT: usize = 4;
const MEDIUM: usize = 8;
const LONG: usize = 16;
const LENGTHS: [usize; 3] = [SHORT, MEDIUM, LONG];
/// Bars in a phrase; sections start on phrase lines.
const PHRASE_BARS: usize = 8;
/// How far off a phrase line a section start may be and still snap onto it.
const SNAP_BARS: usize = 1;

fn mean(values: &[f32]) -> f32 {
    values.iter().sum::<f32>() / values.len() as f32
}

/// How much louder bars `at..` are than the bars before; `None` without
/// `SIDE_BARS` on both sides.
fn step(loudness: &[f32], at: usize) -> Option<f32> {
    let before = loudness.get(at.checked_sub(SIDE_BARS)?..at)?;
    let after = loudness.get(at..at + SIDE_BARS)?;
    Some(mean(after) - mean(before))
}

/// Where sections start, with the step there: each bar whose step is at
/// least `SECTION_DB` and the largest among its neighbours, so one change of
/// section is one start and not the bars around it too.
fn sections(loudness: &[f32]) -> Vec<(usize, f32)> {
    let size = |at: Option<usize>| at.and_then(|at| step(loudness, at)).map_or(0., f32::abs);
    let found: Vec<(usize, f32)> = (0..loudness.len())
        .filter_map(|at| Some((at, step(loudness, at)?)))
        .filter(|&(at, change)| {
            let here = change.abs();
            here >= SECTION_DB && here >= size(at.checked_sub(1)) && here > size(Some(at + 1))
        })
        .collect();
    snapped(found)
}

/// `found` with each start a bar or so off a phrase line moved onto it.
/// The phrase lines run every `PHRASE_BARS` from the clearest start, as an
/// excerpt has no bar 1 of its own.
///
/// ```text
/// bar      0       8       16      24
/// lines    |       |       |       |
/// found            ^ clearest  ^17 -> 16
/// ```
fn snapped(found: Vec<(usize, f32)>) -> Vec<(usize, f32)> {
    let Some(&(anchor, _)) = found.iter().max_by(|x, y| x.1.abs().total_cmp(&y.1.abs())) else {
        return found;
    };
    let mut out: Vec<(usize, f32)> = Vec::with_capacity(found.len());
    for (at, change) in found {
        let past = (at + PHRASE_BARS - anchor % PHRASE_BARS) % PHRASE_BARS;
        let line = if past <= SNAP_BARS {
            at.saturating_sub(past)
        } else if PHRASE_BARS - past <= SNAP_BARS {
            at + PHRASE_BARS - past
        } else {
            at
        };
        if out.iter().all(|&(taken, _)| taken != line) {
            out.push((line, change));
        }
    }
    out
}

/// The loudest `SIDE_BARS` run in `loudness`.
fn peak(loudness: &[f32]) -> Option<f32> {
    loudness.windows(SIDE_BARS).map(mean).reduce(f32::max)
}

/// Bars of B's intro after `entry`, rounded down to a mix length, when it
/// builds into something louder within a long mix.
fn intro_bars(b: &EndBeats, entry: usize) -> Option<usize> {
    let (end, _) = sections(&b.loudness_db)
        .into_iter()
        .find(|&(at, change)| change > 0. && (entry + SHORT..=entry + LONG).contains(&at))?;
    LENGTHS.into_iter().rev().find(|&bars| bars <= end - entry)
}

/// Whether A's last bars are quieter than its loudest: an outro or fade.
fn fades(a: &EndBeats) -> bool {
    let (Some(top), Some(last)) = (
        peak(&a.loudness_db),
        a.loudness_db.last_chunk::<SIDE_BARS>(),
    ) else {
        return false;
    };
    mean(last) < top - SECTION_DB
}

/// How far B's bars from `entry` on start below its loudest.
fn headroom(b: &EndBeats, entry: usize) -> Option<f32> {
    let top = peak(&b.loudness_db)?;
    let first = b.loudness_db.get(entry..entry + SIDE_BARS)?;
    Some(top - mean(first))
}

/// Whether A plays at about its loudest to the end.
fn ends_full(a: &EndBeats) -> bool {
    let (Some(top), Some(last)) = (
        peak(&a.loudness_db),
        a.loudness_db.last_chunk::<SIDE_BARS>(),
    ) else {
        return false;
    };
    mean(last) >= top - FULL_DB
}

/// The length the two tracks call for.
fn natural(a: &EndBeats, b: &EndBeats, entry: usize, phrases: Phrases) -> usize {
    if phrases == Phrases::Follow
        && let Some(bars) = intro_bars(b, entry)
    {
        return bars;
    }
    let below = headroom(b, entry);
    let builds = below.is_some_and(|db| db >= SECTION_DB);
    if fades(a) || builds {
        return LONG;
    }
    let starts_full = below.is_some_and(|db| db <= FULL_DB);
    if ends_full(a) && starts_full {
        return SHORT;
    }
    MEDIUM
}

/// Mix lengths to try, the best first. `entry` is B's first bar in the mix.
pub fn lengths(a: &EndBeats, b: &EndBeats, entry: usize, style: &Style) -> Vec<usize> {
    let best = match style.bars {
        Bars::Fixed(bars) => return vec![bars],
        Bars::Auto => natural(a, b, entry, style.phrases),
    };
    let mut order = vec![best];
    order.extend(
        [MEDIUM, LONG, SHORT]
            .into_iter()
            .filter(|&bars| bars != best),
    );
    order
}

/// A's bars where a mix of `bars` may start, the best first: where its
/// outro starts, the deepest drop first, then its last bars.
pub fn starts(a: &EndBeats, bars: usize, phrases: Phrases) -> Vec<usize> {
    let Some(last) = a.downbeats.len().checked_sub(bars + 1) else {
        return vec![];
    };
    if phrases == Phrases::Ignore {
        return vec![last];
    }

    let window = last.saturating_sub(LOOKBACK_BARS)..last;
    let mut drops: Vec<(usize, f32)> = sections(&a.loudness_db)
        .into_iter()
        .filter(|&(at, change)| change < 0. && window.contains(&at))
        .collect();
    drops.sort_by(|x, y| x.1.total_cmp(&y.1));

    let mut order: Vec<usize> = drops.into_iter().map(|(at, _)| at).collect();
    order.push(last);
    order
}

#[cfg(test)]
mod tests {
    use super::*;

    const LOUD: f32 = -10.;
    const QUIET: f32 = -20.;

    /// A grid of one downbeat per second with these bar levels.
    fn grid(loudness: Vec<f32>) -> EndBeats {
        EndBeats {
            bpm: 120.,
            confidence: 1.,
            residual_ms: 5.,
            downbeat_confidence: 1.,
            key: None,
            downbeats: (0..=loudness.len()).map(|i| i as f64).collect(),
            loudness_db: loudness,
        }
    }

    fn levels(runs: &[(f32, usize)]) -> Vec<f32> {
        runs.iter().flat_map(|&(db, bars)| vec![db; bars]).collect()
    }

    fn auto() -> Style {
        Style::default()
    }

    #[test]
    fn the_mix_lasts_as_long_as_b_intro() {
        let a = grid(levels(&[(LOUD, 30)]));
        let b = grid(levels(&[(QUIET, 10), (LOUD, 20)]));
        // B's mix bars start at bar 2; it gets loud at bar 10, 8 bars on.
        assert_eq!(lengths(&a, &b, 2, &auto())[0], MEDIUM);

        let long_intro = grid(levels(&[(QUIET, 18), (LOUD, 12)]));
        assert_eq!(lengths(&a, &long_intro, 2, &auto())[0], LONG);
    }

    #[test]
    fn a_fade_out_gets_a_long_mix_and_two_full_tracks_a_short_one() {
        let steady_b = grid(levels(&[(LOUD, 30)]));
        let fading = grid(levels(&[(LOUD, 20), (QUIET, 10)]));
        let full = grid(levels(&[(LOUD, 30)]));
        assert_eq!(lengths(&fading, &steady_b, 2, &auto())[0], LONG);
        assert_eq!(lengths(&full, &steady_b, 2, &auto())[0], SHORT);
    }

    #[test]
    fn a_fixed_length_is_the_only_one() {
        let a = grid(levels(&[(LOUD, 30)]));
        let style = Style {
            bars: Bars::Fixed(LONG),
            ..auto()
        };
        assert_eq!(lengths(&a, &a, 2, &style), vec![LONG]);
    }

    #[test]
    fn every_length_is_tried_once() {
        let a = grid(levels(&[(LOUD, 30)]));
        let mut tried = lengths(&a, &a, 2, &auto());
        tried.sort_unstable();
        assert_eq!(tried, LENGTHS.to_vec());
    }

    #[test]
    fn the_mix_starts_where_a_outro_starts() {
        // 30 bars: loud until bar 20, quiet after; the mix of 4 fits at 25 at the latest.
        let a = grid(levels(&[(LOUD, 20), (QUIET, 10)]));
        assert_eq!(starts(&a, SHORT, Phrases::Follow), vec![20, 30 - SHORT]);
        assert_eq!(starts(&a, SHORT, Phrases::Ignore), vec![30 - SHORT]);
    }

    #[test]
    fn a_section_a_bar_off_the_phrase_grid_snaps_onto_it() {
        // Loud from bar 8, quieter from bar 17: eight bars after the rise is
        // bar 16, and the loudness step a bar late is that phrase's start.
        let a = grid(levels(&[(QUIET, 8), (LOUD, 9), (LOUD - 6., 13)]));
        assert_eq!(starts(&a, SHORT, Phrases::Follow), vec![16, 30 - SHORT]);
    }

    #[test]
    fn a_rise_is_no_place_to_start() {
        let a = grid(levels(&[(QUIET, 20), (LOUD, 10)]));
        assert_eq!(starts(&a, SHORT, Phrases::Follow), vec![30 - SHORT]);
    }

    #[test]
    fn a_quiet_bar_in_every_four_is_no_section() {
        // A break on every fourth bar, as Papa Was a Rollin' Stone's analysis measured.
        let measured = [-24., -10., -9., -10.];
        // Measured levels wobble a little, as real bars do.
        let pattern: Vec<f32> = (0..30)
            .map(|bar| measured[bar % 4] + 0.3 * (bar as f32 * 2.3).sin())
            .collect();
        let a = grid(pattern);
        assert_eq!(starts(&a, SHORT, Phrases::Follow), vec![30 - SHORT]);
    }

    #[test]
    fn too_short_a_tail_has_no_start() {
        let a = grid(levels(&[(LOUD, 3)]));
        assert!(starts(&a, SHORT, Phrases::Follow).is_empty());
    }
}
