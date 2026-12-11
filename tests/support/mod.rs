// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! Reads a message script (bindings/wasm/schema/script.schema.json) for the
//! native side of the script test. Shared by the tests and the examples.

#![allow(dead_code)]

use serde_json::Value;
use std::path::Path;
use web_audio_kit::{Control, Engine, Limits, Message, TrackInput, test_material, to_pcm};

/// A script: a setup plus a list of messages.
pub struct Script {
    pub sample_rate: u32,
    pub frames: usize,
    pub limits: Limits,
    /// Deck block, interleaved stereo 16-bit samples, sample rate.
    pub tracks: Vec<(usize, Vec<i16>, f64)>,
    pub messages: Vec<Message>,
}

fn uint(v: &Value, what: &str) -> Result<u64, String> {
    v.as_u64()
        .ok_or_else(|| format!("{what} must be a whole number of at least 0"))
}

/// Parses a script's JSON text.
pub fn parse(text: &str) -> Result<Script, String> {
    let v: Value = serde_json::from_str(text).map_err(|e| e.to_string())?;
    let sample_rate = uint(&v["sampleRate"], "sampleRate")? as u32;
    let frames = uint(&v["frames"], "frames")? as usize;
    let mut limits = Limits::DEFAULT;
    if let Some(l) = v.get("limits").and_then(Value::as_object) {
        for (k, n) in l {
            let n = uint(n, k)? as usize;
            match k.as_str() {
                "decks" => limits.decks = n,
                "tones" => limits.tones = n,
                "gains" => limits.gains = n,
                "splits" => limits.splits = n,
                "crossfaders" => limits.crossfaders = n,
                "limiters" => limits.limiters = n,
                "filters" => limits.filters = n,
                "trackSamples" => limits.track_samples = n,
                _ => return Err(format!("unknown limit {k}")),
            }
        }
    }
    let mut tracks = Vec::new();
    for t in v["tracks"].as_array().into_iter().flatten() {
        let rate = uint(&t["sampleRate"], "a track's sampleRate")? as f64;
        let seconds = t["seconds"].as_f64().ok_or("a track needs seconds")?;
        if t["material"] != "test" {
            return Err("a track's material must be \"test\"".into());
        }
        let pcm = to_pcm(&test_material(rate, (rate * seconds) as usize));
        tracks.push((uint(&t["block"], "a track's block")? as usize, pcm, rate));
    }
    let mut messages = Vec::new();
    for (i, m) in v["messages"]
        .as_array()
        .ok_or("messages must be a list")?
        .iter()
        .enumerate()
    {
        let bad = |what: &str| format!("message {}: {what}", i + 1);
        let name = m["control"].as_str().ok_or_else(|| bad("no control"))?;
        messages.push(Message {
            frame: m
                .get("frame")
                .map_or(Ok(0), |f| uint(f, "frame"))
                .map_err(|e| bad(&e))?,
            block: uint(&m["block"], "block").map_err(|e| bad(&e))? as usize,
            control: Control::from_name(name)
                .ok_or_else(|| bad(&format!("unknown control {name}")))?,
            value: m["value"].as_f64().ok_or_else(|| bad("no value"))?,
        });
    }
    Ok(Script {
        sample_rate,
        frames,
        limits,
        tracks,
        messages,
    })
}

/// Reads and parses a script file.
pub fn load(path: impl AsRef<Path>) -> Result<Script, String> {
    let p = path.as_ref();
    parse(&std::fs::read_to_string(p).map_err(|e| format!("{}: {e}", p.display()))?)
}

/// A script in tests/scripts.
pub fn script(name: &str) -> Script {
    load(
        Path::new(env!("CARGO_MANIFEST_DIR"))
            .join("tests/scripts")
            .join(name),
    )
    .unwrap()
}

impl Script {
    /// The engine set up with this script's tracks and messages.
    pub fn engine(&self) -> Result<Engine, String> {
        let tracks: Vec<TrackInput> = self
            .tracks
            .iter()
            .map(|(block, pcm, rate)| TrackInput {
                block: *block,
                pcm,
                channels: 2,
                sample_rate: *rate,
            })
            .collect();
        Engine::with_script(self.sample_rate, self.limits, &tracks, &self.messages)
    }

    /// Renders the whole script in blocks whose sizes `sizes` gives, interleaved stereo.
    pub fn render(&self, mut sizes: impl FnMut() -> usize) -> Result<(Vec<f32>, Engine), String> {
        let mut e = self.engine()?;
        let mut out = Vec::with_capacity(2 * self.frames);
        while out.len() < 2 * self.frames {
            let n = sizes().clamp(1, 128).min(self.frames - out.len() / 2);
            e.render(n);
            for i in 0..n {
                out.extend([e.out[0][i], e.out[1][i]]);
            }
        }
        Ok((out, e))
    }
}

/// The largest jump between neighbouring samples of one channel of interleaved
/// stereo `x`, over frames `from..to`.
pub fn largest_jump(x: &[f32], from: usize, to: usize) -> f32 {
    let mut worst = 0.0f32;
    for f in from.max(1)..to.min(x.len() / 2) {
        for c in 0..2 {
            worst = worst.max((x[2 * f + c] - x[2 * (f - 1) + c]).abs());
        }
    }
    worst
}
