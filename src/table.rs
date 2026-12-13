// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The kinds of block and their controls: the one table that the engine, the
//! generated JavaScript table and the JSON Schemas are made from.

/// A kind of block. Its id (the discriminant) is what the page reads back from the engine.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Kind {
    /// The engine's output: sums its two inputs. Always block 0; it cannot be removed.
    Output,
    /// Plays a held 16-bit track at a rate, forwards or backwards.
    Deck,
    /// A sine tone.
    Tone,
    /// A gain that glides to each new value.
    Gain,
    /// The three-band split with a gain and a kill for each band.
    Split,
    /// The crossfader between its two inputs, smooth or sharp.
    Crossfader,
    /// A brickwall limiter with look-ahead.
    Limiter,
    /// The DJ filter: one control from low-pass through neutral to high-pass, and Edge.
    Filter,
    /// Sampler pads: one-shot sounds, each hit at once or on the desk's next snapped beat.
    Pads,
    /// The drum machine: 16 steps by 4 rows of one-shot sounds, timed by the desk's clock, with swing.
    Drums,
    /// The synth: 8 notes at once, four waves with no false tones above the Nyquist limit, a filter and an envelope.
    Synth,
    /// The effects unit: echo, reverb or flanger, its time in beats of the desk's tempo.
    Fx,
    /// The looper: records its inputs for 1, 2, 4 or 8 bars of the desk's clock in up to 4 layers, and plays them.
    Looper,
}

impl Kind {
    /// Every kind, in id order. Blocks are laid out in this order too, after block 0.
    pub const ALL: [Kind; 13] = [
        Kind::Output,
        Kind::Deck,
        Kind::Tone,
        Kind::Gain,
        Kind::Split,
        Kind::Crossfader,
        Kind::Limiter,
        Kind::Filter,
        Kind::Pads,
        Kind::Drums,
        Kind::Synth,
        Kind::Fx,
        Kind::Looper,
    ];

    /// The kind's number.
    pub fn id(self) -> u32 {
        self as u32
    }

    /// The kind with number `id`.
    pub fn from_id(id: u32) -> Option<Self> {
        Self::ALL.get(id as usize).copied()
    }

    /// The kind's name in messages, scripts and the JavaScript table.
    pub fn name(self) -> &'static str {
        match self {
            Kind::Output => "output",
            Kind::Deck => "deck",
            Kind::Tone => "tone",
            Kind::Gain => "gain",
            Kind::Split => "split",
            Kind::Crossfader => "crossfader",
            Kind::Limiter => "limiter",
            Kind::Filter => "filter",
            Kind::Pads => "pads",
            Kind::Drums => "drums",
            Kind::Synth => "synth",
            Kind::Fx => "fx",
            Kind::Looper => "looper",
        }
    }

    /// A source makes sound and has no inputs; switched off it is silent and stands still.
    pub fn is_source(self) -> bool {
        matches!(
            self,
            Kind::Deck | Kind::Tone | Kind::Pads | Kind::Drums | Kind::Synth
        )
    }

    /// What the block gives when it is switched off: its dry input (the sum of
    /// its two inputs) for an effect and the crossfader, silence for a source,
    /// the output and the looper (which plays only what it recorded).
    pub fn off_is_dry(self) -> bool {
        !self.is_source() && !matches!(self, Kind::Output | Kind::Looper)
    }

    /// The block hears the sum of its two inputs: every kind with inputs but
    /// the crossfader, which weighs them by its fader.
    pub fn sums_inputs(self) -> bool {
        !self.is_source() && self != Kind::Crossfader
    }

    /// One line about the kind.
    pub fn doc(self) -> &'static str {
        match self {
            Kind::Output => "The engine output: input a plus input b. Always block 0.",
            Kind::Deck => {
                "Plays a held 16-bit track at a rate, forwards or backwards (mixing-core Player and Playhead)."
            }
            Kind::Tone => "A sine tone.",
            Kind::Gain => "A gain that glides to each new value.",
            Kind::Split => {
                "The three-band split with a gain and a kill per band (mixing-core ThreeBandEq)."
            }
            Kind::Crossfader => {
                "Fades between input a and input b, smooth or sharp (mixing-core Crossfader)."
            }
            Kind::Limiter => "A brickwall limiter with look-ahead (mixing-core Limiter).",
            Kind::Filter => {
                "One control from low-pass through neutral (the sound unchanged) to high-pass, and Edge (mixing-core DjFilter)."
            }
            Kind::Pads => {
                "Sampler pads: 32 one-shot sounds at the engine's rate; a hit starts at once, or on the first frame of the desk's next snapped beat."
            }
            Kind::Drums => {
                "The drum machine: 16 steps by 4 rows of one-shot sounds, each step on its frame of the desk's clock, every second one late by the swing."
            }
            Kind::Synth => {
                "The synth: 8 notes at once from band-limited wave tables (no harmonic above the Nyquist limit), a linear envelope (signal-core's adsr law) and a low-pass (mixing-core DjFilter)."
            }
            Kind::Fx => {
                "The effects unit: echo, reverb or flanger, its time in beats of the desk's tempo (the output's tempo), an amount and engage; out and at rest it passes its input (mixing-core FxUnit)."
            }
            Kind::Looper => {
                "The looper: records input a plus input b for 1, 2, 4 or 8 bars of the desk's clock, from its next bar, in up to 4 layers (an overdub records one whole turn), with undo and clear. It plays only its layers, each turn starting on the frame of its bar as the clock stood on the take's first frame (it keeps that tempo); the last 5 ms of every turn crossfade into the sound recorded just before the loop's start, so the next turn begins on its first recorded frame exactly: no gap and no click. Off it is silent."
            }
        }
    }
}

/// The range, default and kinds of one control.
#[derive(Clone, Copy, Debug, PartialEq)]
pub struct Spec {
    /// The control's name in messages.
    pub name: &'static str,
    /// The smallest value accepted.
    pub min: f64,
    /// The largest value accepted.
    pub max: f64,
    /// The value a block starts with when it is added.
    pub default: f64,
    /// Only whole numbers are accepted.
    pub whole: bool,
    /// The kinds that have this control.
    pub kinds: &'static [Kind],
    /// One line about the control.
    pub doc: &'static str,
}

/// A control of a block. Its id (the discriminant) is what travels in a message.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Hash)]
pub enum Control {
    /// 1 adds the block (it fades in), 0 removes it (only when it is off and nothing reads it).
    Present,
    /// 1 on, 0 off; both glide.
    On,
    /// The block whose output feeds input a (-1 for none).
    InA,
    /// The block whose output feeds input b (-1 for none).
    InB,
    /// Tone level (linear).
    Level,
    /// Tone frequency in Hz.
    Freq,
    /// Deck transport: 1 plays, 0 pauses; both glide.
    Play,
    /// Deck rate: 1 normal, negative backwards.
    Rate,
    /// Deck position to jump to, in track frames.
    Seek,
    /// Deck interpolation: 0 linear, 1 cubic.
    Interp,
    /// Gain (linear).
    Gain,
    /// Low band gain (linear).
    Low,
    /// Mid band gain (linear).
    Mid,
    /// High band gain (linear).
    High,
    /// 1 kills the low band.
    KillLow,
    /// 1 kills the mid band.
    KillMid,
    /// 1 kills the high band.
    KillHigh,
    /// Crossfader position: 0 only input a, 1 only input b.
    X,
    /// Crossfader curve: 0 smooth (constant power), 1 sharp (cut).
    Curve,
    /// In the frame an effect is added: the inputs it starts from (bit 0 a, bit 1 b).
    Start,
    /// Filter: -1 low-pass, 0 neutral (the sound unchanged), 1 high-pass.
    Filter,
    /// Filter Edge (resonance): 0 none, 1 the most.
    Edge,
    /// Deck: moves the place by this many track frames, counted from where it is at the jump.
    Shift,
    /// Deck: 1 keeps the track's key whatever its tempo (Keep key), 0 the plain speed change.
    Keep,
    /// Deck: the loop's start, in track frames.
    LoopIn,
    /// Deck: the loop's end, in track frames.
    LoopOut,
    /// Deck: 1 loops between the loop's start and end, 0 plays on.
    Loop,
    /// The desk's tempo in beats a minute (the output block holds the desk's clock).
    Tempo,
    /// The desk's place in beats at the frame the message lands on.
    Beat,
    /// Pads: plays sound `value` (-1: none).
    Hit,
    /// Pads: the beats a hit waits for (0: at once).
    Snap,
    /// Drums: row 1's steps as a 16-bit mask.
    Steps1,
    /// Drums: row 2's steps as a 16-bit mask.
    Steps2,
    /// Drums: row 3's steps as a 16-bit mask.
    Steps3,
    /// Drums: row 4's steps as a 16-bit mask.
    Steps4,
    /// Drums: how late every second step comes (0 none, 1 a third of a step).
    Swing,
    /// Drums: the rows that are muted, a 4-bit mask.
    Mute,
    /// Drums: 1 plays row 2 on every step.
    Fill,
    /// Synth: starts a note at this frequency in Hz (0: none).
    NoteOn,
    /// Synth: lets go of the note at this frequency in Hz (0: every note).
    NoteOff,
    /// Synth: 0 sine, 1 saw, 2 square, 3 triangle.
    Wave,
    /// Synth: the envelope's attack in seconds.
    Attack,
    /// Synth: the envelope's decay in seconds.
    Decay,
    /// Synth: the envelope's sustain level.
    Sustain,
    /// Synth: the envelope's release in seconds.
    Release,
    /// 1 sends the block's output to the cue mix (the headphones), 0 not; glides.
    Cue,
    /// Output: the headphones hear the cue mix at 0, the master at 1 (smooth crossfader law).
    Blend,
    /// Output: the headphones' level (linear).
    Phones,
    /// Output: 0 the master in stereo on channels 1 and 2; 1 Split, the master in mono on 1 and the headphones in mono on 2.
    Route,
    /// Effects unit: 0 echo, 1 reverb, 2 flanger.
    Effect,
    /// Effects unit: the effect's time in beats of the desk's tempo.
    Beats,
    /// Effects unit: the amount, 0 to 1.
    Amount,
    /// Effects unit: 1 brings the effect in, 0 takes it out (its repeats or tail ring out).
    Engage,
    /// Looper: records the first layer for this many bars from the desk's next bar.
    Record,
    /// Looper: 1 records one more layer over the loop's next turn.
    Overdub,
    /// Looper: 1 cancels the take, or takes the newest layer away.
    Undo,
    /// Looper: 1 takes every layer away and ends the loop.
    Clear,
}

const ALL_KINDS: &[Kind] = &Kind::ALL;
const ADDABLE: &[Kind] = &[
    Kind::Deck,
    Kind::Tone,
    Kind::Gain,
    Kind::Split,
    Kind::Crossfader,
    Kind::Limiter,
    Kind::Filter,
    Kind::Pads,
    Kind::Drums,
    Kind::Synth,
    Kind::Fx,
    Kind::Looper,
];
/// The kinds with a level of their own.
const LEVELLED: &[Kind] = &[
    Kind::Tone,
    Kind::Pads,
    Kind::Drums,
    Kind::Synth,
    Kind::Looper,
];
/// The kinds with a DJ filter.
const FILTERED: &[Kind] = &[Kind::Filter, Kind::Synth];
/// The longest attack, decay or release of the synth's envelope, in seconds.
pub const MAX_ENVELOPE_SECONDS: f64 = 4.0;
/// The shortest: the glide time, so that no note starts or stops with a click.
pub const MIN_ENVELOPE_SECONDS: f64 = mixing_core::RAMP_SECONDS;
/// The kinds that pass their dry input when off.
const EFFECTS: &[Kind] = &[
    Kind::Gain,
    Kind::Split,
    Kind::Crossfader,
    Kind::Limiter,
    Kind::Filter,
    Kind::Fx,
];
const OUTPUT: &[Kind] = &[Kind::Output];
const WITH_INPUTS: &[Kind] = &[
    Kind::Output,
    Kind::Gain,
    Kind::Split,
    Kind::Crossfader,
    Kind::Limiter,
    Kind::Filter,
    Kind::Fx,
    Kind::Looper,
];

/// The layers of a looper: the first take and up to three overdubs.
pub const LOOP_LAYERS: usize = 4;
/// The lengths a looper records, in bars of four beats (its `record` control's values).
pub const LOOP_BARS: [u32; 4] = [1, 2, 4, 8];

/// The highest block id any input may name (the engine holds at most 64 blocks).
pub const MAX_BLOCK_ID: f64 = 63.0;

/// The largest play position, in frames (mixing-core's `MAX_POSITION`, 2^48).
pub const MAX_SEEK: f64 = mixing_core::MAX_POSITION;

/// The slowest desk tempo, in beats a minute.
pub const MIN_TEMPO: f64 = 20.0;
/// The fastest desk tempo, in beats a minute.
pub const MAX_TEMPO: f64 = 300.0;
/// The largest desk place either way, in beats (2^30: more than 400 days at 300 beats a minute).
pub const MAX_BEAT: f64 = 1_073_741_824.0;

impl Control {
    /// Every control, in id order.
    pub const ALL: [Control; 57] = [
        Control::Present,
        Control::On,
        Control::InA,
        Control::InB,
        Control::Level,
        Control::Freq,
        Control::Play,
        Control::Rate,
        Control::Seek,
        Control::Interp,
        Control::Gain,
        Control::Low,
        Control::Mid,
        Control::High,
        Control::KillLow,
        Control::KillMid,
        Control::KillHigh,
        Control::X,
        Control::Curve,
        Control::Start,
        Control::Filter,
        Control::Edge,
        Control::Shift,
        Control::Keep,
        Control::LoopIn,
        Control::LoopOut,
        Control::Loop,
        Control::Tempo,
        Control::Beat,
        Control::Hit,
        Control::Snap,
        Control::Steps1,
        Control::Steps2,
        Control::Steps3,
        Control::Steps4,
        Control::Swing,
        Control::Mute,
        Control::Fill,
        Control::NoteOn,
        Control::NoteOff,
        Control::Wave,
        Control::Attack,
        Control::Decay,
        Control::Sustain,
        Control::Release,
        Control::Cue,
        Control::Blend,
        Control::Phones,
        Control::Route,
        Control::Effect,
        Control::Beats,
        Control::Amount,
        Control::Engage,
        Control::Record,
        Control::Overdub,
        Control::Undo,
        Control::Clear,
    ];

    /// The control's number in a message.
    pub fn id(self) -> u32 {
        self as u32
    }

    /// The control with number `id`.
    pub fn from_id(id: u32) -> Option<Self> {
        Self::ALL.get(id as usize).copied()
    }

    /// The control called `name`.
    pub fn from_name(name: &str) -> Option<Self> {
        Self::ALL.into_iter().find(|c| c.spec().name == name)
    }

    /// The control's range, default and kinds.
    pub fn spec(self) -> Spec {
        let s = |name, min, max, default, whole, kinds, doc| Spec {
            name,
            min,
            max,
            default,
            whole,
            kinds,
            doc,
        };
        let deck: &'static [Kind] = &[Kind::Deck];
        let looper: &'static [Kind] = &[Kind::Looper];
        let action = |name, doc| s(name, 0.0, 1.0, 0.0, true, looper, doc);
        let tone: &'static [Kind] = &[Kind::Tone];
        let split: &'static [Kind] = &[Kind::Split];
        let xf: &'static [Kind] = &[Kind::Crossfader];
        let pads: &'static [Kind] = &[Kind::Pads];
        let drums: &'static [Kind] = &[Kind::Drums];
        let synth: &'static [Kind] = &[Kind::Synth];
        let output: &'static [Kind] = &[Kind::Output];
        let steps = |name, doc| s(name, 0.0, 65_535.0, 0.0, true, drums, doc);
        let seconds = |name, default, doc| {
            s(
                name,
                MIN_ENVELOPE_SECONDS,
                MAX_ENVELOPE_SECONDS,
                default,
                false,
                synth,
                doc,
            )
        };
        let fx: &'static [Kind] = &[Kind::Fx];
        match self {
            Control::Present => s(
                "present",
                0.0,
                1.0,
                0.0,
                true,
                ADDABLE,
                "1 adds the block, which fades in; 0 removes it, only once it is off and no block reads it.",
            ),
            Control::On => s(
                "on",
                0.0,
                1.0,
                1.0,
                true,
                ALL_KINDS,
                "1 on, 0 off, with a 5 ms glide. Off, an effect passes its dry input, a source is silent and stands still, and a looper is silent (its loop keeps its place, and a take there is cancelled).",
            ),
            Control::InA => s(
                "in_a",
                -1.0,
                MAX_BLOCK_ID,
                -1.0,
                true,
                WITH_INPUTS,
                "The block feeding input a, or -1 for none.",
            ),
            Control::InB => s(
                "in_b",
                -1.0,
                MAX_BLOCK_ID,
                -1.0,
                true,
                WITH_INPUTS,
                "The block feeding input b, or -1 for none.",
            ),
            Control::Level => s(
                "level",
                0.0,
                1.0,
                0.5,
                false,
                LEVELLED,
                "The level of a tone, pads, drum machine, synth or looper, linear; glides.",
            ),
            Control::Freq => s(
                "freq",
                1.0,
                20_000.0,
                440.0,
                false,
                tone,
                "Tone frequency in Hz.",
            ),
            Control::Play => s(
                "play",
                0.0,
                1.0,
                0.0,
                true,
                &[Kind::Deck, Kind::Looper],
                "A deck: 1 plays, 0 pauses; both glide over 5 ms. A looper: 1 its layers are heard, 0 not, with a 5 ms glide; its turns run on either way, so it stays on its bars.",
            ),
            Control::Rate => s(
                "rate",
                -4.0,
                4.0,
                1.0,
                false,
                deck,
                "Playback rate: 1 normal, 1.08 eight per cent faster, negative backwards.",
            ),
            Control::Seek => s(
                "seek",
                0.0,
                MAX_SEEK,
                0.0,
                false,
                deck,
                "Jump to this position in track frames. A sounding deck lands on the message's frame with this place at full level: it fades out from two glides (10 ms) before, switches one glide before to one glide of track short of the place, and fades in. Sent later than that, or for frame 0 (at once), it lands two glides after it arrives, the place still at full level.",
            ),
            Control::Interp => s(
                "interp",
                0.0,
                1.0,
                1.0,
                true,
                deck,
                "0 linear, 1 cubic (Catmull-Rom) interpolation.",
            ),
            Control::Gain => s(
                "gain",
                0.0,
                4.0,
                1.0,
                false,
                &[Kind::Gain],
                "Gain, linear (4 is +12 dB); glides.",
            ),
            Control::Low => s(
                "low",
                0.0,
                4.0,
                1.0,
                false,
                split,
                "Low band gain, linear; glides.",
            ),
            Control::Mid => s(
                "mid",
                0.0,
                4.0,
                1.0,
                false,
                split,
                "Mid band gain, linear; glides.",
            ),
            Control::High => s(
                "high",
                0.0,
                4.0,
                1.0,
                false,
                split,
                "High band gain, linear; glides.",
            ),
            Control::KillLow => s(
                "kill_low",
                0.0,
                1.0,
                0.0,
                true,
                split,
                "1 removes the low band; glides.",
            ),
            Control::KillMid => s(
                "kill_mid",
                0.0,
                1.0,
                0.0,
                true,
                split,
                "1 removes the mid band; glides.",
            ),
            Control::KillHigh => s(
                "kill_high",
                0.0,
                1.0,
                0.0,
                true,
                split,
                "1 removes the high band; glides.",
            ),
            Control::X => s(
                "x",
                0.0,
                1.0,
                0.5,
                false,
                xf,
                "Fader position: 0 only input a, 1 only input b; glides.",
            ),
            Control::Curve => s(
                "curve",
                0.0,
                1.0,
                0.0,
                true,
                xf,
                "0 smooth (constant power), 1 sharp (cut).",
            ),
            Control::Start => s(
                "start",
                0.0,
                3.0,
                3.0,
                true,
                EFFECTS,
                "Only in the frame the block is added: what it fades in from, so that its readers hear no jump: 3 input a plus input b (its dry input), 1 input a, 2 input b, 0 silence. The inputs left out join over 5 ms once it has faded in or is switched.",
            ),
            Control::Filter => s(
                "filter",
                -1.0,
                1.0,
                0.0,
                false,
                FILTERED,
                "Below 0 a low-pass, down to 20 Hz at -1; above 0 a high-pass, up to 20 kHz (at most 0.45 of the sample rate) at 1; even in pitch. At 0 the sound passes unchanged. Glides.",
            ),
            Control::Edge => s(
                "edge",
                0.0,
                1.0,
                0.0,
                false,
                FILTERED,
                "Resonance at the cutoff: 0 none (Q 0.71), 1 the most (Q 4). Glides.",
            ),
            Control::Shift => s(
                "shift",
                -MAX_SEEK,
                MAX_SEEK,
                0.0,
                false,
                deck,
                "Move the place by this many track frames (negative: back), counted from where it is at the jump, so the move does not depend on when the message lands; a sounding deck lands on the message's frame as a seek does (two glides after it arrives when sent later), playing from there what it would have played, moved. The place stops at the start of the track.",
            ),
            Control::Keep => s(
                "keep",
                0.0,
                1.0,
                0.0,
                true,
                deck,
                "1 keeps the track's key whatever its tempo (Keep key, mixing-core KeyLock, from 0.5 to 2 times the speed, forwards); 0 the plain speed change, whose pitch moves with the tempo. A start or a jump plays the plain speed change while the stage runs through its start delay (2048 frames), then crossfades to the kept key over 5 ms; a tempo change reaches the stage up to 6656 frames later, and the deck then steers the stage (the rate plus what it owes, made up over about a second) so that its place meets a plain deck's. Backwards, stopped and outside 0.5 to 2 the deck crossfades to the plain speed change.",
            ),
            Control::LoopIn => s(
                "loop_in",
                0.0,
                MAX_SEEK,
                0.0,
                false,
                deck,
                "The loop's start, in track frames (any fraction).",
            ),
            Control::LoopOut => s(
                "loop_out",
                0.0,
                MAX_SEEK,
                0.0,
                false,
                deck,
                "The loop's end, in track frames (any fraction): the loop is loop_out minus loop_in long.",
            ),
            Control::Loop => s(
                "loop",
                0.0,
                1.0,
                0.0,
                true,
                deck,
                "1 loops while loop_out is past loop_in: the place goes back by whole loop lengths instead of passing loop_out (backwards: loop_in), through a 5 ms crossfade that ends exactly there, so the loop repeats with no gap, exact to the sample. With Keep key the stage's source loops; a change that the stage has already read past hands the deck to the plain speed change for a moment, so it is heard at once.",
            ),
            Control::Tempo => s(
                "tempo",
                MIN_TEMPO,
                MAX_TEMPO,
                120.0,
                false,
                output,
                "The desk's tempo in beats a minute, from the frame it lands on; the place in the beat goes on from where it was. The drum machine's steps and the pads' snap keep time with it.",
            ),
            Control::Beat => s(
                "beat",
                -MAX_BEAT,
                MAX_BEAT,
                0.0,
                false,
                output,
                "The desk's place in beats at the message's frame (send it with a frame ahead to line the desk up with a deck exactly). One that arrives after its frame has passed counts on from that frame at the desk's tempo, so the place is still right; a frame of 0 means at once. The output's reading gives the place in its fourth number.",
            ),
            Control::Hit => s(
                "hit",
                -1.0,
                31.0,
                -1.0,
                true,
                pads,
                "Plays sound `value` from its start: at once, or with Snap on the first frame of the desk's next snapped beat. A sound of the same number that still plays fades out over 5 ms as the new one starts. -1 plays nothing.",
            ),
            Control::Snap => s(
                "snap",
                0.0,
                4.0,
                0.0,
                false,
                pads,
                "The grid in beats that a hit waits for (0.25 a sixteenth, 1 a beat, 4 a bar); 0 plays a hit at once.",
            ),
            Control::Steps1 => steps(
                "steps_1",
                "Row 1's steps as a 16-bit mask: bit i plays step i + 1 with sound 0.",
            ),
            Control::Steps2 => steps(
                "steps_2",
                "Row 2's steps as a 16-bit mask: bit i plays step i + 1 with sound 1.",
            ),
            Control::Steps3 => steps(
                "steps_3",
                "Row 3's steps as a 16-bit mask: bit i plays step i + 1 with sound 2.",
            ),
            Control::Steps4 => steps(
                "steps_4",
                "Row 4's steps as a 16-bit mask: bit i plays step i + 1 with sound 3.",
            ),
            Control::Swing => s(
                "swing",
                0.0,
                1.0,
                0.0,
                false,
                drums,
                "Every second step comes late by this share of a third of a step (1: a triplet feel). Step k plays at beat k/4, plus swing/12 for odd k, on the desk's clock.",
            ),
            Control::Mute => s(
                "mute",
                0.0,
                15.0,
                0.0,
                true,
                drums,
                "The muted rows as a 4-bit mask: bit r mutes row r + 1.",
            ),
            Control::Fill => s(
                "fill",
                0.0,
                1.0,
                0.0,
                true,
                drums,
                "1 plays row 2 on every step (a fill) until it is set back to 0.",
            ),
            Control::NoteOn => s(
                "note_on",
                0.0,
                20_000.0,
                0.0,
                false,
                synth,
                "Starts a note at this frequency in Hz (a note is known by its frequency). With 8 notes sounding, the oldest note let go fades out over 5 ms, a held one only when all 8 are held. 0 starts nothing.",
            ),
            Control::NoteOff => s(
                "note_off",
                0.0,
                20_000.0,
                0.0,
                false,
                synth,
                "Lets go of the note at this frequency in Hz: it goes into its release. 0 lets go of every note.",
            ),
            Control::Wave => s(
                "wave",
                0.0,
                3.0,
                1.0,
                true,
                synth,
                "0 sine, 1 saw, 2 square, 3 triangle; a change crossfades over 5 ms.",
            ),
            Control::Attack => seconds(
                "attack",
                0.01,
                "Seconds a note takes to rise to full (a straight line, signal-core's adsr law). A note rising as it changes goes on from where it is, at the new time's slope.",
            ),
            Control::Decay => seconds(
                "decay",
                0.3,
                "Seconds a held note then takes to fall to the sustain level (a straight line). A note falling as it changes goes on from where it is, at the new time's slope.",
            ),
            Control::Sustain => s(
                "sustain",
                0.0,
                1.0,
                0.6,
                false,
                synth,
                "The level a held note stays at, 0 to 1; a change glides over 5 ms.",
            ),
            Control::Release => seconds(
                "release",
                0.3,
                "Seconds a note takes to fall to silence once let go (a straight line from where it is). A note in its release as it changes goes on from where it is, at the new time's slope.",
            ),
            Control::Cue => s(
                "cue",
                0.0,
                1.0,
                0.0,
                true,
                ADDABLE,
                "1 sends the block's output to the cue mix, which the headphones hear (a channel's Cue switch: give it the block after Gain, before the Level fader); glides. The send follows the block's on/off glide, so a block switched off, added or removed sends nothing, and it never changes the block's own output.",
            ),
            Control::Blend => s(
                "blend",
                0.0,
                1.0,
                0.0,
                false,
                OUTPUT,
                "What the headphones hear: 0 the cue mix only, 1 the master only, between them mixing-core's smooth crossfader law (each at -3 dB in the middle); glides. The cue mix is delayed as the master is by the limiter nearest the output (its look-ahead, by its on/off glide), so a block cued before that limiter is heard in line with itself in the master at every blend.",
            ),
            Control::Phones => s(
                "phones",
                0.0,
                4.0,
                1.0,
                false,
                OUTPUT,
                "The headphones' level, linear (1 leaves them as the blend gives them, 4 is +12 dB); glides. Then the headphones' own limiter (the master's ceiling and look-ahead) keeps every sample of theirs under full scale.",
            ),
            Control::Route => s(
                "route",
                0.0,
                1.0,
                0.0,
                true,
                OUTPUT,
                "Channels 1 and 2 of the output: 0 the master in stereo, as without headphones; 1 Split, for a DJ split cable or one ear each: the master summed to mono on channel 1, the headphones summed to mono on channel 2. A change crossfades over the glide. Channels 3 and 4 always carry the headphones in stereo (a four-channel output, or a second device).",
            ),
            Control::Effect => s(
                "effect",
                0.0,
                2.0,
                0.0,
                true,
                fx,
                "0 echo, 1 reverb, 2 flanger. The effect chosen takes the present time and amount; the one before goes out, and an echo's repeats or a reverb's tail ring out.",
            ),
            Control::Beats => s(
                "beats",
                mixing_core::FX_MIN_BEATS,
                mixing_core::FX_MAX_BEATS,
                0.5,
                false,
                fx,
                "The effect's time in beats of the desk's tempo (1/16 to 2): the echo's delay, a quarter of the reverb's tail and of the flanger's sweep.",
            ),
            Control::Amount => s(
                "amount",
                0.0,
                1.0,
                0.5,
                false,
                fx,
                "The amount, 0 to 1: the echo's level and feedback (0.6 at 1), the reverb's level, the flanger's mix and feedback; glides.",
            ),
            Control::Engage => s(
                "engage",
                0.0,
                1.0,
                0.0,
                true,
                fx,
                "1 brings the effect in, 0 takes it out (the default, so an effects unit added changes nothing); what enters it glides over 5 ms, and an echo's repeats or a reverb's tail ring out. Out and at rest, the block passes its input bit for bit.",
            ),
            Control::Record => s(
                "record",
                0.0,
                8.0,
                0.0,
                true,
                looper,
                "Records the first layer for this many bars (1, 2, 4 or 8; others are refused) from the first frame of the desk's next bar (a whole multiple of 4 beats; the frame it lands on if a bar falls there). While the take waits for that bar, a change of the desk's tempo or place moves it to the desk's new next bar (and cancels it if it no longer fits the room). From the take's first frame the looper keeps a copy of the desk's clock as it stands then: every turn of the loop starts on the frame of its bar on that copy, so the loop keeps that tempo. The layer is heard from the next turn on. Refused with a loop or a take there, while off, and when the room reserved for its layers is shorter than the take (the turn's frames rounded down, plus 2). 0 does nothing.",
            ),
            Control::Overdub => action(
                "overdub",
                "1 records one more layer over one whole turn, from the first turn start at or after the frame it lands on; the layer is heard from the turn after, coming in through the crossfade at the end of its take. At most 4 layers. Refused with no loop, with a take there, with every layer in use, and while off. 0 does nothing.",
            ),
            Control::Undo => action(
                "undo",
                "1 cancels the take there (waiting or recording); without one it fades the newest layer out over 5 ms, after which it is gone and the layers left sound bit for bit as before it came. The loop ends with its last layer. Refused with nothing to undo. 0 does nothing.",
            ),
            Control::Clear => action(
                "clear",
                "1 cancels the take there and fades every layer out over 5 ms; the loop then ends, and Record may take a new length. 0 does nothing.",
            ),
        }
    }

    /// True when blocks of `kind` have this control.
    pub fn applies_to(self, kind: Kind) -> bool {
        self.spec().kinds.contains(&kind)
    }

    /// True when `value` is in range (and whole where it must be); false for NaN.
    pub fn accepts(self, value: f64) -> bool {
        let s = self.spec();
        (s.min..=s.max).contains(&value) && (!s.whole || value.fract() == 0.0)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn ids_and_names_round_trip() {
        for (i, c) in Control::ALL.iter().enumerate() {
            assert_eq!(c.id() as usize, i);
            assert_eq!(Control::from_id(c.id()), Some(*c));
            assert_eq!(Control::from_name(c.spec().name), Some(*c));
            let s = c.spec();
            assert!(s.min <= s.default && s.default <= s.max, "{}", s.name);
            assert!(!s.kinds.is_empty());
        }
        for (i, k) in Kind::ALL.iter().enumerate() {
            assert_eq!(Kind::from_id(i as u32), Some(*k));
        }
        assert_eq!(Control::from_id(Control::ALL.len() as u32), None);
        assert_eq!(Control::from_name("nope"), None);
    }

    #[test]
    fn values_are_checked() {
        assert!(Control::Rate.accepts(-1.0));
        assert!(!Control::Rate.accepts(f64::NAN));
        assert!(!Control::Rate.accepts(4.5));
        assert!(!Control::On.accepts(0.5));
        assert!(Control::InA.accepts(-1.0));
        assert!(!Control::Present.applies_to(Kind::Output));
        assert!(!Control::InA.applies_to(Kind::Deck));
        assert!(Control::On.applies_to(Kind::Output));
        assert!(!Control::Start.applies_to(Kind::Output) && !Control::Start.applies_to(Kind::Tone));
        assert!(Control::Start.accepts(0.0) && !Control::Start.accepts(4.0));
        let effects: Vec<Kind> = Kind::ALL.into_iter().filter(|k| k.off_is_dry()).collect();
        assert_eq!(effects, EFFECTS);
        assert!(Kind::Output.sums_inputs() && !Kind::Crossfader.sums_inputs());
        assert!(Control::Filter.accepts(-1.0) && !Control::Filter.accepts(1.5));
        assert!(Control::Edge.applies_to(Kind::Filter) && !Control::Edge.applies_to(Kind::Split));
        assert!(Kind::Filter.off_is_dry() && Kind::Filter.sums_inputs());
        for k in [Kind::Pads, Kind::Drums, Kind::Synth] {
            assert!(k.is_source() && !k.off_is_dry() && Control::Present.applies_to(k));
            assert!(Control::Level.applies_to(k) && !Control::InA.applies_to(k));
        }
        assert!(Control::Tempo.applies_to(Kind::Output) && !Control::Tempo.applies_to(Kind::Deck));
        assert!(
            Control::Hit.accepts(-1.0) && Control::Hit.accepts(31.0) && !Control::Hit.accepts(32.0)
        );
        assert!(Control::Steps1.accepts(65_535.0) && !Control::Steps1.accepts(65_536.0));
        assert!(Control::Filter.applies_to(Kind::Synth) && !Control::Attack.accepts(0.001));
        assert!(Control::Cue.applies_to(Kind::Gain) && Control::Cue.applies_to(Kind::Deck));
        assert!(!Control::Cue.applies_to(Kind::Output) && !Control::Cue.accepts(0.5));
        for c in [Control::Blend, Control::Phones, Control::Route] {
            assert!(c.applies_to(Kind::Output) && !c.applies_to(Kind::Gain));
        }
        assert!(Control::Route.accepts(1.0) && !Control::Route.accepts(2.0));
        assert!(
            Kind::Fx.off_is_dry() && Kind::Fx.sums_inputs() && Control::Start.applies_to(Kind::Fx)
        );
        assert!(Control::Effect.accepts(2.0) && !Control::Effect.accepts(1.5));
        assert!(Control::Beats.accepts(0.75) && !Control::Beats.accepts(3.0));
        // The looper: silent when off, it sums its inputs and is levelled; its actions belong to it alone.
        assert!(
            !Kind::Looper.is_source() && !Kind::Looper.off_is_dry() && Kind::Looper.sums_inputs()
        );
        assert!(Control::InA.applies_to(Kind::Looper) && !Control::Start.applies_to(Kind::Looper));
        assert!(Control::Level.applies_to(Kind::Looper) && Control::Play.applies_to(Kind::Looper));
        for c in [
            Control::Record,
            Control::Overdub,
            Control::Undo,
            Control::Clear,
        ] {
            assert!(c.applies_to(Kind::Looper) && !c.applies_to(Kind::Deck) && c.accepts(0.0));
        }
        assert!(
            Control::Record.accepts(8.0)
                && !Control::Record.accepts(9.0)
                && !Control::Record.accepts(1.5)
        );
    }
}
