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
//!   crossfaders, limiters and DJ filters. All their sound maths comes from
//!   [mixing-core](https://github.com/chethandvg/mixing-core): the split
//!   (`ThreeBandEq`), the crossfader, the limiter, the filter (`DjFilter`), and
//!   the deck's `Player` and `Playhead` (exact position accounting). One rule
//!   is the engine's own until mixing-core has it: a jump of the filter is a
//!   crossfade to a second filter set at the new place.
//! * **One message format** ([`Message`]): "set this control of this block to
//!   this value, at this frame". Adding, removing, switching off and wiring
//!   are controls too ([`Control`]).
//! * **Real-time safe:** [`Engine::new`] sets up every block of the device's
//!   [`Limits`]; [`Engine::render`] then requests no memory, takes no lock and
//!   handles no text. Messages land on their exact frame.
//! * **No click:** every switch glides over 5 ms (mixing-core's
//!   `RAMP_SECONDS`); a block is added off (its output is exactly its input)
//!   and fades in, and is removed only once it is off and nothing reads it.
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

mod engine;
mod glide;
mod signal;
mod table;
mod track;

pub mod describe;
pub mod rig;

pub use engine::{
    BLOCK, CHANNELS, EVENT_CAP, Engine, LIMITER_CEILING_DB, Limits, MAX_BLOCKS, MAX_RATE_RATIO,
    MAX_SPEED, Message, READING_STRIDE, SetupError, TrackInput,
};
pub use glide::glide_frames;
pub use signal::{quantize, sin_turns, test_material, to_pcm};
pub use table::{Control, Kind, MAX_BLOCK_ID, MAX_SEEK, Spec};
pub use track::{MAX_TRACK_SAMPLES, SEG_SAMPLES};
