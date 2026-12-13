// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! # Web Audio kit
//!
//! The engine host for sound in the browser: one audio-thread processor in
//! WebAssembly whose blocks can be added, removed and switched off while it
//! plays, driven by one message format.
//!
//! Part of [Frequencies of Life](https://chethandvg.github.io/frequencies-of-life/). Each claim in
//! `claims.yaml` says how it is known; the README lists them.
//!
//! * **Blocks** ([`Kind`]): the output, decks, tones, gains, three-band splits,
//!   crossfaders, limiters, DJ filters, sampler pads, drum machines, synths,
//!   effects units and loopers.
//!   The mixing maths comes from
//!   [mixing-core](https://github.com/chethandvg/mixing-core): the split
//!   (`ThreeBandEq`), the crossfader, the limiter, the filter (`DjFilter`), the
//!   effects (`FxUnit`: echo, reverb, flanger), and
//!   the deck's `Player` and `Playhead` (exact position accounting). One rule
//!   is the engine's own until mixing-core has it: a jump of the filter is a
//!   crossfade to a second filter set at the new place. The players are the
//!   engine's own too: one-shot voices, the drum machine's steps, the synth's
//!   band-limited wave tables and its envelope (signal-core's `adsr` law), and
//!   the built-in sounds ([`kit_sound`], from signal-core's noise and filters).
//! * **The desk's clock:** the output block holds the desk's `tempo` and
//!   `beat`. A pad's hit can wait for the next snapped beat and the drum
//!   machine's steps follow it, each on the first frame at or after its beat;
//!   every effects unit keeps time with its tempo. A looper records from the
//!   next bar and turns on the bars of the clock as it stood then.
//! * **One message format** ([`Message`]): "set this control of this block to
//!   this value, at this frame". Adding, removing, switching off and wiring
//!   are controls too ([`Control`]).
//! * **Real-time safe:** [`Engine::new`] sets up every block of the device's
//!   [`Limits`]; [`Engine::render`] then requests no memory, takes no lock and
//!   handles no text. Messages land on their exact frame.
//! * **No click:** every switch glides over 5 ms (mixing-core's
//!   `RAMP_SECONDS`); a block is added off (its output is exactly its input)
//!   and fades in, and is removed only once it is off and nothing reads it.
//! * **The cue mix** (the headphones): every block can send its output to a
//!   second mix (`cue`, a channel's Cue switch). The output block delays it as
//!   the master is delayed by the limiter nearest the output (so a cued block is
//!   heard in line with itself in the master), blends it with the master
//!   (`blend`), sets its level (`phones`), keeps it under full scale with a
//!   limiter of its own, and routes channels 1 and 2 (`route`: the master in
//!   stereo, or Split: the master in mono on 1 and the headphones in mono on 2);
//!   channels 3 and 4 carry the headphones in stereo.
//! * **Readings** ([`Engine::readings`]): per block the level of the low, mid
//!   and high band of its output, a deck's place in its track, the peak, the
//!   level of the whole output, and the level of its left and right channel.
//!
//! ```
//! use web_audio_kit::{Control, Engine, Kind, Limits, Message};
//!
//! let limits = Limits::DEFAULT;
//! let mut engine = Engine::new(48_000, limits)?;
//! let tone = limits.first(Kind::Tone);
//! for (control, value) in [(Control::Present, 1.0), (Control::Freq, 1000.0)] {
//!     assert!(engine.send(Message { frame: 0, block: tone, control, value }));
//! }
//! assert!(engine.send(Message { frame: 0, block: 0, control: Control::InA, value: tone as f64 }));
//! engine.render(128);
//! assert!(engine.out[0].iter().any(|&v| v != 0.0));
//! # Ok::<(), web_audio_kit::SetupError>(())
//! ```

mod clock;
mod deck;
mod engine;
mod glide;
mod kit;
mod looper;
mod sampler;
mod signal;
mod synth;
mod table;
mod track;

pub mod describe;
pub mod rig;

pub use engine::{
    BLOCK, CHANNELS, DRUM_ROWS, EVENT_CAP, Engine, LIMITER_CEILING_DB, LOOP_SECONDS, Limits,
    MAX_BLOCKS, MAX_RATE_RATIO, MAX_SPEED, Message, OUTPUTS, PAD_SECONDS, PAD_SOUNDS,
    READING_STRIDE, SetupError, TrackInput,
};
pub use glide::glide_frames;
pub use kit::{KIT, KIT_PEAK, kit_sound};
pub use signal::{quantize, sin_turns, test_material, to_pcm};
pub use synth::{
    NOTE_GAIN, NOTES, TABLE_SIZE, TABLES_PER_OCTAVE, WAVES, harmonic, harmonics, table_of,
};
pub use table::{
    Control, Kind, LOOP_BARS, LOOP_LAYERS, MAX_BEAT, MAX_BLOCK_ID, MAX_ENVELOPE_SECONDS, MAX_SEEK,
    MAX_TEMPO, MIN_ENVELOPE_SECONDS, MIN_TEMPO, Spec,
};
pub use track::{MAX_TRACK_SAMPLES, SEG_SAMPLES};
