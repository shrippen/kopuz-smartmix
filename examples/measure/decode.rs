//! Audio from a file, the way kopuz hands it to a plugin: channels averaged,
//! blocks of samples averaged down to about 11 kHz, one end of the track kept.
//! Follows kopuz's `daemon/core/src/plugin_excerpt.rs`; Opus is not decoded.

use std::collections::VecDeque;
use std::fs::File;
use std::ops::RangeInclusive;
use std::path::Path;

use symphonia::core::codecs::audio::AudioDecoderOptions;
use symphonia::core::errors::Error as DecodeFailure;
use symphonia::core::formats::probe::Hint;
use symphonia::core::formats::{FormatOptions, FormatReader, TrackType};
use symphonia::core::io::MediaSourceStream;
use symphonia::core::meta::{MetadataOptions, MetadataRevision, StandardTag, Tag};

use crate::host::{Clip, End};

/// Samples per second an excerpt comes close to.
const TARGET_RATE: f64 = 11_025.;
/// Tempos kopuz takes from a tag.
const BPM_RANGE: RangeInclusive<f32> = 30.0..=300.0;
const BPM_KEYS: [&str; 2] = ["BPM", "TBPM"];

fn open(path: &Path) -> Result<Box<dyn FormatReader>, String> {
    let file = File::open(path).map_err(|error| format!("cannot open: {error}"))?;
    let stream = MediaSourceStream::new(Box::new(file), Default::default());
    let mut hint = Hint::new();
    if let Some(ending) = path.extension().and_then(|ending| ending.to_str()) {
        hint.with_extension(ending);
    }

    symphonia::default::get_probe()
        .probe(
            &hint,
            stream,
            FormatOptions::default(),
            MetadataOptions::default(),
        )
        .map_err(undecodable)
}

fn undecodable(error: DecodeFailure) -> String {
    format!("cannot be decoded: {error}")
}

/// `seconds` of mono audio at `end` of the file.
pub fn excerpt(path: &Path, end: End, seconds: f32) -> Result<Clip, String> {
    let mut format = open(path)?;
    let no_audio = || "the file holds no audio".to_string();
    let track = format.first_track(TrackType::Audio).ok_or_else(no_audio)?;
    let track_id = track.id;
    let params = track
        .codec_params
        .as_ref()
        .and_then(|params| params.audio())
        .ok_or_else(no_audio)?;
    let mut decoder = symphonia::default::get_codecs()
        .make_audio_decoder(params, &AudioDecoderOptions::default())
        .map_err(undecodable)?;

    let mut window: Option<Window> = None;
    let mut interleaved: Vec<f32> = Vec::new();
    while let Ok(Some(packet)) = format.next_packet() {
        if packet.track_id != track_id {
            continue;
        }
        let decoded = match decoder.decode(&packet) {
            Ok(decoded) => decoded,
            Err(DecodeFailure::DecodeError(_)) => continue,
            Err(_) => break,
        };
        let window = window.get_or_insert_with(|| Window::new(decoded.spec().rate(), end, seconds));

        let channels = decoded.num_planes().max(1);
        interleaved.clear();
        decoded.copy_to_vec_interleaved(&mut interleaved);
        for frame in interleaved.chunks_exact(channels) {
            window.push(frame.iter().sum::<f32>() / channels as f32);
        }
    }
    window.and_then(Window::finish).ok_or_else(no_audio)
}

/// The tempo the file's tag states.
pub fn tagged_bpm(path: &Path) -> Option<f32> {
    let mut format = open(path).ok()?;
    let mut log = format.metadata();
    loop {
        if let Some(bpm) = log.current().and_then(bpm_in) {
            return Some(bpm);
        }
        log.pop()?;
    }
}

fn bpm_in(revision: &MetadataRevision) -> Option<f32> {
    let of_tracks = revision
        .per_track
        .iter()
        .flat_map(|track| &track.metadata.tags);
    revision
        .media
        .tags
        .iter()
        .chain(of_tracks)
        .filter(|tag| is_bpm(tag))
        .filter_map(|tag| tag.raw.value.to_string().trim().parse::<f32>().ok())
        .find(|bpm| BPM_RANGE.contains(bpm))
}

fn is_bpm(tag: &Tag) -> bool {
    matches!(tag.std, Some(StandardTag::Bpm(_)))
        || BPM_KEYS
            .iter()
            .any(|key| tag.raw.key.eq_ignore_ascii_case(key))
}

/// The samples wanted of one end, kept as the file streams in.
struct Window {
    end: End,
    /// Input samples averaged into one output sample.
    factor: usize,
    input_rate: u32,
    rate: u32,
    sum: f32,
    in_block: usize,
    /// Output samples wanted at most.
    keep: usize,
    /// Output samples produced so far.
    produced: u64,
    kept: VecDeque<f32>,
}

impl Window {
    fn new(input_rate: u32, end: End, seconds: f32) -> Self {
        let factor = ((f64::from(input_rate) / TARGET_RATE).round() as usize).max(1);
        let rate = (input_rate as usize / factor) as u32;
        Self {
            end,
            factor,
            input_rate,
            rate,
            sum: 0.,
            in_block: 0,
            keep: (f64::from(seconds) * f64::from(rate)) as usize,
            produced: 0,
            kept: VecDeque::new(),
        }
    }

    fn push(&mut self, sample: f32) {
        self.sum += sample;
        self.in_block += 1;
        if self.in_block < self.factor {
            return;
        }

        let mean = (self.sum / self.factor as f32).clamp(-1., 1.);
        self.sum = 0.;
        self.in_block = 0;
        self.produced += 1;
        if self.kept.len() >= self.keep {
            // The head is complete once full; the tail moves on.
            if self.end == End::Head {
                return;
            }
            self.kept.pop_front();
        }
        self.kept.push_back(mean);
    }

    fn finish(self) -> Option<Clip> {
        if self.kept.is_empty() {
            return None;
        }

        let first = match self.end {
            End::Head => 0,
            End::Tail => self.produced - self.kept.len() as u64,
        };
        Some(Clip {
            rate: self.rate,
            offset: first as f64 * self.factor as f64 / f64::from(self.input_rate),
            samples: self.kept.into(),
        })
    }
}
