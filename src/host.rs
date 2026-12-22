//! What the plugin needs from the host, behind a trait so the logic runs
//! natively against a fake. Outside wasm there is no host.

use std::cell::RefCell;

use kopuz_plugin_sdk::http::{Client, Error as HttpError, Pending};
use kopuz_plugin_sdk::info;

use crate::audiomuse::{Failure, Method, Muse, Net, Reply, Request};
pub use crate::audiomuse::{MuseAnswer, NamedKey};

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum End {
    Head,
    Tail,
}

impl End {
    pub fn name(self) -> &'static str {
        match self {
            End::Head => "head",
            End::Tail => "tail",
        }
    }
}

/// Mono samples from one end of a track.
pub struct Clip {
    pub rate: u32,
    pub samples: Vec<f32>,
    /// Seconds into the track of the first sample.
    pub offset: f64,
}

pub trait Host {
    fn excerpt(&self, track: &str, end: End, seconds: f32) -> Result<Clip, String>;
    fn stored(&self, key: &str) -> Result<Option<Vec<u8>>, String>;
    fn store(&self, key: &str, value: &[u8]) -> Result<(), String>;
    fn trim(&self, keep: u32) -> Result<(), String>;
    fn tempos(&self, tracks: &[String]) -> Result<Vec<Option<f32>>, String>;

    /// AudioMuse-AI's plan for the pair; never waits.
    fn audiomuse_mix(&self, outgoing: &str, incoming: &str) -> MuseAnswer {
        let _ = (outgoing, incoming);
        MuseAnswer::Unavailable
    }

    /// The tempos AudioMuse-AI measured, where it has them.
    fn audiomuse_tempos(&self, tracks: &[String]) -> Vec<Option<f32>> {
        vec![None; tracks.len()]
    }

    /// The key AudioMuse-AI measured, where it has one.
    fn audiomuse_key(&self, _track: &str) -> Option<NamedKey> {
        None
    }
}

/// AudioMuse-AI's requests, through kopuz's background HTTP.
pub struct Http;

impl Net for Http {
    type Job = Pending;

    fn start(&self, request: &Request) -> Result<Pending, Failure> {
        // Outside wasm there is no host to take the request.
        if cfg!(not(target_arch = "wasm32")) {
            return Err(Failure::Unreachable);
        }

        let method = match request.method {
            Method::Get => "GET",
            Method::Post => "POST",
        };
        let mut call = Client::new()
            .request(method, &request.url)
            .query(&request.query)
            .timeout(request.timeout);
        if !request.bearer.is_empty() {
            call = call.bearer_auth(&request.bearer);
        }
        if let Some(body) = &request.body {
            call = call
                .body(body.as_bytes())
                .header("Content-Type", "application/json");
        }
        call.start().map_err(failure)
    }

    fn collect(&self, job: Pending) -> Result<Result<Reply, Failure>, Pending> {
        let answer = job.collect()?;
        Ok(answer.map_err(failure).map(|response| Reply {
            status: response.status(),
            body: response.into_bytes(),
        }))
    }
}

fn failure(error: HttpError) -> Failure {
    match error {
        HttpError::Denied(_) | HttpError::Request(_) => Failure::Refused,
        HttpError::Timeout => Failure::TimedOut,
        _ => Failure::Unreachable,
    }
}

/// The host the plugin runs under. It holds AudioMuse-AI's running
/// requests, which kopuz keeps for as long as the plugin's instance lives.
pub struct Wasm {
    muse: Option<RefCell<Muse<Http>>>,
}

impl Wasm {
    /// Without an address, or with one that is not http(s), AudioMuse-AI
    /// has no plan for any pair.
    pub fn new(url: &str, token: &str) -> Wasm {
        if url.is_empty() {
            return Wasm { muse: None };
        }

        let muse = Muse::new(Http, url, token)
            .inspect_err(|error| info!("smartmix: not asking AudioMuse-AI: {error}"))
            .ok();
        Wasm {
            muse: muse.map(RefCell::new),
        }
    }
}

/// The host's own calls. Outside wasm there is no host: each one fails.
#[cfg(target_arch = "wasm32")]
mod imports {
    use super::{Clip, End};
    use kopuz_plugin_sdk::integration::bindings::kopuz::plugin::{audio, library, storage};

    pub fn excerpt(track: &str, end: End, seconds: f32) -> Result<Clip, String> {
        let end = match end {
            End::Head => audio::End::Head,
            End::Tail => audio::End::Tail,
        };
        let clip = audio::excerpt(track, end, seconds)?;
        Ok(Clip {
            rate: clip.rate,
            samples: clip.samples,
            offset: clip.offset,
        })
    }

    pub fn get(key: &str) -> Result<Option<Vec<u8>>, String> {
        storage::get(key)
    }

    pub fn put(key: &str, value: &[u8]) -> Result<(), String> {
        storage::put(key, value)
    }

    pub fn trim(keep: u32) -> Result<(), String> {
        storage::trim(keep)
    }

    pub fn tempos(tracks: &[String]) -> Result<Vec<Option<f32>>, String> {
        library::tempos(tracks)
    }
}

#[cfg(not(target_arch = "wasm32"))]
mod imports {
    use super::{Clip, End};

    const NO_HOST: &str = "there is no host outside wasm";

    pub fn excerpt(_: &str, _: End, _: f32) -> Result<Clip, String> {
        Err(NO_HOST.into())
    }

    pub fn get(_: &str) -> Result<Option<Vec<u8>>, String> {
        Err(NO_HOST.into())
    }

    pub fn put(_: &str, _: &[u8]) -> Result<(), String> {
        Err(NO_HOST.into())
    }

    pub fn trim(_: u32) -> Result<(), String> {
        Err(NO_HOST.into())
    }

    pub fn tempos(_: &[String]) -> Result<Vec<Option<f32>>, String> {
        Err(NO_HOST.into())
    }
}

impl Host for Wasm {
    fn excerpt(&self, track: &str, end: End, seconds: f32) -> Result<Clip, String> {
        imports::excerpt(track, end, seconds)
    }

    fn stored(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        imports::get(key)
    }

    fn store(&self, key: &str, value: &[u8]) -> Result<(), String> {
        imports::put(key, value)
    }

    fn trim(&self, keep: u32) -> Result<(), String> {
        imports::trim(keep)
    }

    fn tempos(&self, tracks: &[String]) -> Result<Vec<Option<f32>>, String> {
        imports::tempos(tracks)
    }

    fn audiomuse_mix(&self, outgoing: &str, incoming: &str) -> MuseAnswer {
        let Some(muse) = &self.muse else {
            return MuseAnswer::Unavailable;
        };
        muse.borrow_mut().mix(outgoing, incoming)
    }

    fn audiomuse_tempos(&self, tracks: &[String]) -> Vec<Option<f32>> {
        let Some(muse) = &self.muse else {
            return vec![None; tracks.len()];
        };
        muse.borrow().tempos(tracks)
    }

    fn audiomuse_key(&self, track: &str) -> Option<NamedKey> {
        self.muse.as_ref()?.borrow().key(track)
    }
}
