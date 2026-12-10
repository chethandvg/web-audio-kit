// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The full two-deck rig, as messages: used by the timing runs (natively and
//! on the audio thread) and by the tests, so it is written once.

use crate::{Control, Engine, Kind, Limits, Message, TrackInput, test_material, to_pcm};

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
        let m = |block, control, value| Message {
            frame,
            block,
            control,
            value,
        };
        let mut out = Vec::new();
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
        for (block, a, b) in chain {
            out.push(m(block, Control::Present, 1.0));
            if let Some(a) = a {
                out.push(m(block, Control::InA, a as f64));
            }
            if let Some(b) = b {
                out.push(m(block, Control::InB, b as f64));
            }
        }
        out.push(m(0, Control::InA, self.limiter as f64));
        for (deck, rate) in self.deck.into_iter().zip([1.02, 0.97]) {
            out.extend([m(deck, Control::Rate, rate), m(deck, Control::Play, 1.0)]);
        }
        out.extend([
            m(self.fader[0], Control::Gain, 0.8),
            m(self.fader[1], Control::Gain, 0.8),
            m(self.split[0], Control::Low, 0.7),
            m(self.split[1], Control::High, 1.2),
        ]);
        out
    }
}

/// Seconds of test material each deck of [`two_deck_engine`] holds.
pub const RIG_TRACK_SECONDS: f64 = 8.0;

/// An engine with [`Limits::DEFAULT`] and the two-deck rig built and playing,
/// both decks holding [`RIG_TRACK_SECONDS`] of the test material.
pub fn two_deck_engine(sample_rate: u32) -> Result<Engine, String> {
    let limits = Limits::DEFAULT;
    let rig = TwoDecks::ids(&limits).ok_or("the default limits cannot hold the rig")?;
    let sr = f64::from(sample_rate);
    let pcm = to_pcm(&test_material(sr, (sr * RIG_TRACK_SECONDS) as usize));
    let tracks = rig.deck.map(|block| TrackInput {
        block,
        pcm: &pcm,
        channels: 2,
        sample_rate: sr,
    });
    Engine::with_script(sample_rate, limits, &tracks, &rig.build(0))
}
