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
}

impl Kind {
    /// Every kind, in id order. Blocks are laid out in this order too, after block 0.
    pub const ALL: [Kind; 8] = [
        Kind::Output,
        Kind::Deck,
        Kind::Tone,
        Kind::Gain,
        Kind::Split,
        Kind::Crossfader,
        Kind::Limiter,
        Kind::Filter,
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
        }
    }

    /// A source makes sound and has no inputs; switched off it is silent and stands still.
    pub fn is_source(self) -> bool {
        matches!(self, Kind::Deck | Kind::Tone)
    }

    /// What the block gives when it is switched off: its dry input (the sum of
    /// its two inputs) for an effect and the crossfader, silence for a source
    /// and the output.
    pub fn off_is_dry(self) -> bool {
        !self.is_source() && self != Kind::Output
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
];
/// The kinds that pass their dry input when off.
const EFFECTS: &[Kind] = &[
    Kind::Gain,
    Kind::Split,
    Kind::Crossfader,
    Kind::Limiter,
    Kind::Filter,
];
const WITH_INPUTS: &[Kind] = &[
    Kind::Output,
    Kind::Gain,
    Kind::Split,
    Kind::Crossfader,
    Kind::Limiter,
    Kind::Filter,
];

/// The highest block id any input may name (the engine holds at most 64 blocks).
pub const MAX_BLOCK_ID: f64 = 63.0;

/// The largest play position, in frames (mixing-core's `MAX_POSITION`, 2^48).
pub const MAX_SEEK: f64 = mixing_core::MAX_POSITION;

impl Control {
    /// Every control, in id order.
    pub const ALL: [Control; 23] = [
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
        let tone: &'static [Kind] = &[Kind::Tone];
        let split: &'static [Kind] = &[Kind::Split];
        let xf: &'static [Kind] = &[Kind::Crossfader];
        let filter: &'static [Kind] = &[Kind::Filter];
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
                "1 on, 0 off, with a 5 ms glide. Off, an effect passes its dry input and a source is silent and stands still.",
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
                tone,
                "Tone level, linear; glides.",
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
                deck,
                "1 plays, 0 pauses; both glide over 5 ms.",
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
                "Jump to this position in track frames; a playing deck fades out, jumps and fades in.",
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
                filter,
                "Below 0 a low-pass, down to 20 Hz at -1; above 0 a high-pass, up to 20 kHz (at most 0.45 of the sample rate) at 1; even in pitch. At 0 the sound passes unchanged. Glides.",
            ),
            Control::Edge => s(
                "edge",
                0.0,
                1.0,
                0.0,
                false,
                filter,
                "Resonance at the cutoff: 0 none (Q 0.71), 1 the most (Q 4). Glides.",
            ),
            Control::Shift => s(
                "shift",
                -MAX_SEEK,
                MAX_SEEK,
                0.0,
                false,
                deck,
                "Move the place by this many track frames (negative: back), counted from where it is at the jump, so the move does not depend on when the message lands; a playing deck fades out, jumps and fades in. The place stops at the start of the track.",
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
        assert_eq!(Control::from_id(23), None);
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
    }
}
