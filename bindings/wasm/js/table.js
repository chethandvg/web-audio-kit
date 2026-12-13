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
  pads: Object.freeze({ id: 8, source: true, offIsDry: false, sums: false, doc: "Sampler pads: 32 one-shot sounds at the engine's rate; a hit starts at once, or on the first frame of the desk's next snapped beat." }),
  drums: Object.freeze({ id: 9, source: true, offIsDry: false, sums: false, doc: "The drum machine: 16 steps by 4 rows of one-shot sounds, each step on its frame of the desk's clock, every second one late by the swing." }),
  synth: Object.freeze({ id: 10, source: true, offIsDry: false, sums: false, doc: "The synth: 8 notes at once from band-limited wave tables (no harmonic above the Nyquist limit), a linear envelope (signal-core's adsr law) and a low-pass (mixing-core DjFilter)." }),
  fx: Object.freeze({ id: 11, source: false, offIsDry: true, sums: true, doc: "The effects unit: echo, reverb or flanger, its time in beats of the desk's tempo (the output's tempo), an amount and engage; out and at rest it passes its input (mixing-core FxUnit)." }),
  looper: Object.freeze({ id: 12, source: false, offIsDry: false, sums: true, doc: "The looper: records input a plus input b for 1, 2, 4 or 8 bars of the desk's clock, from its next bar, in up to 4 layers (an overdub records one whole turn), with undo and clear. It plays only its layers, each turn starting on the frame of its bar as the clock stood on the take's first frame (it keeps that tempo); the last 5 ms of every turn crossfade into the sound recorded just before the loop's start, so the next turn begins on its first recorded frame exactly: no gap and no click. Off it is silent." }),
});

/** The controls, by name. @type {Readonly<Record<string, ControlSpec>>} */
export const CONTROLS = Object.freeze({
  present: Object.freeze({ id: 0, min: 0, max: 1, default: 0, whole: true, kinds: Object.freeze(["deck", "tone", "gain", "split", "crossfader", "limiter", "filter", "pads", "drums", "synth", "fx", "looper"]), doc: "1 adds the block, which fades in; 0 removes it, only once it is off and no block reads it." }),
  on: Object.freeze({ id: 1, min: 0, max: 1, default: 1, whole: true, kinds: Object.freeze(["output", "deck", "tone", "gain", "split", "crossfader", "limiter", "filter", "pads", "drums", "synth", "fx", "looper"]), doc: "1 on, 0 off, with a 5 ms glide. Off, an effect passes its dry input, a source is silent and stands still, and a looper is silent (its loop keeps its place, and a take there is cancelled)." }),
  in_a: Object.freeze({ id: 2, min: -1, max: 63, default: -1, whole: true, kinds: Object.freeze(["output", "gain", "split", "crossfader", "limiter", "filter", "fx", "looper"]), doc: "The block feeding input a, or -1 for none." }),
  in_b: Object.freeze({ id: 3, min: -1, max: 63, default: -1, whole: true, kinds: Object.freeze(["output", "gain", "split", "crossfader", "limiter", "filter", "fx", "looper"]), doc: "The block feeding input b, or -1 for none." }),
  level: Object.freeze({ id: 4, min: 0, max: 1, default: 0.5, whole: false, kinds: Object.freeze(["tone", "pads", "drums", "synth", "looper"]), doc: "The level of a tone, pads, drum machine, synth or looper, linear; glides." }),
  freq: Object.freeze({ id: 5, min: 1, max: 20000, default: 440, whole: false, kinds: Object.freeze(["tone"]), doc: "Tone frequency in Hz." }),
  play: Object.freeze({ id: 6, min: 0, max: 1, default: 0, whole: true, kinds: Object.freeze(["deck", "looper"]), doc: "A deck: 1 plays, 0 pauses; both glide over 5 ms. A looper: 1 its layers are heard, 0 not, with a 5 ms glide; its turns run on either way, so it stays on its bars." }),
  rate: Object.freeze({ id: 7, min: -4, max: 4, default: 1, whole: false, kinds: Object.freeze(["deck"]), doc: "Playback rate: 1 normal, 1.08 eight per cent faster, negative backwards." }),
  seek: Object.freeze({ id: 8, min: 0, max: 281474976710656, default: 0, whole: false, kinds: Object.freeze(["deck"]), doc: "Jump to this position in track frames. A sounding deck lands on the message's frame with this place at full level: it fades out from two glides (10 ms) before, switches one glide before to one glide of track short of the place, and fades in. Sent later than that, or for frame 0 (at once), it lands two glides after it arrives, the place still at full level." }),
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
  start: Object.freeze({ id: 19, min: 0, max: 3, default: 3, whole: true, kinds: Object.freeze(["gain", "split", "crossfader", "limiter", "filter", "fx"]), doc: "Only in the frame the block is added: what it fades in from, so that its readers hear no jump: 3 input a plus input b (its dry input), 1 input a, 2 input b, 0 silence. The inputs left out join over 5 ms once it has faded in or is switched." }),
  filter: Object.freeze({ id: 20, min: -1, max: 1, default: 0, whole: false, kinds: Object.freeze(["filter", "synth"]), doc: "Below 0 a low-pass, down to 20 Hz at -1; above 0 a high-pass, up to 20 kHz (at most 0.45 of the sample rate) at 1; even in pitch. At 0 the sound passes unchanged. Glides." }),
  edge: Object.freeze({ id: 21, min: 0, max: 1, default: 0, whole: false, kinds: Object.freeze(["filter", "synth"]), doc: "Resonance at the cutoff: 0 none (Q 0.71), 1 the most (Q 4). Glides." }),
  shift: Object.freeze({ id: 22, min: -281474976710656, max: 281474976710656, default: 0, whole: false, kinds: Object.freeze(["deck"]), doc: "Move the place by this many track frames (negative: back), counted from where it is at the jump, so the move does not depend on when the message lands; a sounding deck lands on the message's frame as a seek does (two glides after it arrives when sent later), playing from there what it would have played, moved. The place stops at the start of the track." }),
  keep: Object.freeze({ id: 23, min: 0, max: 1, default: 0, whole: true, kinds: Object.freeze(["deck"]), doc: "1 keeps the track's key whatever its tempo (Keep key, mixing-core KeyLock, from 0.5 to 2 times the speed, forwards); 0 the plain speed change, whose pitch moves with the tempo. A start or a jump plays the plain speed change while the stage runs through its start delay (2048 frames), then crossfades to the kept key over 5 ms; a tempo change reaches the stage up to 6656 frames later, and the deck then steers the stage (the rate plus what it owes, made up over about a second) so that its place meets a plain deck's. Backwards, stopped and outside 0.5 to 2 the deck crossfades to the plain speed change." }),
  loop_in: Object.freeze({ id: 24, min: 0, max: 281474976710656, default: 0, whole: false, kinds: Object.freeze(["deck"]), doc: "The loop's start, in track frames (any fraction)." }),
  loop_out: Object.freeze({ id: 25, min: 0, max: 281474976710656, default: 0, whole: false, kinds: Object.freeze(["deck"]), doc: "The loop's end, in track frames (any fraction): the loop is loop_out minus loop_in long." }),
  loop: Object.freeze({ id: 26, min: 0, max: 1, default: 0, whole: true, kinds: Object.freeze(["deck"]), doc: "1 loops while loop_out is past loop_in: the place goes back by whole loop lengths instead of passing loop_out (backwards: loop_in), through a 5 ms crossfade that ends exactly there, so the loop repeats with no gap, exact to the sample. With Keep key the stage's source loops; a change that the stage has already read past hands the deck to the plain speed change for a moment, so it is heard at once." }),
  tempo: Object.freeze({ id: 27, min: 20, max: 300, default: 120, whole: false, kinds: Object.freeze(["output"]), doc: "The desk's tempo in beats a minute, from the frame it lands on; the place in the beat goes on from where it was. The drum machine's steps and the pads' snap keep time with it." }),
  beat: Object.freeze({ id: 28, min: -1073741824, max: 1073741824, default: 0, whole: false, kinds: Object.freeze(["output"]), doc: "The desk's place in beats at the message's frame (send it with a frame ahead to line the desk up with a deck exactly). One that arrives after its frame has passed counts on from that frame at the desk's tempo, so the place is still right; a frame of 0 means at once. The output's reading gives the place in its fourth number." }),
  hit: Object.freeze({ id: 29, min: -1, max: 31, default: -1, whole: true, kinds: Object.freeze(["pads"]), doc: "Plays sound `value` from its start: at once, or with Snap on the first frame of the desk's next snapped beat. A sound of the same number that still plays fades out over 5 ms as the new one starts. -1 plays nothing." }),
  snap: Object.freeze({ id: 30, min: 0, max: 4, default: 0, whole: false, kinds: Object.freeze(["pads"]), doc: "The grid in beats that a hit waits for (0.25 a sixteenth, 1 a beat, 4 a bar); 0 plays a hit at once." }),
  steps_1: Object.freeze({ id: 31, min: 0, max: 65535, default: 0, whole: true, kinds: Object.freeze(["drums"]), doc: "Row 1's steps as a 16-bit mask: bit i plays step i + 1 with sound 0." }),
  steps_2: Object.freeze({ id: 32, min: 0, max: 65535, default: 0, whole: true, kinds: Object.freeze(["drums"]), doc: "Row 2's steps as a 16-bit mask: bit i plays step i + 1 with sound 1." }),
  steps_3: Object.freeze({ id: 33, min: 0, max: 65535, default: 0, whole: true, kinds: Object.freeze(["drums"]), doc: "Row 3's steps as a 16-bit mask: bit i plays step i + 1 with sound 2." }),
  steps_4: Object.freeze({ id: 34, min: 0, max: 65535, default: 0, whole: true, kinds: Object.freeze(["drums"]), doc: "Row 4's steps as a 16-bit mask: bit i plays step i + 1 with sound 3." }),
  swing: Object.freeze({ id: 35, min: 0, max: 1, default: 0, whole: false, kinds: Object.freeze(["drums"]), doc: "Every second step comes late by this share of a third of a step (1: a triplet feel). Step k plays at beat k/4, plus swing/12 for odd k, on the desk's clock." }),
  mute: Object.freeze({ id: 36, min: 0, max: 15, default: 0, whole: true, kinds: Object.freeze(["drums"]), doc: "The muted rows as a 4-bit mask: bit r mutes row r + 1." }),
  fill: Object.freeze({ id: 37, min: 0, max: 1, default: 0, whole: true, kinds: Object.freeze(["drums"]), doc: "1 plays row 2 on every step (a fill) until it is set back to 0." }),
  note_on: Object.freeze({ id: 38, min: 0, max: 20000, default: 0, whole: false, kinds: Object.freeze(["synth"]), doc: "Starts a note at this frequency in Hz (a note is known by its frequency). With 8 notes sounding, the oldest note let go fades out over 5 ms, a held one only when all 8 are held. 0 starts nothing." }),
  note_off: Object.freeze({ id: 39, min: 0, max: 20000, default: 0, whole: false, kinds: Object.freeze(["synth"]), doc: "Lets go of the note at this frequency in Hz: it goes into its release. 0 lets go of every note." }),
  wave: Object.freeze({ id: 40, min: 0, max: 3, default: 1, whole: true, kinds: Object.freeze(["synth"]), doc: "0 sine, 1 saw, 2 square, 3 triangle; a change crossfades over 5 ms." }),
  attack: Object.freeze({ id: 41, min: 0.005, max: 4, default: 0.01, whole: false, kinds: Object.freeze(["synth"]), doc: "Seconds a note takes to rise to full (a straight line, signal-core's adsr law). A note rising as it changes goes on from where it is, at the new time's slope." }),
  decay: Object.freeze({ id: 42, min: 0.005, max: 4, default: 0.3, whole: false, kinds: Object.freeze(["synth"]), doc: "Seconds a held note then takes to fall to the sustain level (a straight line). A note falling as it changes goes on from where it is, at the new time's slope." }),
  sustain: Object.freeze({ id: 43, min: 0, max: 1, default: 0.6, whole: false, kinds: Object.freeze(["synth"]), doc: "The level a held note stays at, 0 to 1; a change glides over 5 ms." }),
  release: Object.freeze({ id: 44, min: 0.005, max: 4, default: 0.3, whole: false, kinds: Object.freeze(["synth"]), doc: "Seconds a note takes to fall to silence once let go (a straight line from where it is). A note in its release as it changes goes on from where it is, at the new time's slope." }),
  cue: Object.freeze({ id: 45, min: 0, max: 1, default: 0, whole: true, kinds: Object.freeze(["deck", "tone", "gain", "split", "crossfader", "limiter", "filter", "pads", "drums", "synth", "fx", "looper"]), doc: "1 sends the block's output to the cue mix, which the headphones hear (a channel's Cue switch: give it the block after Gain, before the Level fader); glides. The send follows the block's on/off glide, so a block switched off, added or removed sends nothing, and it never changes the block's own output." }),
  blend: Object.freeze({ id: 46, min: 0, max: 1, default: 0, whole: false, kinds: Object.freeze(["output"]), doc: "What the headphones hear: 0 the cue mix only, 1 the master only, between them mixing-core's smooth crossfader law (each at -3 dB in the middle); glides. The cue mix is delayed as the master is by the limiter nearest the output (its look-ahead, by its on/off glide), so a block cued before that limiter is heard in line with itself in the master at every blend." }),
  phones: Object.freeze({ id: 47, min: 0, max: 4, default: 1, whole: false, kinds: Object.freeze(["output"]), doc: "The headphones' level, linear (1 leaves them as the blend gives them, 4 is +12 dB); glides. Then the headphones' own limiter (the master's ceiling and look-ahead) keeps every sample of theirs under full scale." }),
  route: Object.freeze({ id: 48, min: 0, max: 1, default: 0, whole: true, kinds: Object.freeze(["output"]), doc: "Channels 1 and 2 of the output: 0 the master in stereo, as without headphones; 1 Split, for a DJ split cable or one ear each: the master summed to mono on channel 1, the headphones summed to mono on channel 2. A change crossfades over the glide. Channels 3 and 4 always carry the headphones in stereo (a four-channel output, or a second device)." }),
  effect: Object.freeze({ id: 49, min: 0, max: 2, default: 0, whole: true, kinds: Object.freeze(["fx"]), doc: "0 echo, 1 reverb, 2 flanger. The effect chosen takes the present time and amount; the one before goes out, and an echo's repeats or a reverb's tail ring out." }),
  beats: Object.freeze({ id: 50, min: 0.0625, max: 2, default: 0.5, whole: false, kinds: Object.freeze(["fx"]), doc: "The effect's time in beats of the desk's tempo (1/16 to 2): the echo's delay, a quarter of the reverb's tail and of the flanger's sweep." }),
  amount: Object.freeze({ id: 51, min: 0, max: 1, default: 0.5, whole: false, kinds: Object.freeze(["fx"]), doc: "The amount, 0 to 1: the echo's level and feedback (0.6 at 1), the reverb's level, the flanger's mix and feedback; glides." }),
  engage: Object.freeze({ id: 52, min: 0, max: 1, default: 0, whole: true, kinds: Object.freeze(["fx"]), doc: "1 brings the effect in, 0 takes it out (the default, so an effects unit added changes nothing); what enters it glides over 5 ms, and an echo's repeats or a reverb's tail ring out. Out and at rest, the block passes its input bit for bit." }),
  record: Object.freeze({ id: 53, min: 0, max: 8, default: 0, whole: true, kinds: Object.freeze(["looper"]), doc: "Records the first layer for this many bars (1, 2, 4 or 8; others are refused) from the first frame of the desk's next bar (a whole multiple of 4 beats; the frame it lands on if a bar falls there). While the take waits for that bar, a change of the desk's tempo or place moves it to the desk's new next bar (and cancels it if it no longer fits the room). From the take's first frame the looper keeps a copy of the desk's clock as it stands then: every turn of the loop starts on the frame of its bar on that copy, so the loop keeps that tempo. The layer is heard from the next turn on. Refused with a loop or a take there, while off, and when the room reserved for its layers is shorter than the take (the turn's frames rounded down, plus 2). 0 does nothing." }),
  overdub: Object.freeze({ id: 54, min: 0, max: 1, default: 0, whole: true, kinds: Object.freeze(["looper"]), doc: "1 records one more layer over one whole turn, from the first turn start at or after the frame it lands on; the layer is heard from the turn after, coming in through the crossfade at the end of its take. At most 4 layers. Refused with no loop, with a take there, with every layer in use, and while off. 0 does nothing." }),
  undo: Object.freeze({ id: 55, min: 0, max: 1, default: 0, whole: true, kinds: Object.freeze(["looper"]), doc: "1 cancels the take there (waiting or recording); without one it fades the newest layer out over 5 ms, after which it is gone and the layers left sound bit for bit as before it came. The loop ends with its last layer. Refused with nothing to undo. 0 does nothing." }),
  clear: Object.freeze({ id: 56, min: 0, max: 1, default: 0, whole: true, kinds: Object.freeze(["looper"]), doc: "1 cancels the take there and fades every layer out over 5 ms; the loop then ends, and Record may take a new length. 0 does nothing." }),
});

/** Frames per render quantum. */
export const BLOCK = 128;
/** The most blocks one engine holds. */
export const MAX_BLOCKS = 64;
/** 16-bit samples in one loading chunk: one 64 KB piece of track memory. */
export const CHUNK_SAMPLES = 32768;
/** Numbers per block in a reading: the low, mid and high level, the play position (decks; for an effects unit where the flanger's comb is, 0 to 1; for a looper the first frame of the turn it is in, or of the take that waits for its bar or turn, -1 with no loop), the peak (the largest absolute sample), the RMS level of the whole output, the RMS level of its left and of its right channel, then its state (a looper's layers: how many it keeps, a take waiting or recording among them, negative while the newest is that take, a layer gliding out not counted; 0 for other kinds). */
export const READING_STRIDE = 9;
/** Channels of the engine's output: 1 and 2 the main output (the master in stereo, or in Split the master in mono and the headphones in mono), 3 and 4 the headphones in stereo. */
export const OUTPUTS = 4;
/** The glide time of every switch and control, in seconds (mixing-core's RAMP_SECONDS). */
export const GLIDE_SECONDS = 0.005;
/** The engine's limits for a script that gives none (scripts and tests). A page takes its limits from the device settings table (device.js), never from here. @type {Readonly<Record<string, number>>} */
export const DEFAULT_LIMITS = Object.freeze({ decks: 4, tones: 2, gains: 8, splits: 4, crossfaders: 2, limiters: 2, filters: 4, pads: 1, drums: 1, synths: 1, fx: 2, loopers: 1, trackSamples: 57600000, soundSamples: 768000, loopSamples: 3072004 });
/** The limits' names in the order `eng_init` takes them after the sample rate: the blocks of each kind, in the kinds' order after the output, then the samples a deck, a sound and a looper's layer may hold. */
export const LIMIT_KEYS = Object.freeze(["decks", "tones", "gains", "splits", "crossfaders", "limiters", "filters", "pads", "drums", "synths", "fx", "loopers", "trackSamples", "soundSamples", "loopSamples"]);
/** The limits as `eng_init` takes them after the sample rate, a limit left out being 0: `x.eng_init(sampleRate, ...limitArgs(limits))`. @param {Readonly<Record<string, number>>} limits @returns {number[]} */
export const limitArgs = (limits) => LIMIT_KEYS.map((key) => limits[key] ?? 0);
/** The built-in sounds of the pads and the drum machine (`eng_kit`), by number; the drum machine's rows play the first 4. */
export const KIT = Object.freeze(["Kick", "Snare", "Hat", "Clap", "Tom", "Rim", "Shaker", "Voice", "Bass", "Stab", "Cowbell", "Bell", "Sub", "Zap", "Crash", "Air"]);
/** Sounds of one set of pads (the `hit` control's values). */
export const PAD_SOUNDS = 32;
/** Rows of the drum machine. */
export const DRUM_ROWS = 4;
/** The synth's waves, in the order of its `wave` control. */
export const WAVES = Object.freeze(["sine", "saw", "square", "triangle"]);
/** Notes the synth sounds at once. */
export const NOTES = 8;
/** The looper's layers (its first take and up to three overdubs), and the lengths it records, in bars of four beats (its `record` control's values). */
export const LOOP_LAYERS = 4;
export const LOOP_BARS = Object.freeze([1, 2, 4, 8]);
/** The effects unit's constants (mixing-core's FX_TIMES, ECHO_FEEDBACK, FLANGER_FEEDBACK, FLANGER_MIN_SECONDS and FLANGER_MAX_SECONDS, REVERB_TAIL_PER_BEAT, FLANGER_SWEEP_PER_BEAT): the times a DJ picks from, in beats; the echo's and the flanger's feedback at full amount; the flanger's shortest and longest delay, in seconds; and the reverb's tail and the flanger's sweep, in beats per beat of the time. A page draws an effect from these. */
export const FX = Object.freeze({ times: Object.freeze([0.25, 0.5, 0.75, 1, 2]), echoFeedback: 0.6, flangerFeedback: 0.7, flangerSeconds: Object.freeze([0.00025, 0.005]), reverbTailPerBeat: 4, flangerSweepPerBeat: 4 });
