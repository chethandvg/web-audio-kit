// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The full two-deck rig and the four-deck rig with Keep key, as messages:
//! used by the timing runs (natively and on the audio thread) and by the
//! tests, so they are written once.

use crate::{
    Control, DRUM_ROWS, Engine, KIT, Kind, LOOP_LAYERS, LOOP_SECONDS, Limits, Message, NOTES,
    TrackInput, kit_sound, test_material, to_pcm,
};

/// The block ids of the two-deck rig.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct TwoDecks {
    /// The decks.
    pub deck: [usize; 2],
    /// A three-band split after each deck.
    pub split: [usize; 2],
    /// A channel fader (gain) after each split.
    pub fader: [usize; 2],
    /// The crossfader between the two channel faders.
    pub crossfader: usize,
    /// The master gain after the crossfader.
    pub master: usize,
    /// The limiter after the master gain, feeding the output.
    pub limiter: usize,
}

impl TwoDecks {
    /// The ids in an engine with `limits` (which must hold two decks, two
    /// splits, three gains, a crossfader and a limiter).
    pub fn ids(limits: &Limits) -> Option<Self> {
        let ok = limits.decks >= 2
            && limits.splits >= 2
            && limits.gains >= 3
            && limits.crossfaders >= 1
            && limits.limiters >= 1;
        let f = |k| limits.first(k);
        ok.then(|| Self {
            deck: [f(Kind::Deck), f(Kind::Deck) + 1],
            split: [f(Kind::Split), f(Kind::Split) + 1],
            fader: [f(Kind::Gain), f(Kind::Gain) + 1],
            crossfader: f(Kind::Crossfader),
            master: f(Kind::Gain) + 2,
            limiter: f(Kind::Limiter),
        })
    }

    /// The messages that build the rig at `frame`, both decks playing (rates
    /// 1.02 and 0.97), every block on.
    pub fn build(&self, frame: u64) -> Vec<Message> {
        let chain = [
            (self.deck[0], None, None),
            (self.deck[1], None, None),
            (self.split[0], Some(self.deck[0]), None),
            (self.split[1], Some(self.deck[1]), None),
            (self.fader[0], Some(self.split[0]), None),
            (self.fader[1], Some(self.split[1]), None),
            (self.crossfader, Some(self.fader[0]), Some(self.fader[1])),
            (self.master, Some(self.crossfader), None),
            (self.limiter, Some(self.master), None),
        ];
        let mut out = wire(frame, &chain, self.limiter);
        out.extend(play(frame, &self.deck, &[1.02, 0.97], false));
        let m = at(frame);
        out.extend([
            m(self.fader[0], Control::Gain, 0.8),
            m(self.fader[1], Control::Gain, 0.8),
            m(self.split[0], Control::Low, 0.7),
            m(self.split[1], Control::High, 1.2),
        ]);
        out
    }
}

/// A message at `frame`.
fn at(frame: u64) -> impl Fn(usize, Control, f64) -> Message {
    move |block, control, value| Message {
        frame,
        block,
        control,
        value,
    }
}

/// The messages that add each block of `chain` (block, input a, input b) at
/// `frame`, in that order, and feed the output from `last`.
fn wire(frame: u64, chain: &[(usize, Option<usize>, Option<usize>)], last: usize) -> Vec<Message> {
    let m = at(frame);
    let mut out = Vec::new();
    for &(block, a, b) in chain {
        out.push(m(block, Control::Present, 1.0));
        if let Some(a) = a {
            out.push(m(block, Control::InA, a as f64));
        }
        if let Some(b) = b {
            out.push(m(block, Control::InB, b as f64));
        }
    }
    out.push(m(0, Control::InA, last as f64));
    out
}

/// The messages that start `decks` at `rates`, with Keep key if `keep`.
fn play(frame: u64, decks: &[usize], rates: &[f64], keep: bool) -> Vec<Message> {
    let m = at(frame);
    decks
        .iter()
        .zip(rates)
        .flat_map(|(&deck, &rate)| {
            [
                m(deck, Control::Keep, f64::from(u8::from(keep))),
                m(deck, Control::Rate, rate),
                m(deck, Control::Play, 1.0),
            ]
        })
        .collect()
}

/// The block ids of the four-deck rig: each deck through a split and a channel
/// fader, A with B and C with D into a crossfader each, both into the master
/// gain, then the limiter.
#[derive(Clone, Copy, Debug, PartialEq, Eq)]
pub struct FourDecks {
    /// The decks.
    pub deck: [usize; 4],
    /// A three-band split after each deck.
    pub split: [usize; 4],
    /// A channel fader (gain) after each split.
    pub fader: [usize; 4],
    /// The crossfaders: A and B, C and D.
    pub crossfader: [usize; 2],
    /// The master gain after the crossfaders.
    pub master: usize,
    /// The limiter after the master gain, feeding the output.
    pub limiter: usize,
}

/// The four decks' rates in [`FourDecks::build`]: plus and minus 3 and 8 %.
pub const FOUR_RATES: [f64; 4] = [0.92, 0.97, 1.03, 1.08];

impl FourDecks {
    /// The ids in an engine with `limits` (which must hold four decks, four
    /// splits, five gains, two crossfaders and a limiter).
    pub fn ids(limits: &Limits) -> Option<Self> {
        let ok = limits.decks >= 4
            && limits.splits >= 4
            && limits.gains >= 5
            && limits.crossfaders >= 2
            && limits.limiters >= 1;
        let f = |k| limits.first(k);
        let four = |k| [f(k), f(k) + 1, f(k) + 2, f(k) + 3];
        ok.then(|| Self {
            deck: four(Kind::Deck),
            split: four(Kind::Split),
            fader: four(Kind::Gain),
            crossfader: [f(Kind::Crossfader), f(Kind::Crossfader) + 1],
            master: f(Kind::Gain) + 4,
            limiter: f(Kind::Limiter),
        })
    }

    /// The messages that build the rig at `frame`, the four decks playing at
    /// [`FOUR_RATES`], each with Keep key if `keep`.
    pub fn build(&self, frame: u64, keep: bool) -> Vec<Message> {
        let mut chain: Vec<(usize, Option<usize>, Option<usize>)> =
            self.deck.iter().map(|&d| (d, None, None)).collect();
        for k in 0..4 {
            chain.push((self.split[k], Some(self.deck[k]), None));
            chain.push((self.fader[k], Some(self.split[k]), None));
        }
        let [x, y] = self.crossfader;
        chain.extend([
            (x, Some(self.fader[0]), Some(self.fader[1])),
            (y, Some(self.fader[2]), Some(self.fader[3])),
            (self.master, Some(x), Some(y)),
            (self.limiter, Some(self.master), None),
        ]);
        let mut out = wire(frame, &chain, self.limiter);
        out.extend(play(frame, &self.deck, &FOUR_RATES, keep));
        out
    }

    /// Every deck jumps at `frame` to a place `place` track frames in (four cue jumps at once).
    pub fn jump(&self, frame: u64, place: f64) -> Vec<Message> {
        let m = at(frame);
        self.deck
            .iter()
            .map(|&d| m(d, Control::Seek, place))
            .collect()
    }
}

/// The two-deck rig of [`two_deck_engine`] with an effects unit between the
/// limiter and the output, its `effect` (0 echo, 1 reverb, 2 flanger) engaged
/// at full amount, at 124 BPM: the timing runs measure what an effect costs.
pub fn two_deck_fx_engine(sample_rate: u32, effect: f64) -> Result<Engine, String> {
    let mut e = two_deck_engine(sample_rate)?;
    let limits = e.limits();
    let rig = TwoDecks::ids(&limits).ok_or("the default limits cannot hold the rig")?;
    let fx = limits.first(Kind::Fx);
    let m = |block, control, value| Message {
        frame: 0,
        block,
        control,
        value,
    };
    for msg in [
        m(0, Control::Tempo, 124.0),
        m(fx, Control::Present, 1.0),
        m(fx, Control::InA, rig.limiter as f64),
        m(fx, Control::Effect, effect),
        m(fx, Control::Amount, 1.0),
        m(fx, Control::Engage, 1.0),
        m(0, Control::InA, fx as f64),
    ] {
        if !e.send(msg) {
            return Err(format!("the effects rig refused {msg:?}"));
        }
    }
    Ok(e)
}

/// Seconds of test material each deck of [`two_deck_engine`] and [`four_deck_engine`] holds.
pub const RIG_TRACK_SECONDS: f64 = 8.0;

/// An engine with [`Limits::DEFAULT`] holding [`RIG_TRACK_SECONDS`] of the
/// test material on each of `decks`, built by `script`. Each deck loops its
/// first `RIG_TRACK_SECONDS` less one, so that a timing run of any length times
/// decks inside the music, never past its end in silence.
fn rig_engine(sample_rate: u32, decks: &[usize], script: Vec<Message>) -> Result<Engine, String> {
    let sr = f64::from(sample_rate);
    let pcm = to_pcm(&test_material(sr, (sr * RIG_TRACK_SECONDS) as usize));
    let tracks: Vec<TrackInput> = decks
        .iter()
        .map(|&block| TrackInput {
            block,
            pcm: &pcm,
            channels: 2,
            sample_rate: sr,
        })
        .collect();
    let m = at(0);
    let mut script = script;
    script.extend(decks.iter().flat_map(|&d| {
        [
            m(d, Control::LoopIn, 0.0),
            m(d, Control::LoopOut, (RIG_TRACK_SECONDS - 1.0) * sr),
            m(d, Control::Loop, 1.0),
        ]
    }));
    Engine::with_script(sample_rate, Limits::DEFAULT, &tracks, &script)
}

/// An engine with [`Limits::DEFAULT`] and the two-deck rig built and playing,
/// both decks holding (and looping) [`RIG_TRACK_SECONDS`] of the test material.
pub fn two_deck_engine(sample_rate: u32) -> Result<Engine, String> {
    let rig = TwoDecks::ids(&Limits::DEFAULT).ok_or("the default limits cannot hold the rig")?;
    rig_engine(sample_rate, &rig.deck, rig.build(0))
}

/// An engine with [`Limits::DEFAULT`] and the four-deck rig built and playing,
/// each deck holding (and looping) [`RIG_TRACK_SECONDS`] of the test material,
/// with Keep key if `keep`.
pub fn four_deck_engine(sample_rate: u32, keep: bool) -> Result<Engine, String> {
    let rig = FourDecks::ids(&Limits::DEFAULT).ok_or("the default limits cannot hold the rig")?;
    rig_engine(sample_rate, &rig.deck, rig.build(0, keep))
}

/// Renders one block of a timing run. With `jumps`, every deck of the
/// four-deck rig first jumps to another place when a new 2 s begins (four Keep
/// key stages starting at once, the costliest moment for the stages); with
/// `ride` too, every deck's tempo also moves on every block (by 0.0005 and
/// back, as a fader drag or Sync sends it), right from the jump on.
pub fn bench_block(e: &mut Engine, jumps: bool, ride: bool) {
    if let (true, Some(rig)) = (jumps, FourDecks::ids(&e.limits())) {
        let sr = u64::from(e.sample_rate());
        let block = crate::BLOCK as u64;
        let every = (2 * sr).div_ceil(block) * block;
        let f = e.frame();
        if f % every == 0 {
            for m in rig.jump(f, 48_000.0 + (f / every % 3) as f64 * 20_000.0) {
                e.send(m);
            }
        }
        if ride {
            let up = 0.0005 * (f / block % 2) as f64;
            for (&d, &r) in rig.deck.iter().zip(&FOUR_RATES) {
                e.send(at(f)(d, Control::Rate, r + up));
            }
        }
    }
    e.render(crate::BLOCK);
}

/// Adds the pads, the drum machine and the synth to an engine with [`Limits::DEFAULT`] at their
/// heaviest: every built-in sound loaded, sixteen pads struck at once ([`strike_pads`] strikes them
/// again: the longest rings 1.5 s), all four rows of the drum
/// machine on every step, and the synth playing eight saw notes through a closed filter with Edge.
/// The looper records the pads and the drum machine for a bar and overdubs three times (sent 3, 7 and
/// 11 s in: at 120 BPM it plays all four layers from 14 s on). Nothing reads them, so the rig's sound
/// is unchanged. Loading the sounds and the looper's room requests memory: call it before timing.
pub fn add_players(e: &mut Engine) -> Result<(), String> {
    let limits = Limits::DEFAULT;
    let rate = e.sample_rate();
    let (pads, drums, synth) = (
        limits.first(Kind::Pads),
        limits.first(Kind::Drums),
        limits.first(Kind::Synth),
    );
    for (block, count) in [(pads, KIT.len()), (drums, DRUM_ROWS)] {
        for k in 0..count {
            let pcm = to_pcm(&kit_sound(k, rate).ok_or("no built-in sound")?);
            let ok = e.load_sound(block, k, pcm.len(), 1, f64::from(rate))
                && pcm.chunks(crate::SEG_SAMPLES).all(|c| e.append(block, c));
            if !ok {
                return Err(format!("sound {k} does not load"));
            }
        }
    }
    let at = e.frame();
    let m = |block, control, value| Message {
        frame: at,
        block,
        control,
        value,
    };
    let looper = limits.first(Kind::Looper);
    let room = LOOP_SECONDS * rate as usize + 2;
    if !(0..LOOP_LAYERS).all(|_| e.reserve_layer(looper, room)) {
        return Err("no room in the looper".into());
    }
    let s = u64::from(rate);
    let mut msgs = vec![
        m(pads, Control::Present, 1.0),
        m(drums, Control::Present, 1.0),
        m(synth, Control::Present, 1.0),
        m(looper, Control::Present, 1.0),
        m(looper, Control::InA, pads as f64),
        m(looper, Control::InB, drums as f64),
        m(looper, Control::Play, 1.0),
        m(looper, Control::Record, 1.0),
        m(synth, Control::Filter, -0.4),
        m(synth, Control::Edge, 0.8),
        m(drums, Control::Swing, 0.3),
    ];
    msgs.extend(
        [
            Control::Steps1,
            Control::Steps2,
            Control::Steps3,
            Control::Steps4,
        ]
        .map(|c| m(drums, c, 65_535.0)),
    );
    msgs.extend((0..NOTES).map(|k| m(synth, Control::NoteOn, 110.0 * (1.0 + k as f64 / 8.0))));
    msgs.extend([3, 7, 11].map(|t| Message {
        frame: at + t * s,
        block: looper,
        control: Control::Overdub,
        value: 1.0,
    }));
    for msg in msgs {
        if !e.send(msg) {
            return Err(format!("refused: {msg:?}"));
        }
    }
    strike_pads(e)
}

/// Strikes all sixteen built-in sounds of the pads at once (see [`add_players`]).
pub fn strike_pads(e: &mut Engine) -> Result<(), String> {
    let pads = Limits::DEFAULT.first(Kind::Pads);
    for k in 0..KIT.len() {
        let msg = Message {
            frame: e.frame(),
            block: pads,
            control: Control::Hit,
            value: k as f64,
        };
        if !e.send(msg) {
            return Err(format!("refused: {msg:?}"));
        }
    }
    Ok(())
}
