// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The Rig's batches, run through the real engine (the WebAssembly module in
// Node, driven as the audio thread drives it): nothing is refused and nothing
// clicks. The steps play as one continuous render, and each is measured from
// 64 frames before its frame, as tests/no_click.rs does, so a cut on the
// frame itself is seen; a hard cut and an add without `start` must be flagged.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { Rig } from '../js/rig.js';
import { CONTROLS, DEFAULT_LIMITS } from '../js/table.js';
import { clicks } from './measure.mjs';
import { instance } from './wasm.mjs';

const STEP = 12800; // frames between steps: not a whole number of cycles of 440 Hz or 1 kHz
const largestPeak = (/** @type {Float32Array} */ x) => x.reduce((m, v) => Math.max(m, Math.abs(v)), 0);

/** Sends a rig's batches with control ids, as host.js does. */
function engineFor(e) {
  return { layout: e.layout, glideFrames: e.glideFrames, send: (batch, o) => e.send(batch.map((m) => ({ ...m, control: CONTROLS[m.control].id })), o) };
}

/** An engine and its Rig at 48 kHz with the default limits, with two tones (440 Hz and 1 kHz at `level`), each through a gain. */
function setup(level = 0.4) {
  const e = instance(48000, DEFAULT_LIMITS);
  const rig = new Rig(engineFor(e));
  const t1 = rig.add('tone', { controls: { freq: 440, level } });
  const t2 = rig.add('tone', { controls: { freq: 1000, level } });
  return { e, rig, t1, t2, g1: rig.add('gain', { a: t1 }), g2: rig.add('gain', { a: t2 }) };
}

/**
 * Plays `steps` one after the other, STEP frames apart, as one continuous
 * render after a lead-in of `lead` frames, and measures each across its frame
 * (counted from the start of this render).
 * @param {ReturnType<typeof instance>} e
 * @param {[string, () => unknown][]} steps
 * @param {number} [lead] A multiple of 128.
 */
function play(e, steps, lead = STEP) {
  const parts = [e.render(lead)];
  const at = [];
  for (const [, act] of steps) {
    at.push(lead + at.length * STEP);
    act();
    parts.push(e.render(STEP));
  }
  const out = new Float32Array(2 * (lead + steps.length * STEP));
  parts.reduce((o, p) => (out.set(p, o), o + p.length), 0);
  return clicks(out, at.map((frame) => ({ frame })), e.glideFrames).map((c, i) => ({ what: steps[i][0], ...c }));
}

/** Logs each step and asserts that none clicks. */
function noClick(results) {
  for (const { what, frame, jump, own, bound } of results) {
    console.log(`${what} (frame ${frame}): largest jump ${jump.toFixed(5)}, own step ${own.toFixed(5)}, bound ${bound.toFixed(5)}`);
    assert.ok(jump <= bound, `${what}: ${jump} > ${bound}`);
  }
}

test('add, insert, switch off and remove through the Rig make no click', () => {
  const { e, rig, t1: tone, g1: gain } = setup(0.5);
  rig.connect(0, 'in_a', gain); // before the first frame: nothing sounds yet
  noClick(play(e, [
    ['insert a split after the tone', () => rig.insert('split', tone)],
    ['switch the split off', () => rig.switch(rig.readers(tone)[0][0], false)],
    ['insert a limiter after the gain', () => rig.insert('limiter', gain)],
    ['remove the split', () => rig.remove(rig.inputs(gain)[0])],
    ['remove the limiter', () => rig.remove(rig.inputs(0)[0])],
    ['switch the tone off', () => rig.switch(tone, false)],
    ['switch the tone on', () => rig.switch(tone, true)],
  ]));
  assert.equal(e.x.eng_refused(), 0);
  assert.equal(e.rejected, 0);
  // The rig's copy and the engine agree on what is present: the output reads the gain, which reads the tone.
  assert.deepEqual([rig.inputs(0)[0], rig.inputs(gain)[0]], [gain, tone]);
  assert.throws(() => rig.remove(0), /cannot be removed/);
});

test('a channel strip (split, filter, a gain of +3 dB, a level) added after a tone, worked and removed through the Rig makes no click', () => {
  const { e, rig, t1: tone, g1: gain } = setup(0.5);
  rig.connect(0, 'in_a', gain); // before the first frame: nothing sounds yet
  let [eq, filter, trim, level] = [-1, -1, -1, -1];
  noClick(play(e, [
    ['insert a split after the tone', () => (eq = rig.insert('split', tone))],
    ['insert a filter after the split', () => (filter = rig.insert('filter', eq))],
    ['insert a gain of +3 dB after the filter', () => (trim = rig.insert('gain', filter, { gain: 10 ** (3 / 20) }))],
    ['insert a level of 0.8 after that', () => (level = rig.insert('gain', trim, { gain: 0.8 }))],
    ['kill the low band', () => rig.set(eq, 'kill_low', 1)],
    ['turn the filter to a low-pass at 2.5 kHz', () => rig.set(filter, 'filter', -0.3)],
    ['drag it across the middle', () => rig.set(filter, 'filter', 0.02)],
    ['switch the filter off', () => rig.switch(filter, false)],
    ['switch it on again', () => rig.switch(filter, true)],
    ['remove the level', () => rig.remove(level)],
    ['remove the gain', () => rig.remove(trim)],
    ['remove the filter', () => rig.remove(filter)],
    ['remove the split', () => rig.remove(eq)],
  ]));
  assert.equal(e.x.eng_refused(), 0);
  assert.equal(e.rejected, 0);
  assert.deepEqual([rig.inputs(0)[0], rig.inputs(gain)[0]], [gain, tone]);
  assert.ok([eq, filter, trim, level].every((b) => !rig.blocks[b].present));
});

test('an effects unit inserted after a tone, engaged, switched between its effects, given another tempo, switched off and removed through the Rig makes no click', () => {
  const { e, rig, t1: tone, g1: gain } = setup(0.5);
  rig.connect(0, 'in_a', gain); // before the first frame: nothing sounds yet
  let fx = -1;
  noClick(play(e, [
    ['insert an effects unit after the gain', () => (fx = rig.insert('fx', gain))],
    ['engage its echo (half a beat at 120 BPM)', () => rig.set(fx, 'engage', 1)],
    ['the echo comes back', () => {}],
    ['three quarters of a beat', () => rig.set(fx, 'beats', 0.75)],
    ['the desk at 128 BPM', () => rig.set(0, 'tempo', 128)],
    ['switch to the reverb', () => rig.set(fx, 'effect', 1)],
    ['amount 1', () => rig.set(fx, 'amount', 1)],
    ['switch to the flanger', () => rig.set(fx, 'effect', 2)],
    ['a quarter beat', () => rig.set(fx, 'beats', 0.25)],
    ['switch it off', () => rig.switch(fx, false)],
    ['switch it on again', () => rig.switch(fx, true)],
    ['take it out', () => rig.set(fx, 'engage', 0)],
    ['remove it', () => rig.remove(fx)],
  ]));
  assert.equal(e.x.eng_refused(), 0);
  assert.equal(e.rejected, 0);
  assert.deepEqual(rig.inputs(0)[0], gain);
  assert.ok(!rig.blocks[fx].present);
});

test('blocks added between two sounding tones, where the output heard one, and removed again make no click', () => {
  const { e, rig, t2, g1, g2 } = setup();
  rig.connect(0, 'in_a', g1);
  let xf = -1;
  let mix = -1;
  noClick(play(e, [
    ['add a crossfader at x = 0 from the first gain and the second', () => (xf = rig.add('crossfader', { a: g1, b: g2, controls: { x: 0 }, into: [[0, 'in_a']] }))],
    ['move it to the middle', () => rig.set(xf, 'x', 0.5)],
    ['remove it: the output takes both its inputs', () => rig.remove(xf)],
    ['switch the second tone off', () => rig.switch(t2, false)],
    ['take it off the output while it is silent', () => rig.connect(0, 'in_b', -1)],
    ['switch the second tone on, unheard', () => rig.switch(t2, true)],
    ['add a two-way gain from the first gain and the second', () => (mix = rig.add('gain', { a: g1, b: g2, into: [[0, 'in_a']] }))],
    ['remove it: the output takes both its inputs', () => rig.remove(mix)],
  ]));
  assert.equal(e.x.eng_refused(), 0);
  assert.equal(e.rejected, 0);
  assert.deepEqual(rig.inputs(0), [g1, g2]);
});

test('a block added between two sources that the output summed on its two ports makes no click', () => {
  const { e, rig, g1, g2 } = setup();
  rig.connect(0, 'in_a', g1);
  rig.connect(0, 'in_b', g2); // before the first frame: nothing sounds yet
  /** @type {[number, 'in_a' | 'in_b'][]} */
  const both = [[0, 'in_a'], [0, 'in_b']];
  let xf = -1;
  let mix = -1;
  /** @type {number[][]} */
  const heard = [];
  noClick(play(e, [
    ['add a crossfader in the middle on both ports of the output', () => heard.push(rig.inputs((xf = rig.add('crossfader', { a: g1, b: g2, controls: { x: 0.5 }, into: both })) && 0))],
    ['remove it: the output takes both its inputs', () => rig.remove(xf)],
    ['add a two-way gain on both ports of the output', () => heard.push(rig.inputs((mix = rig.add('gain', { a: g1, b: g2, into: both })) && 0))],
    ['remove it', () => rig.remove(mix)],
  ], 6016)); // both adds land where the two tones sum to about 0.7, so that sounding them twice would be a jump
  // Each starts from a plus b, which the output heard, so one port takes it and the other is cleared.
  assert.deepEqual(heard, [[xf, -1], [mix, -1]]);
  assert.equal(e.x.eng_refused(), 0);
  assert.equal(e.rejected, 0);
  assert.deepEqual(rig.inputs(0), [g1, g2]);
});

test('a reader given with both ports hears the block once, and a crossfader cannot be given both', () => {
  const { e, rig, g1, g2 } = setup();
  rig.connect(0, 'in_a', g1); // in_b reads nothing; before the first frame: nothing sounds yet
  /** @type {[number, 'in_a' | 'in_b'][]} */
  const both = [[0, 'in_a'], [0, 'in_b']];
  let gain = -1;
  /** @type {number[][]} */
  const heard = [];
  noClick(play(e, [
    ['add a gain after the first on both ports of the output, where in_b heard nothing', () => heard.push(rig.inputs((gain = rig.add('gain', { a: g1, into: both })) && 0))],
    ['remove it', () => rig.remove(gain)],
  ], 6016));
  assert.deepEqual(heard, [[gain, -1]]); // once, not on both ports: that would sound the tone twice
  assert.deepEqual(rig.inputs(0), [g1, -1]);
  // A crossfader weighs its inputs: no block on one port, with the other cleared, gives what it heard.
  const xf = rig.add('crossfader', { a: g1, b: g2, controls: { x: 1 } });
  const free = rig.free('gain');
  assert.throws(() => rig.add('gain', { a: g1, b: g2, into: [[xf, 'in_a'], [xf, 'in_b']] }), new RegExp(`block ${xf} weighs its two inputs`));
  assert.deepEqual([rig.inputs(xf), rig.free('gain')], [[g1, g2], free]); // nothing was sent or recorded
  e.render(1280);
  assert.equal(e.x.eng_refused(), 0);
  assert.equal(e.rejected, 0);
});

test('Rig operations sent at once on the same blocks take effect in the order they were sent', () => {
  const { e, rig, g1: gain } = setup(0.5);
  rig.connect(0, 'in_a', gain);
  let split = -1;
  let swap = -1;
  noClick(play(e, [
    ['insert a split after the gain', () => (split = rig.insert('split', gain))],
    ['remove the split and at once put a gain in its place', () => {
      rig.remove(split); // its reader is rewired one glide later
      swap = rig.add('gain', { a: gain, into: [[0, 'in_a']] });
    }],
    ['remove that gain and at once add a gain again: the same block', () => {
      rig.remove(swap);
      assert.equal(rig.add('gain', { a: gain, into: [[0, 'in_a']] }), swap);
    }],
  ]));
  assert.equal(e.x.eng_refused(), 0);
  assert.equal(e.rejected, 0);
  assert.deepEqual(rig.inputs(0), [swap, -1]);
  // The engine reads what the Rig says: silencing the gain put in place silences the output.
  rig.set(swap, 'gain', 0);
  e.render(1280);
  assert.equal(largestPeak(e.render(4800)), 0);
});

test('a batch committed for an engine frame is recorded at once and lands on that frame', () => {
  const { e, rig, g1: gain } = setup(0.5);
  rig.connect(0, 'in_a', gain);
  e.render(2560);
  const at = e.x.eng_frame() + 4800;
  rig.commit([{ frame: 0, block: gain, control: 'gain', value: 0 }], { at });
  assert.equal(rig.value(gain, 'gain'), 0, 'recorded at once');
  const before = e.render(4736); // to 64 frames before `at`
  assert.ok(largestPeak(before.subarray(-256)) > 0.1, 'the tone is heard until the frame');
  e.render(1280); // the frame and the gain's glide to 0
  assert.equal(largestPeak(e.render(2560)), 0, 'silent after it');
  assert.equal(e.x.eng_refused(), 0);
  assert.equal(e.rejected, 0);
});

test('the measure across the frame flags a hard cut and an add without start', () => {
  const { e, rig, g1, g2 } = setup();
  rig.connect(0, 'in_a', g1);
  const xf = rig.free('crossfader');
  const batch = (/** @type {[number, string, number][]} */ list) => e.send(list.map(([block, c, value]) => ({ frame: 0, block, control: CONTROLS[c].id, value })), { relative: true });
  const results = play(e, [
    // What Rig.add sent before `start`: the crossfader starts from a plus b although the output heard only a.
    ['a crossfader added without start', () => batch([[xf, 'present', 1], [xf, 'in_a', g1], [xf, 'in_b', g2], [xf, 'x', 0], [0, 'in_a', xf]])],
    ['a hard cut: the output stops reading it at once', () => batch([[0, 'in_a', -1]])],
  ]);
  for (const { what, jump, bound } of results) {
    console.log(`${what}: largest jump ${jump.toFixed(4)}, ${(jump / bound).toFixed(1)} times the bound`);
    assert.ok(jump > 2 * bound, `${what}: ${jump} is not flagged`);
  }
});

test('a block that passes two inputs is removed only into readers that can take both', () => {
  const { e, rig, t1, t2 } = setup();
  const sum = rig.add('gain', { a: t1, b: t2, into: [[0, 'in_a']] });
  const xf = rig.add('crossfader', { a: sum, b: t1 });
  assert.throws(() => rig.remove(sum), new RegExp(`block ${xf} can take only one`)); // a crossfader weighs its inputs
  rig.remove(xf); // nothing reads it
  rig.connect(0, 'in_b', t1);
  assert.throws(() => rig.remove(sum), /free its in_b first/);
  rig.connect(0, 'in_b', -1);
  e.render(1280);
  const batch = rig.remove(sum);
  const g = e.glideFrames;
  assert.deepEqual(batch.map((m) => [m.frame, m.block, m.control, m.value]), [[0, sum, 'on', 0], [g, 0, 'in_a', t1], [g, 0, 'in_b', t2], [g, sum, 'present', 0]]);
  e.render(1280);
  assert.equal(e.x.eng_refused(), 0);
  assert.deepEqual(rig.inputs(0), [t1, t2]);
  assert.throws(() => { for (;;) rig.add('tone'); }, /no free tone/);
});

test('a looper is added from silence, never given `start`, and removed into nothing: its readers do not take its inputs, which would sound them twice', () => {
  const { e, rig, t1: tone } = setup(0.5);
  rig.connect(0, 'in_a', tone); // the output hears the tone
  e.send([{ block: 0, control: CONTROLS.tempo.id, value: 300 }]); // a bar is 0.8 s, 38 400 frames
  /** @type {number} */
  let looper = -1;
  const results = play(e, [
    ["add a looper on the tone, heard on the output's free port", () => {
      looper = rig.add('looper', { a: tone, into: [[0, 'in_b']], controls: { play: 1, level: 1 } });
      for (let k = 0; k < 4; k++) assert.equal(e.x.eng_reserve_layer(looper, 48000), 1);
    }],
    ['record a bar', () => rig.set(looper, 'record', 1)],
    ...Array.from({ length: 8 }, (_, i) => /** @type {[string, () => void]} */ ([`the loop plays (${i + 1})`, () => {}])),
    ['switch the looper off', () => rig.switch(looper, false)],
    ['switch it on', () => rig.switch(looper, true)],
    ['remove the looper', () => rig.remove(looper)],
  ]);
  noClick(results);
  assert.equal(e.x.eng_refused(), 0);
  assert.equal(e.rejected, 0, 'no `start` for a looper');
  assert.deepEqual(rig.inputs(0), [tone, -1], 'the output does not take the tone a second time');
  // After the removal the output is the tone once: its peak is the tone's 0.5, not 1.
  const after = e.render(12800);
  assert.ok(Math.abs(largestPeak(after) - 0.5) < 1e-3, `peak ${largestPeak(after)}`);
});
