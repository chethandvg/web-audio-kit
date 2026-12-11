// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
// Generated from src/table.rs by `cargo run --example describe -- --write`. Do not edit.

/**
 * @typedef {object} KindSpec
 * @property {number} id The number the engine uses.
 * @property {boolean} source A source makes sound and has no inputs.
 * @property {boolean} offIsDry Switched off, the block passes its dry input (otherwise it is silent).
 * @property {boolean} sums The block hears the sum of its two inputs (all kinds with inputs but the crossfader).
 * @property {string} doc One line about the kind.
 */

/**
 * @typedef {object} ControlSpec
 * @property {number} id The number in a message.
 * @property {number} min The smallest value accepted.
 * @property {number} max The largest value accepted.
 * @property {number} default The value a block starts with when it is added.
 * @property {boolean} whole Only whole numbers are accepted.
 * @property {readonly string[]} kinds The kinds of block that have this control.
 * @property {string} doc One line about the control.
 */

/** The kinds of block, by name. Blocks are laid out in this order after block 0. @type {Readonly<Record<string, KindSpec>>} */
export const KINDS = Object.freeze({
  output: Object.freeze({ id: 0, source: false, offIsDry: false, sums: true, doc: "The engine output: input a plus input b. Always block 0." }),
  deck: Object.freeze({ id: 1, source: true, offIsDry: false, sums: false, doc: "Plays a held 16-bit track at a rate, forwards or backwards (mixing-core Player and Playhead)." }),
  tone: Object.freeze({ id: 2, source: true, offIsDry: false, sums: false, doc: "A sine tone." }),
  gain: Object.freeze({ id: 3, source: false, offIsDry: true, sums: true, doc: "A gain that glides to each new value." }),
  split: Object.freeze({ id: 4, source: false, offIsDry: true, sums: true, doc: "The three-band split with a gain and a kill per band (mixing-core ThreeBandEq)." }),
  crossfader: Object.freeze({ id: 5, source: false, offIsDry: true, sums: false, doc: "Fades between input a and input b, smooth or sharp (mixing-core Crossfader)." }),
  limiter: Object.freeze({ id: 6, source: false, offIsDry: true, sums: true, doc: "A brickwall limiter with look-ahead (mixing-core Limiter)." }),
  filter: Object.freeze({ id: 7, source: false, offIsDry: true, sums: true, doc: "One control from low-pass through neutral (the sound unchanged) to high-pass, and Edge (mixing-core DjFilter)." }),
});

/** The controls, by name. @type {Readonly<Record<string, ControlSpec>>} */
export const CONTROLS = Object.freeze({
  present: Object.freeze({ id: 0, min: 0, max: 1, default: 0, whole: true, kinds: Object.freeze(["deck", "tone", "gain", "split", "crossfader", "limiter", "filter"]), doc: "1 adds the block, which fades in; 0 removes it, only once it is off and no block reads it." }),
  on: Object.freeze({ id: 1, min: 0, max: 1, default: 1, whole: true, kinds: Object.freeze(["output", "deck", "tone", "gain", "split", "crossfader", "limiter", "filter"]), doc: "1 on, 0 off, with a 5 ms glide. Off, an effect passes its dry input and a source is silent and stands still." }),
  in_a: Object.freeze({ id: 2, min: -1, max: 63, default: -1, whole: true, kinds: Object.freeze(["output", "gain", "split", "crossfader", "limiter", "filter"]), doc: "The block feeding input a, or -1 for none." }),
  in_b: Object.freeze({ id: 3, min: -1, max: 63, default: -1, whole: true, kinds: Object.freeze(["output", "gain", "split", "crossfader", "limiter", "filter"]), doc: "The block feeding input b, or -1 for none." }),
  level: Object.freeze({ id: 4, min: 0, max: 1, default: 0.5, whole: false, kinds: Object.freeze(["tone"]), doc: "Tone level, linear; glides." }),
  freq: Object.freeze({ id: 5, min: 1, max: 20000, default: 440, whole: false, kinds: Object.freeze(["tone"]), doc: "Tone frequency in Hz." }),
  play: Object.freeze({ id: 6, min: 0, max: 1, default: 0, whole: true, kinds: Object.freeze(["deck"]), doc: "1 plays, 0 pauses; both glide over 5 ms." }),
  rate: Object.freeze({ id: 7, min: -4, max: 4, default: 1, whole: false, kinds: Object.freeze(["deck"]), doc: "Playback rate: 1 normal, 1.08 eight per cent faster, negative backwards." }),
  seek: Object.freeze({ id: 8, min: 0, max: 281474976710656, default: 0, whole: false, kinds: Object.freeze(["deck"]), doc: "Jump to this position in track frames; a playing deck fades out, jumps and fades in." }),
  interp: Object.freeze({ id: 9, min: 0, max: 1, default: 1, whole: true, kinds: Object.freeze(["deck"]), doc: "0 linear, 1 cubic (Catmull-Rom) interpolation." }),
  gain: Object.freeze({ id: 10, min: 0, max: 4, default: 1, whole: false, kinds: Object.freeze(["gain"]), doc: "Gain, linear (4 is +12 dB); glides." }),
  low: Object.freeze({ id: 11, min: 0, max: 4, default: 1, whole: false, kinds: Object.freeze(["split"]), doc: "Low band gain, linear; glides." }),
  mid: Object.freeze({ id: 12, min: 0, max: 4, default: 1, whole: false, kinds: Object.freeze(["split"]), doc: "Mid band gain, linear; glides." }),
  high: Object.freeze({ id: 13, min: 0, max: 4, default: 1, whole: false, kinds: Object.freeze(["split"]), doc: "High band gain, linear; glides." }),
  kill_low: Object.freeze({ id: 14, min: 0, max: 1, default: 0, whole: true, kinds: Object.freeze(["split"]), doc: "1 removes the low band; glides." }),
  kill_mid: Object.freeze({ id: 15, min: 0, max: 1, default: 0, whole: true, kinds: Object.freeze(["split"]), doc: "1 removes the mid band; glides." }),
  kill_high: Object.freeze({ id: 16, min: 0, max: 1, default: 0, whole: true, kinds: Object.freeze(["split"]), doc: "1 removes the high band; glides." }),
  x: Object.freeze({ id: 17, min: 0, max: 1, default: 0.5, whole: false, kinds: Object.freeze(["crossfader"]), doc: "Fader position: 0 only input a, 1 only input b; glides." }),
  curve: Object.freeze({ id: 18, min: 0, max: 1, default: 0, whole: true, kinds: Object.freeze(["crossfader"]), doc: "0 smooth (constant power), 1 sharp (cut)." }),
  start: Object.freeze({ id: 19, min: 0, max: 3, default: 3, whole: true, kinds: Object.freeze(["gain", "split", "crossfader", "limiter", "filter"]), doc: "Only in the frame the block is added: what it fades in from, so that its readers hear no jump: 3 input a plus input b (its dry input), 1 input a, 2 input b, 0 silence. The inputs left out join over 5 ms once it has faded in or is switched." }),
  filter: Object.freeze({ id: 20, min: -1, max: 1, default: 0, whole: false, kinds: Object.freeze(["filter"]), doc: "Below 0 a low-pass, down to 20 Hz at -1; above 0 a high-pass, up to 20 kHz (at most 0.45 of the sample rate) at 1; even in pitch. At 0 the sound passes unchanged. Glides." }),
  edge: Object.freeze({ id: 21, min: 0, max: 1, default: 0, whole: false, kinds: Object.freeze(["filter"]), doc: "Resonance at the cutoff: 0 none (Q 0.71), 1 the most (Q 4). Glides." }),
  shift: Object.freeze({ id: 22, min: -281474976710656, max: 281474976710656, default: 0, whole: false, kinds: Object.freeze(["deck"]), doc: "Move the place by this many track frames (negative: back), counted from where it is at the jump, so the move does not depend on when the message lands; a playing deck fades out, jumps and fades in. The place stops at the start of the track." }),
});

/** Frames per render quantum. */
export const BLOCK = 128;
/** The most blocks one engine holds. */
export const MAX_BLOCKS = 64;
/** 16-bit samples in one loading chunk: one 64 KB piece of track memory. */
export const CHUNK_SAMPLES = 32768;
/** Numbers per block in a reading: the low, mid and high level, the play position (decks), the peak (the largest absolute sample), the RMS level of the whole output, then the RMS level of its left and of its right channel. */
export const READING_STRIDE = 8;
/** The glide time of every switch and control, in seconds (mixing-core's RAMP_SECONDS). */
export const GLIDE_SECONDS = 0.005;
/** The engine's limits for a script that gives none (scripts and tests). A page takes its limits from the device settings table (device.js), never from here. @type {Readonly<Record<string, number>>} */
export const DEFAULT_LIMITS = Object.freeze({ decks: 4, tones: 2, gains: 8, splits: 4, crossfaders: 2, limiters: 2, filters: 4, trackSamples: 57600000 });
