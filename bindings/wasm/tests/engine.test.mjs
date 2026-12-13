// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The WebAssembly module and the page's tables agree with the engine.
import assert from 'node:assert/strict';
import { readFileSync, readdirSync } from 'node:fs';
import { test } from 'node:test';
import { BLOCK, CHUNK_SAMPLES, CONTROLS, DEFAULT_LIMITS, GLIDE_SECONDS, KINDS, LIMIT_KEYS, READING_STRIDE, limitArgs } from '../js/table.js';
import { Engine, pcm16, quantize, toEvent } from '../js/host.js';
import { bytes, instance, module } from './wasm.mjs';

test('the module has no imports and only plain exports', () => {
  assert.equal(WebAssembly.Module.imports(module).length, 0);
  const names = WebAssembly.Module.exports(module).map((e) => e.name);
  assert.ok(names.includes('memory') && names.every((n) => n === 'memory' || n.startsWith('eng_')), names.join(' '));
  console.log(`engine: ${bytes.length} bytes, ${names.length} exports`);
});

test('the table agrees with the engine', () => {
  const e = instance(48000, DEFAULT_LIMITS);
  const x = e.x;
  assert.equal(x.eng_chunk_len(), CHUNK_SAMPLES);
  assert.equal(e.glideFrames, Math.round(48000 * GLIDE_SECONDS));
  assert.equal(x.eng_readings_len(), 1 + READING_STRIDE * x.eng_blocks());
  // The layout: the output, then each kind as many times as the limits say.
  const want = ['output'];
  for (const [kind, key] of [['deck', 'decks'], ['tone', 'tones'], ['gain', 'gains'], ['split', 'splits'], ['crossfader', 'crossfaders'], ['limiter', 'limiters'], ['filter', 'filters'], ['pads', 'pads'], ['drums', 'drums'], ['synth', 'synths'], ['fx', 'fx'], ['looper', 'loopers']]) {
    for (let i = 0; i < DEFAULT_LIMITS[key]; i++) want.push(kind);
  }
  assert.deepEqual(e.layout, want);
  assert.deepEqual(Object.values(CONTROLS).map((c) => c.id), Object.keys(CONTROLS).map((_, i) => i));
  assert.deepEqual(Object.values(KINDS).map((k) => k.id), Object.keys(KINDS).map((_, i) => i));
  assert.equal(BLOCK, 128);
  // Every control the table names is accepted at its default by a block of its kind, and refused out of range.
  const first = Object.fromEntries(e.layout.map((k, i) => [k, i]).reverse());
  for (const [name, c] of Object.entries(CONTROLS)) {
    for (const kind of c.kinds) {
      assert.equal(x.eng_event(1e6, first[kind], c.id, c.default), 1, `${name} on ${kind}`);
      assert.equal(x.eng_event(1e6, first[kind], c.id, c.max + 1), 0, `${name} above its range`);
    }
  }
  assert.deepEqual(toEvent({ block: 3, control: 'rate', value: 1.08 }), [0, 3, CONTROLS.rate.id, 1.08]);
  assert.throws(() => toEvent({ block: 3, control: 'speed', value: 1 }), /unknown control/);
});

test("limitArgs gives eng_init every limit in its place, so that no caller lists them by hand", () => {
  // A different count for each kind: the layout shows where each one went.
  const limits = Object.fromEntries(LIMIT_KEYS.map((key, i) => [key, i < 12 ? (i % 3) + 1 : DEFAULT_LIMITS[key]]));
  const e = instance(48000, limits);
  const counts = Object.keys(KINDS).slice(1).map((kind) => e.layout.filter((k) => k === kind).length);
  assert.deepEqual(counts, LIMIT_KEYS.slice(0, 12).map((key) => limits[key]));
  assert.deepEqual(limitArgs({ decks: 1, trackSamples: 7 }), [1, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 0, 7, 0, 0]);
  // A looper's reading ends with its state: 0 layers with no loop, -1 while its first take waits for the bar.
  const x = e.x;
  const looper = e.layout.indexOf('looper');
  for (let k = 0; k < 4; k++) assert.equal(x.eng_reserve_layer(looper, 100000), 1);
  const state = () => new Float64Array(x.memory.buffer, x.eng_readings(), x.eng_readings_len())[1 + READING_STRIDE * looper + 8];
  x.eng_event(0, looper, CONTROLS.present.id, 1);
  x.eng_render(128);
  const before = state();
  x.eng_event(x.eng_frame(), looper, CONTROLS.record.id, 1);
  x.eng_render(128);
  assert.deepEqual([before, state()], [0, -1]);
});

test("each message script's description names its blocks where the default limits lay them out", () => {
  const { layout } = instance(48000, DEFAULT_LIMITS);
  const KIND = { output: 'output', decks: 'deck', tones: 'tone', gains: 'gain', splits: 'split', crossfaders: 'crossfader', limiters: 'limiter', filters: 'filter', pads: 'pads', 'drum machine': 'drums', synth: 'synth', 'effects units': 'fx', looper: 'looper' };
  const dir = new URL('../../../tests/scripts/', import.meta.url);
  for (const name of readdirSync(dir).filter((f) => f.endsWith('.json'))) {
    const { description, messages } = JSON.parse(readFileSync(new URL(name, dir), 'utf8'));
    // "Default limits: 0 output, 5-6 tones, ...": each range is the whole run of its kind
    for (const [, from, to = from, words] of (description.match(/Default limits: ([^.]*)/)?.[1] ?? '').matchAll(/(\d+)(?:-(\d+))? ([a-z ]+)/g)) {
      const [a, b, kind] = [+from, +to, KIND[words.trim()]];
      assert.ok(kind, `${name}: "${words}" is no kind`);
      assert.ok(layout.slice(a, b + 1).every((k) => k === kind) && layout[a - 1] !== kind && layout[b + 1] !== kind, `${name}: ${from}-${to} ${words}, but the default limits put ${kind} at ${layout.flatMap((k, i) => (k === kind ? [i] : [])).join(', ')}`);
    }
    // "(block 27)": a block it names is one its messages use
    for (const [, n] of description.matchAll(/block (\d+)/g)) assert.ok(messages.some((m) => m.block === +n), `${name}: names block ${n}, which no message uses`);
  }
});

test('the page rounds to 16 bits exactly as the engine does', () => {
  const { x } = instance(48000, DEFAULT_LIMITS);
  // Every half step from just below -1 to just above 1, special values, and fixed pseudo-random floats.
  const values = [NaN, Infinity, -Infinity, 0, -0, 1, -1, 2, -2, 1e-45, -1e-45, 3.4e38, -3.4e38, 0.1, 1 / 3];
  for (let k = -70000; k <= 70000; k++) values.push(k / 65536);
  let seed = 1;
  for (let i = 0; i < 200000; i++) {
    seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0;
    values.push((seed / 2 ** 32) * 2.2 - 1.1);
  }
  const differ = values.filter((v) => quantize(v) !== x.eng_quantize(v));
  assert.equal(differ.length, 0, `${differ.length} of ${values.length} differ, e.g. ${differ.slice(0, 3)}`);
  assert.deepEqual([...pcm16([new Float32Array([0.5, -1]), new Float32Array([1, 0])])], [16384, 32767, -32768, 0]);
  console.log(`${values.length} values rounded the same`);
});

test('the host holds each block\'s largest peak until it is asked for, and gives the whole level', () => {
  /** @type {any} */
  const port = { postMessage() {}, onmessage: null };
  const engine = new Engine(/** @type {any} */ ({ port }), 'module');
  port.onmessage({ data: { type: 'probe', kinds: [0, 3], glideFrames: 240 } });
  /** A reading of two blocks: block 1's peak and RMS level. @param {number} peak @param {number} rms */
  const reading = (peak, rms) => {
    const v = new Float64Array(1 + 2 * READING_STRIDE);
    v[1 + READING_STRIDE + 4] = peak;
    v[1 + READING_STRIDE + 5] = rms;
    return v;
  };
  // Three readings arrive between two frames of the page; the clip is in the middle one.
  for (const peak of [0.5, 1.3, 0.7]) port.onmessage({ data: { type: 'r', v: reading(peak, 0.25), refused: 0, rejected: 0 } });
  assert.equal(engine.reading(1)?.peak, 0.7, 'the latest reading');
  assert.equal(engine.reading(1)?.rms, 0.25);
  assert.equal(engine.peak(1), 1.3, 'the largest since the last ask');
  assert.equal(engine.peak(1), 1.3, 'asked again before a new reading: the same');
  assert.equal(engine.peak(7), 0, 'a block the readings do not hold');
  port.onmessage({ data: { type: 'r', v: reading(0.4, 0.2), refused: 0, rejected: 0 } });
  assert.equal(engine.peak(1), 0.4, 'the clip was taken: the next reading alone');
});

test('the host gives each band\'s level over all readings since the last take, so a slow page still sees every beat', () => {
  /** @type {any} */
  const port = { postMessage() {}, onmessage: null };
  const engine = new Engine(/** @type {any} */ ({ port }), 'module');
  port.onmessage({ data: { type: 'probe', kinds: [0, 3], glideFrames: 240 } });
  /** A reading of two blocks, block 1's three band levels. @param {number[]} bands */
  const reading = (bands) => {
    const v = new Float64Array(1 + 2 * READING_STRIDE);
    v.set(bands, 1 + READING_STRIDE);
    return v;
  };
  // Four readings between two frames: a beat in the second only. The latest alone would show silence.
  for (const low of [0, 0.4, 0, 0]) port.onmessage({ data: { type: 'r', v: reading([low, 0.1, 0]), refused: 0, rejected: 0 } });
  assert.equal(engine.reading(1)?.low, 0, 'the latest reading misses the beat');
  const m = engine.mean(1);
  assert.ok(Math.abs(m.low - 0.2) < 1e-12 && Math.abs(m.mid - 0.1) < 1e-12 && m.high === 0, `power mean: ${JSON.stringify(m)}`);
  assert.deepEqual(engine.mean(1), m, 'asked again before a new reading: the same');
  assert.equal(engine.peak(1), 0, 'one take serves the peak too');
  assert.deepEqual(engine.mean(7), { low: 0, mid: 0, high: 0 }, 'a block the readings do not hold');
  port.onmessage({ data: { type: 'r', v: reading([0.3, 0, 0]), refused: 0, rejected: 0 } });
  assert.equal(engine.peak(1), 0, 'the peak takes first');
  assert.equal(engine.mean(1).low, 0.3, 'and the mean is the one from that take: the next reading alone');
});

test('Keep key in the WebAssembly build: a tone keeps its pitch at 8 % faster and slower (within 0.5 cent); the plain speed change moves it by the rate', () => {
  const SR = 48000;
  const id = (name) => CONTROLS[name].id;
  /** The frequency of the left channel of interleaved `x` over frames [from, to), from its rising zero crossings. */
  const frequency = (x, from, to) => {
    const at = [];
    for (let i = from + 1; i < to; i++) if (x[2 * i - 2] < 0 && x[2 * i] >= 0) at.push(i - 1 + x[2 * i - 2] / (x[2 * i - 2] - x[2 * i]));
    return ((at.length - 1) / (at.at(-1) - at[0])) * SR;
  };
  for (const [rate, keep] of [[1.08, 1], [0.92, 1], [1.08, 0]]) {
    const e = instance(SR, DEFAULT_LIMITS);
    const x = e.x;
    const deck = e.layout.indexOf('deck');
    const frames = 4 * SR;
    assert.equal(x.eng_load(deck, frames, 2, SR), 1);
    const per = CHUNK_SAMPLES / 2;
    for (let s = 0; s < frames; s += per) {
      const n = Math.min(per, frames - s);
      const pcm = new Int16Array(x.memory.buffer, x.eng_chunk_ptr(), 2 * n);
      for (let i = 0; i < n; i++) pcm[2 * i] = pcm[2 * i + 1] = quantize(0.5 * Math.sin((2 * Math.PI * 440 * (s + i)) / SR));
      assert.equal(x.eng_append(deck, n), 1);
    }
    e.send([
      { block: deck, control: id('present'), value: 1 },
      { block: 0, control: id('in_a'), value: deck },
      { block: deck, control: id('rate'), value: rate },
      { block: deck, control: id('keep'), value: keep },
      { block: deck, control: id('play'), value: 1 },
    ]);
    const out = e.render(128 * 600);
    const f = frequency(out, 24000, 76000);
    const cents = 1200 * Math.log2(f / 440);
    console.log(`rate ${rate}, keep ${keep}: ${f.toFixed(4)} Hz (${cents.toFixed(3)} cents)`);
    assert.ok(Math.abs(cents - (keep ? 0 : 1200 * Math.log2(rate))) < 0.5, `${f} Hz`);
    assert.equal(e.rejected + x.eng_refused(), 0);
  }
});
