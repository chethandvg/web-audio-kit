// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The sound part of the device module, with stand-ins for the browser.
import assert from 'node:assert/strict';
import { test } from 'node:test';
import { DEFAULT_ROUTE, OFFSET_KEY, ROUTES, SETTINGS, askOutputs, askPlayback, audioOutputs, capabilities, connectRoute, deviceClass, engineLimits, loopBars, loopFrames, loopRoom, outputDelay, routesHere, setOutputOffset, settings, watchSound } from '../js/device.js';
import { CHUNK_SAMPLES, CONTROLS, LOOP_BARS, LOOP_LAYERS } from '../js/table.js';
import { instance } from './wasm.mjs';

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
    const blocks = 1 + row.decks + row.tones + row.gains + row.splits + row.crossfaders + row.limiters + row.filters + row.pads + row.drums + row.synths + row.fx + row.loopers;
    assert.ok(blocks <= 64, name);
  }
  assert.deepEqual(engineLimits(SETTINGS.standard, 48000), { decks: 4, tones: 2, gains: 22, splits: 4, crossfaders: 2, limiters: 2, filters: 4, pads: 2, drums: 2, synths: 2, fx: 2, loopers: 1, trackSamples: 57600000, soundSamples: 768000, loopSamples: 3072004 });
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

test('the routes a device offers come from what it can do; the engine hears Split as route 1, the rest as 0', () => {
  const ctx = (n) => ({ destination: { maxChannelCount: n } });
  const sink = { AudioContext: class { setSinkId() {} }, navigator: { mediaDevices: { enumerateDevices: async () => [] } } };
  assert.deepEqual(routesHere(ctx(2), {}), ['master', 'split']);
  assert.deepEqual(routesHere(ctx(4), {}), ['master', 'split', 'four']);
  assert.deepEqual(routesHere(ctx(2), sink), ['master', 'split', 'device']);
  assert.deepEqual(routesHere(null, { AudioContext: class {} }), ['master', 'split']);
  assert.deepEqual(ROUTES, { master: 0, split: 1, four: 0, device: 0 });
  assert.equal(DEFAULT_ROUTE, 'master', 'a device starts with the speakers as they are: Split is chosen on purpose');
});

test('outputs are listed with ids; asking stops the microphone at once', async () => {
  const stopped = [];
  const devices = [{ kind: 'audiooutput', deviceId: 'default', label: 'Default' }, { kind: 'audiooutput', deviceId: 'a1', label: 'Speakers' }, { kind: 'audiooutput', deviceId: 'b2', label: '' }, { kind: 'audioinput', deviceId: 'm', label: 'Mic' }];
  const nav = { mediaDevices: { enumerateDevices: async () => devices, getUserMedia: async () => ({ getTracks: () => [{ stop: () => stopped.push(1) }] }) } };
  assert.deepEqual(await audioOutputs(nav), [{ id: 'a1', name: 'Speakers' }, { id: 'b2', name: 'Output 2' }]);
  assert.equal((await askOutputs(nav)).length, 2);
  assert.deepEqual(stopped, [1]);
  assert.deepEqual(await audioOutputs({}), []);
  // Windows lists the speakers three times: 'default', 'communications' and their own id, all of one device
  // (groupId). None of them may carry the headphones: the room hears them.
  const windows = [
    { kind: 'audiooutput', deviceId: 'default', label: 'Default - Speakers', groupId: 'g1' },
    { kind: 'audiooutput', deviceId: 'communications', label: 'Communications - Speakers', groupId: 'g1' },
    { kind: 'audiooutput', deviceId: 's1', label: 'Speakers', groupId: 'g1' },
    { kind: 'audiooutput', deviceId: 'h1', label: 'Headphones', groupId: 'g2' },
  ];
  assert.deepEqual(await audioOutputs({ mediaDevices: { enumerateDevices: async () => windows } }), [{ id: 'h1', name: 'Headphones' }]);
});

test('a two-channel route picks channels 1 and 2 out for the destination, made once; four goes whole where there are four; a second device gets channels 3 and 4', async () => {
  const links = [];
  const node = (name) => ({ name, connect: (to, from = 0, into = 0) => links.push(`${name}:${from}>${to.name}:${into}`), disconnect: (to) => links.push(`${name} x ${to?.name ?? 'all'}`) });
  const make = (max) => ({ destination: { name: 'dest', maxChannelCount: max }, createChannelSplitter: () => node('pick'), createChannelMerger: () => node('merge'), createMediaStreamDestination: () => ({ ...node('stream'), stream: 's' }) });
  const PICKED = ['engine:0>pick:0', 'pick:0>merge:0', 'pick:1>merge:1', 'merge:0>dest:0'];
  let ctx = make(2);
  let engine = node('engine');
  await connectRoute(/** @type {any} */ (ctx), /** @type {any} */ (engine), 'split');
  assert.deepEqual([ctx.destination.channelCount, ctx.destination.channelInterpretation, ctx.destination.channelCountMode], [2, 'discrete', 'explicit']);
  assert.deepEqual(links, PICKED, 'the destination never gets channels 3 and 4, however it mixes down');
  await connectRoute(/** @type {any} */ (ctx), /** @type {any} */ (engine), 'master');
  await connectRoute(/** @type {any} */ (ctx), /** @type {any} */ (engine), 'four');
  assert.deepEqual(links, PICKED, 'the main path stays while the route changes (four only where the output has it)');
  assert.equal(ctx.destination.channelCount, 2);
  ctx = make(8);
  engine = node('engine');
  links.length = 0;
  await connectRoute(/** @type {any} */ (ctx), /** @type {any} */ (engine), 'four');
  assert.deepEqual([ctx.destination.channelCount, links], [4, ['engine:0>dest:0']]);
  await connectRoute(/** @type {any} */ (ctx), /** @type {any} */ (engine), 'split');
  assert.deepEqual([ctx.destination.channelCount, links.slice(1)], [2, [...PICKED, 'engine x dest']], 'back to two: the picked path first, then the whole one undone');
  links.length = 0;
  const made = [];
  class Second {
    constructor() { made.push(this); this.destination = { name: 'dest2' }; }
    async setSinkId(id) { this.sink = id; }
    createMediaStreamSource() { return node('source'); }
    async resume() {}
    async close() { this.closed = true; }
  }
  engine = node('engine');
  const r = await connectRoute(/** @type {any} */ (make(2)), /** @type {any} */ (engine), 'device', { sinkId: 'b2', g: { AudioContext: Second } });
  assert.deepEqual(links, [...PICKED, 'pick:2>merge:0', 'pick:3>merge:1', 'merge:0>stream:0', 'source:0>dest2:0']);
  assert.equal(made[0].sink, 'b2');
  r.stop();
  assert.ok(made[0].closed && links.includes('pick x merge') && !links.includes('engine x pick'), 'stopping the second device keeps the main path');
});

test("the page's loop lengths are the engine's: loopBars gives exactly the lengths the engine records, on every row, at 20, 60, 120, 180 and 300 BPM", () => {
  /** @type {Record<string, Record<number, number[]>>} */
  const fits = {};
  for (const [name, row] of Object.entries(SETTINGS)) {
    for (const sr of [44100, 48000]) {
      for (const bpm of [20, 60, 120, 180, 300]) {
        const e = instance(sr, engineLimits(row, sr));
        const x = e.x;
        const looper = e.layout.indexOf('looper');
        for (let k = 0; k < LOOP_LAYERS; k++) assert.equal(x.eng_reserve_layer(looper, loopRoom(row, sr)), 1);
        // Each length on its own looper's turn: present, record, render a block; refused or not.
        const engine = LOOP_BARS.filter((bars) => {
          for (const [c, v] of [['present', 1], ['record', bars]]) x.eng_event(x.eng_frame(), looper, CONTROLS[c].id, v);
          if (x.eng_frame() === 0) x.eng_event(0, 0, CONTROLS.tempo.id, bpm);
          const before = x.eng_refused();
          x.eng_render(128);
          const ok = x.eng_refused() === before;
          for (const [c, v] of [['clear', 1], ['on', 0]]) x.eng_event(x.eng_frame(), looper, CONTROLS[c].id, v);
          x.eng_render(128);
          x.eng_render(128);
          x.eng_event(x.eng_frame(), looper, CONTROLS.present.id, 0);
          x.eng_render(128);
          return ok;
        });
        assert.deepEqual(loopBars(loopRoom(row, sr), bpm, sr), engine, `${name} at ${bpm} BPM and ${sr} Hz`);
        if (sr === 48000) (fits[name] ??= {})[bpm] = engine;
      }
    }
  }
  console.log(`lengths that fit (bars), at 48 kHz: ${JSON.stringify(fits)}`);
  // The rows' figures: the standard row fits 8 bars down to 60 BPM and 2 bars at 20; the small one 8 bars from 120 BPM.
  assert.deepEqual([fits.standard[60], fits.standard[20], fits.small[120], fits.small[60], fits.small[20]], [[1, 2, 4, 8], [1, 2], [1, 2, 4, 8], [1, 2, 4], [1]]);
  // A take is the loop's frames rounded down, plus 2: 8 bars at 120 BPM and 48 kHz are 768 000 frames.
  assert.deepEqual([loopFrames(8, 120, 48000), loopFrames(1, 126, 48000), loopFrames(2, 128, 44100)], [768002, 91430, 165377]);
});
