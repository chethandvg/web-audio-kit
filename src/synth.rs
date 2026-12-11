// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The synth: 8 notes at once from band-limited wave tables, a linear
//! envelope and a low-pass.
//!
//! **No false tones.** A sampled wave can only hold what lies below the
//! Nyquist limit (half the sample rate); a harmonic above it folds back as a
//! false tone (signal-core proves the folding: `signal:ALIASING`). So every
//! wave is kept as a set of tables, four per octave from 20 Hz up, each the sum
//! of only those harmonics that stay below the Nyquist limit for the highest
//! note of its quarter octave (and at most 640, see `MOST_HARMONICS`). So every
//! note from 31.5 Hz up holds all its harmonics below 2^(-1/4) (84 %) of the
//! Nyquist limit at 44.1 and 48 kHz: a note just above a table's edge is no
//! duller than one just below it, to the ear (with one table an octave, the
//! band from a quarter to half the sample rate was empty just above each edge).
//! A note reads the table of its quarter octave with cubic interpolation; the
//! tables are long (8192 entries), because the images of that interpolation are
//! false tones too, and they fall with the cube of the table's length
//! (measured: under -90 dB of the fundamental from 27.5 Hz to 12.5 kHz,
//! tests/beats.rs). The sine needs no table: it is computed. The tables are
//! built once, when the engine is set up, from one sine table (sin(2π·k·i/N)
//! is entry k·i mod N of it), with only `+ - * /`, so the native and the
//! WebAssembly build hold the same numbers.
//!
//! **Envelope.** signal-core's `adsr` law, a sample at a time: straight lines
//! of trunc(t · sample rate) samples (attack from 0 to 1, decay to the sustain
//! level, release to 0, numpy's linspace exactly), and a release that starts
//! from wherever the note is when it is let go. Every segment is at least the
//! glide (5 ms) long, so no note starts or stops with a click. A control moved
//! while a note sounds never jumps it: the sustain level glides over 5 ms, and
//! a new attack, decay or release time takes the stage a note is in on from
//! the level it has, at the new time's slope (the rest of the stage takes the
//! share of the new time that the rest of its way is of the whole). With no
//! control moved, a note is signal-core's adsr bit for bit.

use crate::engine::Filter;
use crate::glide::Glide;
use crate::signal::sin_turns;
use crate::table::Control;
use mixing_core::MixError;

const CHANNELS: usize = 2;
/// Notes that sound at once (held or in their release).
pub const NOTES: usize = 8;
/// Voices: the notes, and room for those fading out after a ninth note took their place.
const VOICES: usize = 2 * NOTES;
/// Entries in one wave table.
pub const TABLE_SIZE: usize = 8192;
const ROW: usize = TABLE_SIZE + 3; // one guard entry before, two after, for the cubic read
/// Wave tables an octave.
pub const TABLES_PER_OCTAVE: usize = 4;
/// The tables: 20 Hz to 40.96 kHz, eleven octaves.
const TABLES: usize = 11 * TABLES_PER_OCTAVE;
/// The ratio of one table's edge to the one below: 2^(1/4), so four make an octave.
const EDGE_RATIO: f64 = 1.189_207_115_002_721;
/// The lowest frequency of the first table, in Hz.
const LOWEST_HZ: f64 = 20.0;
/// The most harmonics a table holds: the images of its cubic interpolation grow with them
/// (as the fourth power of their number, measured), and 640 keep them under -90 dB of the
/// fundamental. It holds back only notes under 31.5 Hz at 48 kHz (28.9 Hz at 44.1 kHz).
const MOST_HARMONICS: usize = 640;
/// Each note's share of full scale, so that eight notes rarely go over it.
pub const NOTE_GAIN: f64 = 0.25;
/// The waves, in the order of the `wave` control. The sine is computed (`sin_turns`); the others read tables.
pub const WAVES: [&str; 4] = ["sine", "saw", "square", "triangle"];
/// The waves kept as tables: saw, square and triangle.
const TABLED: usize = WAVES.len() - 1;

/// The amplitude of harmonic `k` (from 1) of wave `wave`: their Fourier series,
/// each peaking near 1 (sine 1; saw 2/π, square 4/π and triangle 8/π² times its own law).
pub fn harmonic(wave: usize, k: usize) -> f64 {
    let pi = std::f64::consts::PI;
    let kf = k as f64;
    let odd = k % 2 == 1;
    match wave {
        0 => f64::from(u8::from(k == 1)),
        1 => (if odd { 2.0 } else { -2.0 }) / (pi * kf),
        2 if odd => 4.0 / (pi * kf),
        3 if odd => (if k % 4 == 1 { 8.0 } else { -8.0 }) / (pi * pi * kf * kf),
        _ => 0.0,
    }
}

/// The upper edge (excluded) of table `table`, in Hz: 20 Hz times 2^((table + 1)/4), by
/// repeated multiplication, so the native and the WebAssembly build agree on every edge.
fn top_of(table: usize) -> f64 {
    (0..=table).fold(LOWEST_HZ, |top, _| top * EDGE_RATIO)
}

/// How many harmonics table `table` holds at `sample_rate`: all whose frequency
/// stays under the Nyquist limit for every note of its quarter octave, at most 640.
pub fn harmonics(table: usize, sample_rate: f64) -> usize {
    ((sample_rate / 2.0 / top_of(table)).floor() as usize).min(MOST_HARMONICS)
}

/// The table a note at `hz` reads.
pub fn table_of(hz: f64) -> usize {
    let (mut table, mut top) = (0, LOWEST_HZ * EDGE_RATIO);
    while hz >= top && table < TABLES - 1 {
        table += 1;
        top *= EDGE_RATIO;
    }
    table
}

/// The wave tables of one sample rate.
pub(crate) struct Tables {
    t: Vec<f32>,
}

impl Tables {
    pub(crate) fn new(sample_rate: f64) -> Self {
        let sine: Vec<f64> = (0..TABLE_SIZE)
            .map(|j| sin_turns(j as f64 / TABLE_SIZE as f64))
            .collect();
        let mut t = vec![0.0f32; TABLED * TABLES * ROW];
        let mut acc = vec![0.0f64; TABLE_SIZE];
        for wave in 1..WAVES.len() {
            acc.fill(0.0);
            let mut held = 0;
            // From the highest table down: each holds what the one above holds, and more harmonics.
            for table in (0..TABLES).rev() {
                let h = harmonics(table, sample_rate);
                for k in held + 1..=h {
                    let a = harmonic(wave, k);
                    if a != 0.0 {
                        for (i, v) in acc.iter_mut().enumerate() {
                            *v += a * sine[k * i % TABLE_SIZE];
                        }
                    }
                }
                held = held.max(h);
                let row = &mut t[((wave - 1) * TABLES + table) * ROW..][..ROW];
                for (r, &v) in row[1..=TABLE_SIZE].iter_mut().zip(&acc) {
                    *r = v as f32;
                }
                (row[0], row[ROW - 2], row[ROW - 1]) = (row[TABLE_SIZE], row[1], row[2]);
            }
        }
        Self { t }
    }

    /// Wave `wave` of table `table` at `phase` (0 to 1): the sine computed, the others read
    /// with cubic (Catmull-Rom) interpolation.
    #[inline]
    pub(crate) fn read(&self, wave: usize, table: usize, phase: f64) -> f64 {
        if wave == 0 {
            return sin_turns(phase);
        }
        let x = phase * TABLE_SIZE as f64;
        let i = x as usize; // phase is in [0, 1), so i is in 0..TABLE_SIZE
        let f = x - i as f64;
        let r = &self.t[((wave - 1) * TABLES + table) * ROW + i..][..4];
        let [p0, p1, p2, p3] = [r[0], r[1], r[2], r[3]].map(f64::from);
        p1 + 0.5
            * f
            * (p2 - p0
                + f * (2.0 * p0 - 5.0 * p1 + 4.0 * p2 - p3 + f * (3.0 * (p1 - p2) + p3 - p0)))
    }
}

#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) enum Stage {
    Attack,
    Decay,
    Sustain,
    Release,
    Done,
}

/// The envelope's lengths in samples (its sustain level glides apart, see [`Synth`]).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Shape {
    pub(crate) attack: usize,
    pub(crate) decay: usize,
    pub(crate) release: usize,
}

impl Shape {
    /// The length of stage `stage` as a line's divisor: the release's line ends one sample
    /// before its last, which is its end point exactly (numpy's linspace).
    fn len(&self, stage: Stage) -> usize {
        match stage {
            Stage::Attack => self.attack,
            Stage::Decay => self.decay,
            Stage::Release => self.release.saturating_sub(1),
            Stage::Sustain | Stage::Done => 0,
        }
    }
}

/// One note's envelope, a sample at a time (signal-core's adsr law).
#[derive(Clone, Copy, Debug, PartialEq)]
pub(crate) struct Envelope {
    stage: Stage,
    /// The sample within the stage.
    j: usize,
    /// The level the release starts from.
    from: f64,
    /// The stage's line: the level it starts from and its length (the shape's, or what was
    /// left of it when a time control moved during the stage).
    start: f64,
    len: usize,
    level: f64,
}

impl Envelope {
    pub(crate) fn new(s: &Shape) -> Self {
        Self {
            stage: Stage::Attack,
            j: 0,
            from: 0.0,
            start: 0.0,
            len: s.attack,
            level: 0.0,
        }
    }

    /// The note is let go: a straight line from where it is to 0. A note let go before it
    /// sounded is done at once (its release would be silence).
    pub(crate) fn release(&mut self, s: &Shape) {
        if self.level == 0.0 {
            self.stage = Stage::Done;
        } else if self.stage != Stage::Done {
            (self.stage, self.j, self.from) = (Stage::Release, 0, self.level);
            (self.start, self.len) = (self.level, s.len(Stage::Release));
        }
    }

    pub(crate) fn done(&self) -> bool {
        self.stage == Stage::Done
    }

    /// A time control moved (the shape `s` holds the new times): a note in the stage it sets goes
    /// on from the level it has now, at the slope of a whole stage of the new time, so the rest of
    /// the stage takes the share of the new time that the rest of its way is of the whole way.
    /// `sustain` is the sustain level now (the decay's end).
    pub(crate) fn retime(&mut self, stage: Stage, s: &Shape, sustain: f64) {
        if self.stage != stage {
            return;
        }
        let whole = s.len(stage);
        if self.j == 0 {
            self.len = whole; // nothing of the stage has sounded yet
            return;
        }
        let (first, end) = match stage {
            Stage::Attack => (0.0, 1.0),
            Stage::Decay => (1.0, sustain),
            _ => (self.from, 0.0),
        };
        let way = (end - first).abs();
        let left = if way > 0.0 {
            (end - self.level).abs() / way
        } else {
            self.len.saturating_sub(self.j) as f64 / self.len.max(1) as f64
        };
        // The line starts from the level just sounded, so its next sample is its second.
        let n = ((left * whole as f64).ceil() as usize).max(1);
        (self.start, self.len, self.j) = (self.level, n, 1);
    }

    /// The next sample: numpy's linspace(start, stop, n) is `j · ((stop - start) / div) + start`.
    /// `sustain` is the sustain level for this sample (it glides when the control moves).
    #[inline]
    pub(crate) fn next(&mut self, s: &Shape, sustain: f64) -> f64 {
        let line = |j: usize, start: f64, stop: f64, div: usize| {
            j as f64 * ((stop - start) / div as f64) + start
        };
        loop {
            let v = match self.stage {
                Stage::Attack if self.j < self.len => line(self.j, self.start, 1.0, self.len),
                Stage::Attack => {
                    (self.stage, self.j, self.start) = (Stage::Decay, 0, 1.0);
                    self.len = s.len(Stage::Decay);
                    continue;
                }
                Stage::Decay if self.j < self.len => line(self.j, self.start, sustain, self.len),
                Stage::Decay => {
                    (self.stage, self.j) = (Stage::Sustain, 0);
                    continue;
                }
                Stage::Sustain => sustain,
                Stage::Release if self.j < self.len => line(self.j, self.start, 0.0, self.len),
                Stage::Release if self.j == self.len => 0.0, // the end point, exactly
                Stage::Release | Stage::Done => {
                    self.stage = Stage::Done;
                    0.0
                }
            };
            self.j += 1;
            self.level = v;
            return v;
        }
    }
}

#[derive(Clone, Copy, Debug)]
struct Voice {
    hz: f64,
    phase: f64,
    step: f64,
    table: usize,
    env: Envelope,
    held: bool,
    /// 1, or gliding to 0 when a newer note took this one's place.
    kill: Glide,
    active: bool,
    /// Not yet sounded (for the reading of when the newest note began).
    fresh: bool,
    order: u64,
}

impl Voice {
    fn sounding(&self) -> bool {
        self.active && self.kill.target() != 0.0 && !self.env.done()
    }
}

/// The synth block's sound.
pub(crate) struct Synth {
    tables: Box<Tables>,
    voices: [Voice; VOICES],
    sample_rate: f64,
    glide: u32,
    /// The wave, and the wave a change crossfades from (`mix` glides from 0 to 1).
    wave: usize,
    from: usize,
    mix: Glide,
    shape: Shape,
    /// The sustain level, gliding over 5 ms when the control moves.
    sustain: Glide,
    pub(crate) level: Glide,
    pub(crate) filter: Filter,
    /// The engine frame on which the newest note began to sound (0: none yet).
    pub(crate) started: u64,
    count: u64,
}

impl Synth {
    pub(crate) fn new(sample_rate: u32, glide: u32) -> Result<Self, MixError> {
        let sr = f64::from(sample_rate);
        let shape = Shape {
            attack: 1,
            decay: 1,
            release: 1,
        };
        let idle = Voice {
            hz: 0.0,
            phase: 0.0,
            step: 0.0,
            table: 0,
            env: Envelope::new(&shape),
            held: false,
            kill: Glide::new(1.0, glide),
            active: false,
            fresh: false,
            order: 0,
        };
        Ok(Self {
            tables: Box::new(Tables::new(sr)),
            voices: [idle; VOICES],
            sample_rate: sr,
            glide,
            wave: 1,
            from: 1,
            mix: Glide::new(1.0, glide),
            shape,
            sustain: Glide::new(1.0, glide),
            level: Glide::new(0.0, glide),
            filter: Filter::new(sample_rate, glide)?,
            started: 0,
            count: 0,
        })
    }

    /// Samples in `seconds` (signal-core's rule: truncated).
    fn samples(&self, seconds: f64) -> usize {
        (seconds * self.sample_rate) as usize
    }

    /// Sets one of the synth's own controls (`snap`: the block was added in this frame).
    pub(crate) fn set(&mut self, control: Control, v: f64, snap: bool) -> bool {
        match control {
            Control::NoteOn => self.note_on(v),
            Control::NoteOff => self.note_off(v),
            Control::Wave => {
                let w = v as usize;
                if w != self.wave {
                    (self.from, self.wave) = (self.wave, w);
                    if snap {
                        self.mix.reset(1.0);
                    } else {
                        self.mix.reset(0.0);
                        self.mix.set(1.0);
                    }
                }
            }
            Control::Sustain if snap => self.sustain.reset(v),
            Control::Sustain => self.sustain.set(v),
            Control::Attack => self.retime(Stage::Attack, v),
            Control::Decay => self.retime(Stage::Decay, v),
            Control::Release => self.retime(Stage::Release, v),
            _ => return false,
        }
        true
    }

    /// A new time for `stage`: notes in that stage go on from where they are (see [`Envelope::retime`]).
    fn retime(&mut self, stage: Stage, seconds: f64) {
        let n = self.samples(seconds);
        let len = match stage {
            Stage::Attack => &mut self.shape.attack,
            Stage::Decay => &mut self.shape.decay,
            _ => &mut self.shape.release,
        };
        if *len == n {
            return;
        }
        *len = n;
        let (shape, sustain) = (self.shape, self.sustain.target());
        for v in self.voices.iter_mut().filter(|v| v.active) {
            v.env.retime(stage, &shape, sustain);
        }
    }

    fn note_on(&mut self, hz: f64) {
        // A note at or above the Nyquist limit cannot sound (and its table is silent).
        if hz <= 0.0 || hz >= self.sample_rate / 2.0 {
            return;
        }
        self.note_off(hz);
        let sounding = self.voices.iter().filter(|v| v.sounding()).count();
        if sounding >= NOTES {
            // The oldest note let go makes room; a held one only when all eight are held.
            if let Some(oldest) = self
                .voices
                .iter_mut()
                .filter(|v| v.sounding())
                .min_by_key(|v| (v.held, v.order))
            {
                oldest.kill.set(0.0);
            }
        }
        let at = match self.voices.iter().position(|v| !v.active) {
            Some(i) => i,
            None => return, // more than eight notes inside 5 ms: this one is left out
        };
        self.count += 1;
        self.voices[at] = Voice {
            hz,
            phase: 0.0,
            step: hz / self.sample_rate,
            table: table_of(hz),
            env: Envelope::new(&self.shape),
            held: true,
            kill: Glide::new(1.0, self.glide),
            active: true,
            fresh: true,
            order: self.count,
        };
    }

    fn note_off(&mut self, hz: f64) {
        for v in self
            .voices
            .iter_mut()
            .filter(|v| v.active && v.held && (hz == 0.0 || v.hz == hz))
        {
            v.held = false;
            v.env.release(&self.shape);
        }
    }

    /// Silences every note at once (the block is off and at rest: nothing is heard).
    pub(crate) fn hush(&mut self) {
        self.voices.iter_mut().for_each(|v| v.active = false);
    }

    /// Renders into `out` (interleaved stereo, overwritten), the block starting at engine frame `frame`.
    pub(crate) fn render(&mut self, out: &mut [f64], frame: u64) -> Result<(), MixError> {
        let len = out.len() / CHANNELS;
        out.fill(0.0);
        // The wave crossfade and the sustain level, the same for every voice: once per frame.
        let mut mix = [1.0f64; crate::engine::BLOCK];
        let blend = !self.mix.rests_at(1.0);
        if blend {
            mix[..len]
                .iter_mut()
                .for_each(|g| *g = self.mix.next_value());
        }
        let mut sustain = [0.0f64; crate::engine::BLOCK];
        sustain[..len]
            .iter_mut()
            .for_each(|s| *s = self.sustain.next_value());
        let (tables, shape, wave, from) = (&*self.tables, self.shape, self.wave, self.from);
        for v in self.voices.iter_mut().filter(|v| v.active) {
            if v.fresh {
                (self.started, v.fresh) = (frame, false);
            }
            for ((o, &g), &sus) in out
                .chunks_exact_mut(CHANNELS)
                .zip(&mix[..len])
                .zip(&sustain[..len])
            {
                let mut s = tables.read(wave, v.table, v.phase);
                if blend && g < 1.0 {
                    s = g * s + (1.0 - g) * tables.read(from, v.table, v.phase);
                }
                o[0] += s * v.env.next(&shape, sus) * v.kill.next_value() * NOTE_GAIN;
                v.phase += v.step;
                if v.phase >= 1.0 {
                    v.phase -= 1.0;
                }
            }
            if v.env.done() || v.kill.rests_at(0.0) {
                v.active = false;
            }
        }
        for o in out.chunks_exact_mut(CHANNELS) {
            o[1] = o[0];
        }
        self.filter.process(out)?;
        for o in out.chunks_exact_mut(CHANNELS) {
            let g = self.level.next_value();
            o[0] *= g;
            o[1] *= g;
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_envelope_is_signal_cores_adsr_sample_for_sample() {
        let sr = 48_000;
        let (a, d, s, r) = (0.01, 0.2, 0.6, 0.3);
        let shape = Shape {
            attack: (a * 48_000.0) as usize,
            decay: (d * 48_000.0) as usize,
            release: (r * 48_000.0) as usize,
        };
        let n = 30_000;
        let want = signal_core::adsr(n, sr, a, d, s, r).unwrap();
        let held = n - shape.release;
        let mut env = Envelope::new(&shape);
        let got: Vec<f64> = (0..n)
            .map(|i| {
                if i == held {
                    env.release(&shape);
                }
                env.next(&shape, s)
            })
            .collect();
        assert_eq!(got, want);
        assert!(!env.done() && env.next(&shape, s) == 0.0 && env.done());
    }

    #[test]
    fn every_table_stays_under_the_nyquist_limit() {
        assert!((EDGE_RATIO.powi(TABLES_PER_OCTAVE as i32) - 2.0).abs() < 1e-15);
        for sr in [44_100.0, 48_000.0, 96_000.0] {
            for table in 0..TABLES {
                let top = top_of(table);
                let h = harmonics(table, sr);
                assert!(h as f64 * top <= sr / 2.0);
                assert!(h == MOST_HARMONICS || (h + 1) as f64 * top > sr / 2.0);
            }
        }
        let h0 = harmonics(0, 48_000.0);
        assert_eq!(
            (h0, harmonics(39, 48_000.0), harmonics(40, 48_000.0)),
            (640, 1, 0)
        );
        assert_eq!(
            (
                table_of(10.0),
                table_of(23.78),
                table_of(23.79),
                table_of(40.0),
                table_of(1e5)
            ),
            (0, 0, 1, 4, TABLES - 1)
        );
        // The saw table of the first quarter octave at 48 kHz is its first 640 harmonics.
        let t = Tables::new(48_000.0);
        let x = 0.123;
        let want_at = |p: f64| -> f64 {
            (1..=h0)
                .map(|k| harmonic(1, k) * (std::f64::consts::TAU * k as f64 * p).sin())
                .sum()
        };
        let phase = (x * TABLE_SIZE as f64).round() / TABLE_SIZE as f64;
        assert!(
            (t.read(1, 0, phase) - want_at(phase)).abs() < 1e-6,
            "{}",
            want_at(x)
        );
    }

    #[test]
    fn every_keys_table_holds_every_harmonic_below_84_percent_of_the_nyquist_limit() {
        // So no key just above a table's edge sounds duller than the key just below it: every
        // key from 32.7 Hz (24, the keyboard's lowest) at 44.1 and 48 kHz.
        for sr in [44_100.0, 48_000.0] {
            for key in 24..=127 {
                let hz = 440.0 * 2f64.powf((f64::from(key) - 69.0) / 12.0);
                if hz >= sr / 2.0 {
                    continue;
                }
                let h = harmonics(table_of(hz), sr);
                assert!(
                    (h + 1) as f64 * hz > 0.84 * sr / 2.0,
                    "key {key} at {sr} Hz: its table stops at harmonic {h}, {:.0} Hz",
                    h as f64 * hz
                );
            }
        }
    }

    #[test]
    fn a_ninth_note_takes_the_oldest_let_go_first_and_a_held_one_only_when_all_eight_are_held() {
        let taken = |s: &Synth| -> Vec<f64> {
            s.voices
                .iter()
                .filter(|v| v.active && v.kill.target() == 0.0)
                .map(|v| v.hz)
                .collect()
        };
        // A note held throughout, then eight short notes with a long release: when the eighth
        // starts, eight sound (the held one and seven let go), and the first let go makes room.
        let mut s = Synth::new(48_000, 240).unwrap();
        let mut out = [0.0; 2 * 64];
        assert!(s.set(Control::Release, 4.0, false));
        s.set(Control::NoteOn, 220.0, false);
        for i in 0..8 {
            let hz = 300.0 + 10.0 * f64::from(i);
            s.set(Control::NoteOn, hz, false);
            s.render(&mut out, 0).unwrap(); // it sounds a little before it is let go
            s.set(Control::NoteOff, hz, false);
        }
        assert_eq!(taken(&s), [300.0]);
        // A note let go before it sounded made room as it started (as the page does), then is
        // silence and holds no place: seven sound, so the next note takes none.
        s.set(Control::NoteOn, 500.0, false);
        s.set(Control::NoteOff, 500.0, false);
        s.set(Control::NoteOn, 600.0, false);
        assert_eq!(taken(&s), [300.0, 310.0]);
        // Eight held: a ninth takes the oldest held.
        let mut s = Synth::new(48_000, 240).unwrap();
        for i in 0..9 {
            s.set(Control::NoteOn, 300.0 + 10.0 * f64::from(i), false);
        }
        assert_eq!(taken(&s), [300.0]);
    }
}
