// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The sound part of the device module, with stand-ins for the browser.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { OFFSET_KEY, SETTINGS, askPlayback, capabilities, deviceClass, engineLimits, outputDelay, setOutputOffset, settings, watchSound } from '../js/device.js';
import { CHUNK_SAMPLES } from '../js/table.js';

const memoryStore = () => {
  const m = new Map();
  return { getItem: (k) => m.get(k) ?? null, setItem: (k, v) => m.set(k, String(v)) };
};

test('every row of the settings table has the same keys and sane values', () => {
  const keys = Object.keys(SETTINGS.standard).sort();
  for (const [name, row] of Object.entries(SETTINGS)) {
    assert.deepEqual(Object.keys(row).sort(), keys, name);
    assert.ok(row.chunkSamples <= CHUNK_SAMPLES && row.decks >= 1 && row.gains >= row.decks && row.filters >= row.decks, name);
    assert.ok(row.offsetRangeMs[0] <= 0 && row.offsetRangeMs[1] >= 0 && row.memoryGB > 0, name);
    const blocks = 1 + row.decks + row.tones + row.gains + row.splits + row.crossfaders + row.limiters + row.filters;
    assert.ok(blocks <= 64, name);
  }
  assert.deepEqual(engineLimits(SETTINGS.standard, 48000), { decks: 4, tones: 2, gains: 9, splits: 4, crossfaders: 2, limiters: 2, filters: 4, trackSamples: 57600000 });
});

test('the kind of device comes from what it reports, and the offset from the device', () => {
  assert.equal(deviceClass({ deviceMemory: SETTINGS.small.memoryGB }), 'small');
  assert.equal(deviceClass({ deviceMemory: 2 * SETTINGS.small.memoryGB }), 'standard');
  assert.equal(deviceClass({}), 'standard');
  const store = memoryStore();
  assert.equal(settings({}, { nav: { deviceMemory: 4 }, store }).decks, 2);
  const [lo, hi] = SETTINGS.standard.offsetRangeMs;
  assert.equal(setOutputOffset(hi + 1, store), false);
  assert.equal(setOutputOffset(lo - 1, store), false);
  assert.equal(setOutputOffset(120, store, { ...SETTINGS.standard, offsetRangeMs: [0, 100] }), false);
  assert.equal(setOutputOffset(120, store), true);
  assert.equal(store.getItem(OFFSET_KEY), '120');
  assert.equal(settings({}, { nav: {}, store }).outputOffsetMs, 120);
  assert.equal(settings({ decks: 1 }, { nav: {}, store: null }).decks, 1);
});

test('the playback session is asked for only where there is one', () => {
  assert.equal(askPlayback({}), 'absent');
  const session = { type: 'auto' };
  assert.equal(askPlayback({ audioSession: session }), 'playback');
  const stuck = { get type() { return 'auto'; }, set type(_) {} };
  assert.equal(askPlayback({ audioSession: stuck }), 'refused');
});

test('the delay adds the offset to what the browser reports', () => {
  const s = { ...SETTINGS.standard, outputOffsetMs: 100 };
  assert.deepEqual(outputDelay(/** @type {any} */ ({ baseLatency: 0.004, outputLatency: 0.024 }), s), { baseLatency: 0.004, outputLatency: 0.024, offsetMs: 100, totalMs: 128 });
  assert.equal(outputDelay(/** @type {any} */ ({}), s).outputLatency, null);
});

test('a suspended or interrupted context asks for a tap', () => {
  const listeners = {};
  const ctx = { state: 'running', addEventListener: (t, f) => (listeners[t] = f), removeEventListener: (t) => delete listeners[t] };
  const seen = [];
  const stop = watchSound(/** @type {any} */ (ctx), (s) => seen.push(s), { nav: {}, doc: null });
  for (const state of ['suspended', 'interrupted', 'running']) {
    ctx.state = state;
    listeners.statechange();
  }
  assert.deepEqual(seen.map((s) => s.needsTap), [true, true, false]);
  stop();
  assert.equal(listeners.statechange, undefined);
  const caps = capabilities({ navigator: { deviceMemory: 8 }, crossOriginIsolated: false });
  assert.equal(caps.audioContext, false);
  assert.equal(caps.deviceMemory, 8);
});
