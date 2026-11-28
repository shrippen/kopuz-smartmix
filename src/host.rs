//! What the plugin needs from the host, behind a trait so the logic runs
//! natively against a fake. Outside wasm there is no host.

pub use kopuz_plugin_sdk::integration::audiomuse::Mix;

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

/// The host the plugin runs under.
pub struct Wasm;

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
        kopuz_plugin_sdk::integration::audiomuse::transition(outgoing, incoming)
    }

    fn audiomuse_tempos(&self, keys: &[String]) -> Vec<Option<f32>> {
        kopuz_plugin_sdk::integration::audiomuse::tempos(keys)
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
}
