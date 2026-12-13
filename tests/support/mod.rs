// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! Reads a message script (bindings/wasm/schema/script.schema.json) for the
//! native side of the script test. Shared by the tests and the examples.

#![allow(dead_code)]

use serde_json::Value;
use std::path::Path;
use web_audio_kit::{
    Control, Engine, LOOP_LAYERS, Limits, Message, OUTPUTS, SEG_SAMPLES, TrackInput, kit_sound,
    test_material, to_pcm,
};

/// A script: a setup plus a list of messages.
pub struct Script {
    pub sample_rate: u32,
    pub frames: usize,
    /// Channels of the output rendered and compared: 2 (the main output) or [`OUTPUTS`] (the headphones too).
    pub channels: usize,
    pub limits: Limits,
    /// Deck block, interleaved stereo 16-bit samples, sample rate.
    pub tracks: Vec<(usize, Vec<i16>, f64)>,
    /// Block, sound, built-in sound: loaded before the first block.
    pub sounds: Vec<(usize, usize, usize)>,
    /// Looper block, frames of room in each of its layers: made before the first block.
    pub rooms: Vec<(usize, usize)>,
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
    let channels = v.get("channels").map_or(Ok(2), |c| uint(c, "channels"))? as usize;
    if channels != 2 && channels != OUTPUTS {
        return Err(format!("channels must be 2 or {OUTPUTS}"));
    }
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
                "pads" => limits.pads = n,
                "drums" => limits.drums = n,
                "synths" => limits.synths = n,
                "fx" => limits.fx = n,
                "loopers" => limits.loopers = n,
                "loopSamples" => limits.loop_samples = n,
                "trackSamples" => limits.track_samples = n,
                "soundSamples" => limits.sound_samples = n,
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
    let mut sounds = Vec::new();
    for t in v["sounds"].as_array().into_iter().flatten() {
        sounds.push((
            uint(&t["block"], "a sound's block")? as usize,
            uint(&t["sound"], "a sound's number")? as usize,
            uint(&t["kit"], "a sound's kit number")? as usize,
        ));
    }
    let mut rooms = Vec::new();
    for t in v["rooms"].as_array().into_iter().flatten() {
        rooms.push((
            uint(&t["block"], "a room's block")? as usize,
            uint(&t["frames"], "a room's frames")? as usize,
        ));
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
        channels,
        limits,
        tracks,
        sounds,
        rooms,
        messages,
    })
}

/// Loads built-in sound `kit` into sound `sound` of block `block`, in chunks as the page sends them.
pub fn load_kit(e: &mut Engine, block: usize, sound: usize, kit: usize) -> Result<(), String> {
    let rate = e.sample_rate();
    let pcm = to_pcm(&kit_sound(kit, rate).ok_or(format!("no built-in sound {kit}"))?);
    let ok = e.load_sound(block, sound, pcm.len(), 1, f64::from(rate))
        && pcm.chunks(SEG_SAMPLES).all(|c| e.append(block, c));
    ok.then_some(()).ok_or(format!(
        "sound {kit} does not load into block {block}, sound {sound}"
    ))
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
        let mut e = Engine::with_script(self.sample_rate, self.limits, &tracks, &self.messages)?;
        for &(block, sound, kit) in &self.sounds {
            load_kit(&mut e, block, sound, kit)?;
        }
        for &(block, frames) in &self.rooms {
            if !(0..LOOP_LAYERS).all(|_| e.reserve_layer(block, frames)) {
                return Err(format!("no room of {frames} frames in looper {block}"));
            }
        }
        Ok(e)
    }

    /// Renders the whole script in blocks whose sizes `sizes` gives, its channels interleaved.
    pub fn render(&self, mut sizes: impl FnMut() -> usize) -> Result<(Vec<f32>, Engine), String> {
        let mut e = self.engine()?;
        let ch = self.channels;
        let mut out = Vec::with_capacity(ch * self.frames);
        while out.len() < ch * self.frames {
            let n = sizes().clamp(1, 128).min(self.frames - out.len() / ch);
            e.render(n);
            for i in 0..n {
                out.extend(e.out[..ch].iter().map(|c| c[i]));
            }
        }
        Ok((out, e))
    }

    /// Renders the whole script in blocks of 128, the master rows ([`Engine::master`]) interleaved:
    /// what the recording tap reads.
    pub fn render_master(&self) -> Result<(Vec<f32>, Engine), String> {
        let mut e = self.engine()?;
        let mut out = Vec::with_capacity(2 * self.frames);
        e.render_master_into(self.frames, &mut out);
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

/// The bound around an event at frame `f`, from the sound itself: its largest
/// step in the steady stretches before and after, plus 2 · its peak / the glide.
pub fn bound(out: &[f32], f: usize, glide: usize) -> (f32, f32) {
    let own = largest_jump(out, f.saturating_sub(3000), f.saturating_sub(100)).max(largest_jump(
        out,
        f + 3 * glide,
        f + 3 * glide + 3000,
    ));
    let peak = out[2 * f.saturating_sub(3000)..2 * (f + 3 * glide + 3000).min(out.len() / 2)]
        .iter()
        .fold(0.0f32, |m, v| m.max(v.abs()));
    (own, own + 2.0 * peak / glide as f32)
}

/// The largest jump from 64 frames before an event at frame `f` to 64 after its
/// glides, then the sound's own step and the bound (see [`bound`]).
pub fn around(out: &[f32], f: usize, glide: usize) -> (f32, f32, f32) {
    let (own, limit) = bound(out, f, glide);
    (largest_jump(out, f - 64, f + 2 * glide + 64), own, limit)
}
