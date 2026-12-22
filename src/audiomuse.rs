//! AudioMuse-AI's plan for a pair, fetched in the background.
//!
//! ```text
//! mix(a, b)  known?     ─▶ ready / unavailable
//!            same pair  ─▶ look at the running request ─▶ pending
//!            new pair   ─▶ drop the running one, start fade points
//!                          (and both songs' tempos) ─▶ pending
//! fade points ─▶ transition ─▶ plan
//! ```
//! A call of kopuz's lasts 7 s, the transition endpoint up to 90 s, so a
//! request is started once and collected by a later call. Only the pair
//! asked last is fetched. Song ids are the library's own track keys.

use std::fmt;
use std::time::Duration;

use kopuz_plugin_sdk::info;
use kopuz_plugin_sdk::integration::{Bands, DeckCurves, TransitionPlan};
use serde::Deserialize;

use bounded::Bounded;

/// The smart-fade request answers fast.
const FADE_TIMEOUT: Duration = Duration::from_secs(30);
/// The server downloads and analyses both songs before it answers.
const TRANSITION_TIMEOUT: Duration = Duration::from_secs(90);
const SCORE_TIMEOUT: Duration = Duration::from_secs(30);
const BAD_REQUEST: u16 = 400;
const UNAUTHORIZED: u16 = 401;
const FORBIDDEN: u16 = 403;
const NOT_FOUND: u16 = 404;
const UNAVAILABLE: u16 = 503;
/// Finished pairs kept, oldest out first.
const KEPT_PAIRS: usize = 16;
/// Tempos kept, oldest out first.
const KEPT_TEMPOS: usize = 256;
/// Keys kept, oldest out first.
const KEPT_KEYS: usize = 256;

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Method {
    Get,
    Post,
}

#[derive(Debug, Clone, PartialEq)]
pub struct Request {
    pub method: Method,
    pub url: String,
    pub query: Vec<(String, String)>,
    /// A JSON document.
    pub body: Option<String>,
    /// Sent as a bearer token; empty sends none.
    pub bearer: String,
    pub timeout: Duration,
}

pub struct Reply {
    pub status: u16,
    pub body: Vec<u8>,
}

/// Why no answer came. None says where the request went.
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum Failure {
    Unreachable,
    TimedOut,
    Refused,
}

/// Requests that run in the background. Dropping a job stops it.
pub trait Net {
    type Job;

    fn start(&self, request: &Request) -> Result<Self::Job, Failure>;

    /// The answer once it is in, or the job back while it runs.
    fn collect(&self, job: Self::Job) -> Result<Result<Reply, Failure>, Self::Job>;
}

/// Where AudioMuse-AI's plan for a pair stands.
// One value per call; a box would only add a step for every reader.
#[allow(clippy::large_enum_variant)]
#[derive(Debug, Clone, PartialEq)]
pub enum MuseAnswer {
    Ready(TransitionPlan),
    /// Asked; the server is still working.
    Pending,
    /// Not set up, a song it does not know, or no room for a mix.
    Unavailable,
}

/// A song's key as AudioMuse-AI names it, e.g. `F#` and `minor`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct NamedKey {
    pub tonic: String,
    pub scale: String,
}

/// Messages never carry the address or the token.
#[derive(Debug, PartialEq, Eq)]
pub enum Error {
    BadUrl,
    Unreachable,
    TimedOut,
    Refused,
    Rejected,
    Status(u16),
    Malformed,
    /// 404 or 503: the instance does not offer the call.
    NotOffered,
    /// 400: the two songs leave no room for a transition.
    NoRoom,
    /// A song has no fade point: AudioMuse-AI does not know it.
    Unknown,
}

impl fmt::Display for Error {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let text = match self {
            Error::BadUrl => "the address must start with http:// or https://",
            Error::Unreachable => "AudioMuse-AI did not answer",
            Error::TimedOut => "AudioMuse-AI took too long to answer",
            Error::Refused => "kopuz did not allow the request to AudioMuse-AI",
            Error::Rejected => "AudioMuse-AI did not accept the API token",
            Error::Status(status) => {
                return write!(f, "AudioMuse-AI answered with an error (HTTP {status})");
            }
            Error::Malformed => "AudioMuse-AI sent an answer this plugin cannot read",
            Error::NotOffered => "this AudioMuse-AI does not offer transitions",
            Error::NoRoom => "AudioMuse-AI found no room for a transition",
            Error::Unknown => "AudioMuse-AI does not know both songs",
        };
        f.write_str(text)
    }
}

type Pair = (String, String);

#[derive(Deserialize)]
struct RawScore {
    tempo: Option<f32>,
    key: Option<String>,
    scale: Option<String>,
}

#[derive(Deserialize)]
struct RawFade {
    item_id: String,
    fade_in_seconds: Option<f64>,
    fade_out_seconds: Option<f64>,
}

#[derive(Deserialize)]
struct FadeAnswer {
    results: Vec<RawFade>,
}

#[derive(Deserialize)]
struct RawBands {
    high_hz: f32,
    mid_hz: f32,
    mid_q: f32,
    bass_hz: f32,
}

#[derive(Deserialize)]
struct Curves {
    speed: Vec<f32>,
    volume: Vec<f32>,
    high_db: Vec<f32>,
    mid_db: Vec<f32>,
    bass_db: Vec<f32>,
}

#[derive(Deserialize)]
struct Outgoing {
    #[serde(flatten)]
    curves: Curves,
}

#[derive(Deserialize)]
struct Incoming {
    start: f64,
    #[serde(flatten)]
    curves: Curves,
    #[serde(default)]
    highpass_hz: Option<Vec<f32>>,
}

#[derive(Deserialize)]
struct RawTransition {
    start: f64,
    duration: f64,
    step: f64,
    filters: RawBands,
    from: Outgoing,
    to: Incoming,
}

impl Curves {
    fn deck(self, highpass_hz: Option<Vec<f32>>) -> DeckCurves {
        DeckCurves {
            volume: self.volume,
            speed: self.speed,
            high_db: self.high_db,
            mid_db: self.mid_db,
            bass_db: self.bass_db,
            highpass_hz,
        }
    }

    /// Every curve as long as the first; at least one sample.
    fn aligned(&self, highpass_hz: Option<&Vec<f32>>) -> bool {
        let mut lengths = vec![
            self.volume.len(),
            self.high_db.len(),
            self.mid_db.len(),
            self.bass_db.len(),
        ];
        lengths.extend(highpass_hz.map(Vec::len));
        !self.speed.is_empty() && lengths.iter().all(|length| *length == self.speed.len())
    }
}

fn read<'a, T: Deserialize<'a>>(body: &'a [u8]) -> Result<T, Error> {
    serde_json::from_slice(body).map_err(|_| Error::Malformed)
}

/// The plan in the plugin's terms. AudioMuse-AI's gains are left out, as
/// ReplayGain levels the songs.
fn parse_plan(body: &[u8]) -> Result<TransitionPlan, Error> {
    let raw: RawTransition = read(body)?;
    let highpass = raw.to.highpass_hz.as_ref();
    let aligned = raw.from.curves.aligned(None) && raw.to.curves.aligned(highpass);
    if !(raw.step > 0. && raw.step.is_finite() && aligned) {
        return Err(Error::Malformed);
    }

    Ok(TransitionPlan {
        start: raw.start,
        length: raw.duration,
        entry: raw.to.start,
        step: raw.step,
        bands: Bands {
            high_hz: raw.filters.high_hz,
            mid_hz: raw.filters.mid_hz,
            mid_q: raw.filters.mid_q,
            bass_hz: raw.filters.bass_hz,
        },
        outgoing: raw.from.curves.deck(None),
        incoming: raw.to.curves.deck(raw.to.highpass_hz),
    })
}

/// Where `from` may fade out and `to` in, in seconds.
fn fade_points(body: &[u8], pair: &Pair) -> Result<(f64, f64), Error> {
    let found: FadeAnswer = read(body)?;
    let find = |id: &str| found.results.iter().find(|row| row.item_id == id);
    let out = find(&pair.0).and_then(|row| row.fade_out_seconds);
    let enter = find(&pair.1).and_then(|row| row.fade_in_seconds);

    out.zip(enter).ok_or(Error::Unknown)
}

impl From<Failure> for Error {
    fn from(failure: Failure) -> Error {
        match failure {
            Failure::Unreachable => Error::Unreachable,
            Failure::TimedOut => Error::TimedOut,
            Failure::Refused => Error::Refused,
        }
    }
}

/// The body of a successful answer.
fn body_of(answer: Result<Reply, Failure>) -> Result<Vec<u8>, Error> {
    let reply = answer?;

    match reply.status {
        UNAUTHORIZED | FORBIDDEN => Err(Error::Rejected),
        NOT_FOUND | UNAVAILABLE => Err(Error::NotOffered),
        status if !(200..300).contains(&status) => Err(Error::Status(status)),
        _ => Ok(reply.body),
    }
}

/// What the running request is waiting for.
#[allow(clippy::large_enum_variant)] // one per call, like `MuseAnswer`
enum Stage<J> {
    Fades(J),
    Transition(J),
    /// The plan is in (none: there is none); waits for the tempos.
    Planned(Option<TransitionPlan>),
}

/// The requests for the pair asked last.
struct PairRequests<J> {
    pair: Pair,
    stage: Stage<J>,
    scores: Vec<(String, J)>,
}

pub struct Muse<N: Net> {
    net: N,
    base: String,
    token: String,
    requests: Option<PairRequests<N::Job>>,
    known: Bounded<Pair, Option<TransitionPlan>>,
    tempos: Bounded<String, f32>,
    keys: Bounded<String, NamedKey>,
}

impl<N: Net> Muse<N> {
    pub fn new(net: N, url: &str, token: &str) -> Result<Self, Error> {
        let url = url.trim();
        if !(url.starts_with("http://") || url.starts_with("https://")) {
            return Err(Error::BadUrl);
        }

        Ok(Muse {
            net,
            base: url.trim_end_matches('/').to_string(),
            token: token.trim().to_string(),
            requests: None,
            known: Bounded::new(KEPT_PAIRS),
            tempos: Bounded::new(KEPT_TEMPOS),
            keys: Bounded::new(KEPT_KEYS),
        })
    }

    fn request(
        &self,
        method: Method,
        path: &str,
        query: Vec<(String, String)>,
        body: Option<String>,
        timeout: Duration,
    ) -> Request {
        Request {
            method,
            url: format!("{}{path}", self.base),
            query,
            body,
            bearer: self.token.clone(),
            timeout,
        }
    }

    fn start(&self, request: &Request) -> Result<N::Job, Error> {
        Ok(self.net.start(request)?)
    }

    /// Fade points for the pair, and a tempo request for each song.
    fn begin(&self, pair: Pair) -> Result<PairRequests<N::Job>, Error> {
        let body = serde_json::json!({ "item_ids": [&pair.0, &pair.1], "keep_order": true });
        let fades = self.request(
            Method::Post,
            "/api/recording_search/smart_fade",
            Vec::new(),
            Some(body.to_string()),
            FADE_TIMEOUT,
        );
        let stage = Stage::Fades(self.start(&fades)?);

        // A tempo is a bonus: a song whose request fails goes without.
        let scores = [&pair.0, &pair.1]
            .into_iter()
            .filter_map(|id| {
                let query = vec![("id".to_string(), id.clone())];
                let request = self.request(
                    Method::Get,
                    "/external/get_score",
                    query,
                    None,
                    SCORE_TIMEOUT,
                );
                Some((id.clone(), self.start(&request).ok()?))
            })
            .collect();

        Ok(PairRequests {
            pair,
            stage,
            scores,
        })
    }

    fn start_transition(&self, pair: &Pair, body: &[u8]) -> Result<N::Job, Error> {
        let (out, enter) = fade_points(body, pair)?;
        let query = vec![
            ("from_id".to_string(), pair.0.clone()),
            ("to_id".to_string(), pair.1.clone()),
            ("out".to_string(), out.to_string()),
            ("in".to_string(), enter.to_string()),
        ];
        let request = self.request(
            Method::Get,
            "/api/recording_search/transition",
            query,
            None,
            TRANSITION_TIMEOUT,
        );

        self.start(&request)
    }

    /// Moves what has come in forward; the requests back while it runs.
    fn step(&mut self, requests: PairRequests<N::Job>) -> PairRequests<N::Job> {
        let PairRequests {
            pair,
            stage,
            scores,
        } = requests;
        let scores = self.collect_scores(scores);
        let stage = match stage {
            Stage::Fades(running) => self.after_fades(&pair, running),
            Stage::Transition(running) => self.after_transition(running),
            planned => planned,
        };

        PairRequests {
            pair,
            stage,
            scores,
        }
    }

    fn after_fades(&self, pair: &Pair, running: N::Job) -> Stage<N::Job> {
        let answer = match self.net.collect(running) {
            Err(running) => return Stage::Fades(running),
            Ok(answer) => answer,
        };

        let started = body_of(answer).and_then(|body| self.start_transition(pair, &body));
        match started {
            Ok(running) => Stage::Transition(running),
            Err(error) => {
                info!("smartmix: AudioMuse-AI has no plan for the next mix: {error}");
                Stage::Planned(None)
            }
        }
    }

    fn after_transition(&self, running: N::Job) -> Stage<N::Job> {
        let answer = match self.net.collect(running) {
            Err(running) => return Stage::Transition(running),
            Ok(answer) => answer,
        };

        let plan = match body_of(answer) {
            Err(Error::Status(BAD_REQUEST)) => Err(Error::NoRoom),
            body => body.and_then(|body| parse_plan(&body)),
        };
        match plan {
            Ok(plan) => Stage::Planned(Some(plan)),
            Err(error) => {
                info!("smartmix: AudioMuse-AI has no plan for the next mix: {error}");
                Stage::Planned(None)
            }
        }
    }

    /// Takes in the tempos and keys that have arrived; the requests still running.
    fn collect_scores(&mut self, scores: Vec<(String, N::Job)>) -> Vec<(String, N::Job)> {
        let mut running = Vec::new();
        for (id, job) in scores {
            let answer = match self.net.collect(job) {
                Err(job) => {
                    running.push((id, job));
                    continue;
                }
                Ok(answer) => answer,
            };

            let Some(score) = body_of(answer)
                .ok()
                .and_then(|body| read::<RawScore>(&body).ok())
            else {
                continue;
            };

            if let Some((tonic, scale)) = score.key.zip(score.scale) {
                self.keys.insert(id.clone(), NamedKey { tonic, scale });
            }
            if let Some(tempo) = score.tempo.filter(|tempo| *tempo > 0.) {
                self.remember_tempo(id, tempo);
            }
        }
        running
    }

    fn remember_tempo(&mut self, id: String, tempo: f32) {
        self.tempos.insert(id, tempo);
    }

    fn finish(&mut self, pair: Pair, plan: Option<TransitionPlan>) -> MuseAnswer {
        self.known.insert(pair, plan.clone());

        plan.map_or(MuseAnswer::Unavailable, MuseAnswer::Ready)
    }

    /// Where the plan for `from` into `to` stands. Never waits: the first
    /// call for a pair asks the server, dropping the pair still running.
    pub fn mix(&mut self, from: &str, to: &str) -> MuseAnswer {
        let pair = (from.to_string(), to.to_string());
        if let Some(plan) = self.known.get(&pair) {
            return plan
                .clone()
                .map_or(MuseAnswer::Unavailable, MuseAnswer::Ready);
        }

        let mut requests = match self.requests.take() {
            Some(requests) if requests.pair == pair => requests,
            _ => match self.begin(pair.clone()) {
                Ok(requests) => requests,
                Err(error) => {
                    info!("smartmix: could not ask AudioMuse-AI: {error}");
                    return MuseAnswer::Unavailable;
                }
            },
        };

        requests = self.step(requests);
        match requests.stage {
            Stage::Planned(plan) if requests.scores.is_empty() => self.finish(pair, plan),
            _ => {
                self.requests = Some(requests);
                MuseAnswer::Pending
            }
        }
    }

    /// The tempos AudioMuse-AI measured, where it has them.
    pub fn tempos(&self, tracks: &[String]) -> Vec<Option<f32>> {
        tracks
            .iter()
            .map(|track| self.tempos.get(track).copied())
            .collect()
    }

    /// The key AudioMuse-AI measured, where it has one.
    pub fn key(&self, track: &str) -> Option<NamedKey> {
        self.keys.get(&track.to_string()).cloned()
    }
}

mod bounded;
#[cfg(test)]
mod tests;
