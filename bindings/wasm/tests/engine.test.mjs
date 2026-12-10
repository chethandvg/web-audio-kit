// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The WebAssembly module and the page's tables agree with the engine.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { BLOCK, CHUNK_SAMPLES, CONTROLS, DEFAULT_LIMITS, GLIDE_SECONDS, KINDS, READING_STRIDE } from '../js/table.js';
import { pcm16, quantize, toEvent } from '../js/host.js';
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
  for (const [kind, key] of [['deck', 'decks'], ['tone', 'tones'], ['gain', 'gains'], ['split', 'splits'], ['crossfader', 'crossfaders'], ['limiter', 'limiters']]) {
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
