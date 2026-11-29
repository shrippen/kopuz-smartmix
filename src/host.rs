//! What the plugin needs from the host, behind a trait so the logic runs
//! natively against a fake. Outside wasm there is no host.

use std::cell::RefCell;

use kopuz_plugin_sdk::http::{Client, Error as HttpError, Pending};
use kopuz_plugin_sdk::info;
use kopuz_plugin_sdk::integration::Settings;

pub use crate::audiomuse::Mix;
use crate::audiomuse::{Failure, Method, Muse, Net, Reply, Request};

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
    fn excerpt(&self, key: &str, end: End, seconds: f32) -> Result<Clip, String>;
    fn stored(&self, key: &str) -> Result<Option<Vec<u8>>, String>;
    fn store(&self, key: &str, value: &[u8]) -> Result<(), String>;
    fn trim(&self, keep: u32) -> Result<(), String>;
    fn tempos(&self, keys: &[String]) -> Result<Vec<Option<f32>>, String>;

    /// AudioMuse-AI's plan for the pair; never waits.
    fn audiomuse_mix(&self, outgoing: &str, incoming: &str) -> Mix {
        let _ = (outgoing, incoming);
        Mix::Unavailable
    }

    /// The tempos AudioMuse-AI measured, where it has them.
    fn audiomuse_tempos(&self, keys: &[String]) -> Vec<Option<f32>> {
        vec![None; keys.len()]
    }
}

/// AudioMuse-AI's requests, through kopuz's background HTTP.
pub struct Http;

impl Net for Http {
    type Job = Pending;

    fn start(&self, request: &Request) -> Result<Pending, Failure> {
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

        // Outside wasm there is no host to take the request.
        if cfg!(not(target_arch = "wasm32")) {
            return Err(Failure::Unreachable);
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
    pub fn new(settings: &Settings) -> Wasm {
        let url = settings.get("url").unwrap_or_default();
        let token = settings.get("token").unwrap_or_default();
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

    fn muse_mix(&self, outgoing: &str, incoming: &str) -> Mix {
        let Some(muse) = &self.muse else {
            return Mix::Unavailable;
        };
        muse.borrow_mut().mix(outgoing, incoming)
    }

    fn muse_tempos(&self, keys: &[String]) -> Vec<Option<f32>> {
        let Some(muse) = &self.muse else {
            return vec![None; keys.len()];
        };
        muse.borrow().tempos(keys)
    }
}

#[cfg(target_arch = "wasm32")]
mod imports {
    pub use kopuz_plugin_sdk::integration::bindings::kopuz::plugin::{audio, library, storage};
}

#[cfg(target_arch = "wasm32")]
impl Host for Wasm {
    fn excerpt(&self, key: &str, end: End, seconds: f32) -> Result<Clip, String> {
        let end = match end {
            End::Head => imports::audio::End::Head,
            End::Tail => imports::audio::End::Tail,
        };
        let clip = imports::audio::excerpt(key, end, seconds)?;
        Ok(Clip {
            rate: clip.rate,
            samples: clip.samples,
            offset: clip.offset,
        })
    }

    fn stored(&self, key: &str) -> Result<Option<Vec<u8>>, String> {
        imports::storage::get(key)
    }

    fn store(&self, key: &str, value: &[u8]) -> Result<(), String> {
        imports::storage::put(key, value)
    }

    fn trim(&self, keep: u32) -> Result<(), String> {
        imports::storage::trim(keep)
    }

    fn tempos(&self, keys: &[String]) -> Result<Vec<Option<f32>>, String> {
        imports::library::tempos(keys)
    }

    fn audiomuse_mix(&self, outgoing: &str, incoming: &str) -> Mix {
        self.muse_mix(outgoing, incoming)
    }

    fn audiomuse_tempos(&self, keys: &[String]) -> Vec<Option<f32>> {
        self.muse_tempos(keys)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Host for Wasm {
    fn excerpt(&self, _: &str, _: End, _: f32) -> Result<Clip, String> {
        Err("there is no host outside wasm".into())
    }

    fn stored(&self, _: &str) -> Result<Option<Vec<u8>>, String> {
        Err("there is no host outside wasm".into())
    }

    fn store(&self, _: &str, _: &[u8]) -> Result<(), String> {
        Err("there is no host outside wasm".into())
    }

    fn trim(&self, _: u32) -> Result<(), String> {
        Err("there is no host outside wasm".into())
    }

    fn tempos(&self, _: &[String]) -> Result<Vec<Option<f32>>, String> {
        Err("there is no host outside wasm".into())
    }

    fn audiomuse_mix(&self, outgoing: &str, incoming: &str) -> Mix {
        self.muse_mix(outgoing, incoming)
    }

    fn audiomuse_tempos(&self, keys: &[String]) -> Vec<Option<f32>> {
        self.muse_tempos(keys)
    }
}
