// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The sound part of the device module (DJ build plan, section 8.6): every
// sound difference between devices lives here and nowhere else.
// - Each difference is found by checking what the browser can do (a property
//   that exists, a measured value), never by the browser's or the device's name.
// - Limits are values in one settings table, SETTINGS: a result from a new
//   device changes a value there, not code.

import { LOOP_BARS } from './table.js';

/**
 * One row of the settings table.
 * @typedef {object} DeviceSettings
 * @property {number} decks Decks (the engine's limits follow from the row).
 * @property {number} tones
 * @property {number} gains
 * @property {number} splits
 * @property {number} crossfaders
 * @property {number} limiters
 * @property {number} filters
 * @property {number} pads Sets of sampler pads.
 * @property {number} drums Drum machines.
 * @property {number} synths Synths.
 * @property {number} fx Effects units (each holds 3 s of stereo sound for its echo).
 * @property {number} loopers Loopers.
 * @property {number} trackMinutes The longest stereo track a deck holds: the memory per track.
 * @property {number} soundSeconds The longest stereo sound one pad (or row of the drum machine) holds.
 * @property {number} chunkSamples 16-bit samples per loading chunk (at most 32768).
 * @property {number} loadWindow Chunks in flight while a track loads.
 * @property {number} outputOffsetMs Added to the delay the browser reports (from a tap calibration).
 * @property {readonly number[]} offsetRangeMs The smallest and the largest output offset a person may set, in ms.
 * @property {number} readingsPerSecond Readings from the audio thread.
 * @property {readonly string[]} ownReaders Formats our own reader can take when the browser cannot (decode.js).
 * @property {number} memoryGB The most memory (GB, as `navigator.deviceMemory` reports it) of the
 *   devices the row is for: `small` up to this, `standard` above it and wherever nothing is reported.
 * @property {number} loopSeconds The longest stereo sound one layer of a looper holds: its room, made when the
 *   looper is added (four layers of 32-bit floats). The lengths that fit it at a tempo are loopBars.
 * @property {number} cueLateMs An output whose delay (outputDelay's totalMs) is over this is too late to cue
 *   by ear: the hand moves and the sound answers that much later. Bluetooth headphones were about 0.4 s
 *   late on the owner's Android phone (DJ build plan, section 17), while the browser reported 8 ms there,
 *   so an app says the Bluetooth figure in words as well.
 * @property {number} tapFrames Frames in each buffer of the recording tap (Engine.tap): a whole number of 128-frame
 *   blocks. 4096 is 32 blocks, 85 ms at 48 kHz: about 12 messages a second from the audio thread.
 * @property {number} tapPool Buffers of the tap made beforehand: 8 of 4096 frames hold 683 ms at 48 kHz, so a
 *   writer that falls that far behind makes the audio thread make new ones (counted, never a lost block).
 */

/**
 * The settings table: one row per kind of device. `standard` is the row for
 * the laptop and the owner's Android phone (DJ build plan, section 17: that
 * phone held eight 5-minute tracks in the memory test). `small` is for devices
 * that report 4 GB of memory or less; its values are a guess until such a
 * device is measured. No iPhone has been measured: it gets `standard` until
 * Soundcheck results from one arrive, and then a value here changes. The
 * blocks of each kind must hold every desk of the app that the row's decks
 * and players allow (Patchdeck's tests count them, its levels and the fullest
 * free desk): `standard` four decks, two effects units and two of each player
 * (pads, drum machine, synth) and a looper; its 22 gains are what the fullest
 * free desk needs at most: two per channel (8), one for the master, and with no
 * crossfader and no effects unit, nine that sum the master's eleven inputs
 * (four channels, six players and the looper) two by two and four that sum the
 * looper's six players. With a crossfader it needs 21, and the full rig of
 * level 7 14 (two per channel, the master's, one per crossfader side, two that
 * sum the second effects unit's four inputs and one the looper's three).
 * `small` two decks, one effects unit, one of each player and a looper: 10
 * gains at most (two per channel, the master's, four that sum its six inputs
 * with no crossfader and one the looper's three).
 * Each row holds one looper: `standard` with 32 s a layer (eight bars down to
 * 60 BPM; 11.7 MiB a layer and 46.9 MiB in all at 48 kHz), `small` 16 s
 * (eight bars down to 120 BPM, four down to 60; 23.4 MiB in all at 48 kHz, a
 * guess like the rest of the row).
 * @type {Readonly<Record<'standard' | 'small', Readonly<DeviceSettings>>>}
 */
export const SETTINGS = Object.freeze({
  standard: Object.freeze({
    decks: 4,
    tones: 2,
    gains: 22,
    splits: 4,
    crossfaders: 2,
    limiters: 2,
    filters: 4,
    pads: 2,
    drums: 2,
    synths: 2,
    fx: 2,
    trackMinutes: 10,
    soundSeconds: 8,
    chunkSamples: 32768,
    loadWindow: 16,
    outputOffsetMs: 0,
    offsetRangeMs: Object.freeze([-500, 1000]),
    readingsPerSecond: 60,
    ownReaders: Object.freeze(['aiff', 'alac']),
    memoryGB: Infinity,
    cueLateMs: 100,
    tapFrames: 4096,
    tapPool: 8,
    loopers: 1,
    loopSeconds: 32,
  }),
  small: Object.freeze({
    decks: 2,
    tones: 1,
    gains: 10,
    splits: 2,
    crossfaders: 1,
    limiters: 1,
    filters: 2,
    pads: 1,
    drums: 1,
    synths: 1,
    fx: 1,
    trackMinutes: 6,
    soundSeconds: 4,
    chunkSamples: 16384,
    loadWindow: 8,
    outputOffsetMs: 0,
    offsetRangeMs: Object.freeze([-500, 1000]),
    readingsPerSecond: 30,
    ownReaders: Object.freeze(['aiff', 'alac']),
    memoryGB: 4,
    cueLateMs: 100,
    tapFrames: 4096,
    tapPool: 8,
    loopers: 1,
    loopSeconds: 16,
  }),
});

/** Where a person's own output offset is kept on the device. */
export const OFFSET_KEY = 'web-audio-kit.outputOffsetMs';

/**
 * The kind of device, from what it reports: `navigator.deviceMemory` (GB;
 * Chromium only) against the table's `memoryGB`. Without it, `standard`.
 * @param {any} [nav]
 * @returns {'standard' | 'small'}
 */
export function deviceClass(nav = globalThis.navigator) {
  const memory = nav?.deviceMemory;
  return typeof memory === 'number' && memory <= SETTINGS.small.memoryGB ? 'small' : 'standard';
}

/**
 * This device's settings: its row of the table, the person's own output
 * offset if one is stored, and any `override`.
 * @param {Partial<DeviceSettings>} [override]
 * @param {{ nav?: any, store?: Storage | null }} [where]
 * @returns {DeviceSettings}
 */
export function settings(override = {}, { nav = globalThis.navigator, store = storage() } = {}) {
  const row = SETTINGS[deviceClass(nav)];
  const stored = Number(store?.getItem(OFFSET_KEY) ?? NaN);
  return { ...row, ...(Number.isFinite(stored) ? { outputOffsetMs: stored } : {}), ...override };
}

/**
 * The samples a deck keeps of a track: its frames times its channels, at most two (Engine.load keeps
 * two), at the track's own rate. A deck holds engineLimits' `trackSamples` of them; our own readers'
 * limit (decodeFile's `maxSamples`) is counted so too.
 * @param {number} frames
 * @param {number} channels
 */
export const samplesOf = (frames, channels) => frames * Math.min(2, channels);

/**
 * The engine limits for a row of settings at `sampleRate`.
 * @param {DeviceSettings} s
 * @param {number} sampleRate
 * @returns {import('./host.js').Limits}
 */
export function engineLimits(s, sampleRate) {
  const { decks, tones, gains, splits, crossfaders, limiters, filters, pads, drums, synths, fx, loopers } = s;
  return { decks, tones, gains, splits, crossfaders, limiters, filters, pads, drums, synths, fx, loopers, trackSamples: Math.round(s.trackMinutes * 60 * sampleRate * 2), soundSamples: Math.round(s.soundSeconds * sampleRate * 2), loopSamples: loopRoom(s, sampleRate) * 2 };
}

/**
 * The frames of room each layer of a looper gets on a row of settings at `sampleRate` (Engine.room asks for
 * them): the take of a loop `loopSeconds` long (loopFrames).
 * @param {DeviceSettings} s
 * @param {number} sampleRate
 */
export const loopRoom = (s, sampleRate) => Math.round(s.loopSeconds * sampleRate) + 2;

/**
 * The frames a looper's take of `bars` bars records at `bpm` and `sampleRate`: the engine's rule (the loop's
 * frames rounded down, plus 2), worked out with the same steps, so that the page knows which lengths fit.
 * @param {number} bars
 * @param {number} bpm
 * @param {number} sampleRate
 */
export const loopFrames = (bars, bpm, sampleRate) => Math.floor(bars * 4 * ((60 * sampleRate) / bpm)) + 2;

/**
 * The lengths (of LOOP_BARS) a looper records at `bpm` and `sampleRate` when each of its layers has room for
 * `room` frames: those whose take fits. Give it the room the engine made (Engine.room's answer), which is
 * loopRoom's unless the device ran short of memory.
 * @param {number} room
 * @param {number} bpm
 * @param {number} sampleRate
 * @returns {number[]}
 */
export const loopBars = (room, bpm, sampleRate) => LOOP_BARS.filter((bars) => loopFrames(bars, bpm, sampleRate) <= room);

function storage() {
  try {
    return globalThis.localStorage ?? null;
  } catch {
    return null; // storage can be blocked
  }
}

/**
 * What this browser offers for sound, checked by looking, not by name.
 * @param {any} [g] The global object.
 */
export function capabilities(g = globalThis) {
  const AC = g.AudioContext;
  const proto = AC?.prototype ?? {};
  return {
    audioContext: typeof AC === 'function',
    audioWorklet: typeof g.AudioWorkletNode === 'function',
    audioSession: !!g.navigator && 'audioSession' in g.navigator,
    baseLatency: 'baseLatency' in proto,
    outputLatency: 'outputLatency' in proto,
    chooseOutput: 'setSinkId' in proto,
    deviceMemory: g.navigator?.deviceMemory ?? null,
    crossOriginIsolated: g.crossOriginIsolated === true,
    sharedArrayBuffer: typeof g.SharedArrayBuffer === 'function',
  };
}

/**
 * Asks for the "playback" kind of sound where the browser has an audio session
 * (`navigator.audioSession`), so that music plays as music (on an iPhone,
 * even with the silent switch on; not checked: no iPhone here).
 * @param {any} [nav]
 * @returns {'playback' | 'refused' | 'absent'}
 */
export function askPlayback(nav = globalThis.navigator) {
  const session = nav?.audioSession;
  if (!session) return 'absent';
  try {
    session.type = 'playback';
    return session.type === 'playback' ? 'playback' : 'refused';
  } catch {
    return 'refused';
  }
}

/**
 * Starts the sound from a tap: every browser lets sound start only after the
 * person does something. Call it inside the tap's handler. It asks for the
 * playback session first, then resumes the context.
 * @param {AudioContext} ctx
 * @returns {Promise<boolean>} True when the sound runs.
 */
export async function startFromTap(ctx) {
  askPlayback();
  await ctx.resume();
  return ctx.state === 'running';
}

/**
 * Watches for the sound stopping on its own: the context suspended or
 * interrupted (a call, the lock screen, another app), the audio session
 * interrupted, or the page coming back. `onChange` gets the state and whether
 * a "start again" tap is needed; the page shows a button that calls startFromTap.
 * @param {AudioContext} ctx
 * @param {(state: { context: string, session: string | null, needsTap: boolean }) => void} onChange
 * @param {{ nav?: any, doc?: any }} [where]
 * @returns {() => void} Stops watching.
 */
export function watchSound(ctx, onChange, { nav = globalThis.navigator, doc = globalThis.document } = {}) {
  const session = nav?.audioSession ?? null;
  const report = () => {
    const context = ctx.state;
    const s = session ? session.state : null;
    onChange({ context, session: s, needsTap: context !== 'running' && context !== 'closed' });
  };
  ctx.addEventListener('statechange', report);
  session?.addEventListener?.('statechange', report);
  doc?.addEventListener?.('visibilitychange', report);
  return () => {
    ctx.removeEventListener('statechange', report);
    session?.removeEventListener?.('statechange', report);
    doc?.removeEventListener?.('visibilitychange', report);
  };
}

/**
 * The output delay: what the browser reports (baseLatency, outputLatency, in
 * seconds, null where it reports nothing) and the device's offset. On the
 * owner's Android phone the browser's figure for Bluetooth was wrong (DJ
 * build plan, section 17), so the offset from a tap calibration is added.
 * @param {AudioContext} ctx
 * @param {DeviceSettings} s
 */
export function outputDelay(ctx, s) {
  const base = typeof ctx.baseLatency === 'number' ? ctx.baseLatency : null;
  const output = typeof ctx.outputLatency === 'number' ? ctx.outputLatency : null;
  const totalMs = ((base ?? 0) + (output ?? 0)) * 1000 + s.outputOffsetMs;
  return { baseLatency: base, outputLatency: output, offsetMs: s.outputOffsetMs, totalMs };
}

/**
 * Keeps a person's own output offset on the device.
 * @param {number} ms Within the row's offsetRangeMs.
 * @param {Storage | null} [store]
 * @param {DeviceSettings} [row] This device's row, by default.
 * @returns {boolean} False when the value is out of range or nothing could be stored.
 */
export function setOutputOffset(ms, store = storage(), row = SETTINGS[deviceClass()]) {
  const [lo, hi] = row.offsetRangeMs;
  if (!(ms >= lo && ms <= hi) || !store) return false;
  try {
    store.setItem(OFFSET_KEY, String(ms));
    return true;
  } catch {
    return false;
  }
}

// --- where the headphones are heard: the routes of the engine's cue mix ----------------------------
// The engine computes the cue mix always and gives four channels (table.js, OUTPUTS): 1 and 2 the main
// output, 3 and 4 the headphones. A route says how they reach the ears. Which routes a device offers is
// found by looking at what the browser can do, never at its name.

/**
 * The routes, by name, and the engine's `route` control for each (0: the master in stereo on channels 1
 * and 2; 1: Split, the master in mono on 1 and the headphones in mono on 2).
 *   master  no headphones: the master in stereo, as without a cue
 *   split   one output for both: the master in mono in one ear, the headphones in mono in the other (a
 *           DJ split cable, which sends each channel to its own plug, or one ear each of ordinary
 *           headphones; an ordinary headphone splitter sends both channels to both plugs); every device can do it
 *   four    an output of four channels or more (a DJ sound card): the master on 1 and 2, the headphones on
 *           3 and 4
 *   device  a second output device for the headphones, through a second audio context that chooses its
 *           output (setSinkId). Two devices keep two clocks, so the headphones can drift against the master
 *           over a long set, and the way between the two contexts adds its own delay
 * @type {Readonly<Record<'master' | 'split' | 'four' | 'device', 0 | 1>>}
 */
export const ROUTES = Object.freeze({ master: 0, split: 1, four: 0, device: 0 });

/**
 * The route a device starts with, and falls back to where a kept route is no longer offered: the master in
 * stereo, as without headphones, so that choosing a level or unplugging a card never changes what the
 * speakers play. Split changes the main output (the mix in mono in one ear), so it is chosen on purpose.
 */
export const DEFAULT_ROUTE = 'master';

/**
 * The routes this device offers, in the order of ROUTES: master and split everywhere; four where the
 * output has four channels or more (the context's destination says so: maxChannelCount); device where
 * an audio context can choose its output and the browser lists its outputs.
 * @param {{ destination: { maxChannelCount: number } } | null} ctx
 * @param {any} [g] The global object.
 * @returns {('master' | 'split' | 'four' | 'device')[]}
 */
export function routesHere(ctx, g = globalThis) {
  /** @type {('master' | 'split' | 'four' | 'device')[]} */
  const out = ['master', 'split'];
  if ((ctx?.destination?.maxChannelCount ?? 0) >= 4) out.push('four');
  if ('setSinkId' in (g.AudioContext?.prototype ?? {}) && typeof g.navigator?.mediaDevices?.enumerateDevices === 'function') out.push('device');
  return out;
}

/**
 * The output devices the browser lists, each with an id and a name. A browser lists them all only to a
 * page that may use the microphone (askOutputs); before that it may list none, or one without an id.
 * @param {any} [nav]
 * @returns {Promise<{ id: string, name: string }[]>}
 */
export async function audioOutputs(nav = globalThis.navigator) {
  try {
    /** @type {{ kind: string, deviceId: string, label: string, groupId?: string }[]} */
    const all = (await nav.mediaDevices.enumerateDevices()).filter((/** @type {any} */ d) => d.kind === 'audiooutput');
    // The browser's aliases ('default', and 'communications' on Windows) and every entry of the default
    // output's own device (its groupId) are the speakers the room hears: never a place for the headphones.
    const room = all.find((d) => d.deviceId === 'default')?.groupId;
    return all
      .filter((d) => d.deviceId && d.deviceId !== 'default' && d.deviceId !== 'communications' && !(room && d.groupId === room))
      .map((d, i) => ({ id: d.deviceId, name: d.label || `Output ${i + 1}` }));
  } catch {
    return [];
  }
}

/**
 * Asks the browser once for the microphone so that it lists every output, stops the microphone at
 * once (nothing is heard or kept), then lists the outputs. Call it from a tap.
 * @param {any} [nav]
 */
export async function askOutputs(nav = globalThis.navigator) {
  try {
    const stream = await nav.mediaDevices.getUserMedia({ audio: true });
    for (const track of stream.getTracks()) track.stop();
  } catch {
    // refused: the list stays as the browser gives it
  }
  return audioOutputs(nav);
}

/**
 * The main path of each engine node, made by connectRoute and kept while the route changes: whether it
 * takes four channels, the splitter that picks the node's channels apart (two-channel routes), and how to
 * undo it.
 * @type {WeakMap<AudioNode, { four: boolean, pick: ChannelSplitterNode | null, undo: () => void }>}
 */
const MAIN = new WeakMap();

/**
 * Connects the engine's node (four channels: Engine.create with `channels: 4`) to the speakers for a
 * route. The main path is made once per node and kept while the route changes: for every route of two
 * channels a splitter and a merger pick channels 1 and 2 out for a destination of two, so what reaches
 * the speakers does not depend on how the browser mixes four channels down to two (a destination that
 * mixed them, as "speakers" does, would add the headphones to the master at half level). For the route
 * `four`, where the destination has four channels, the node goes to it whole, one for one ("discrete").
 * The route `device` also sends channels 3 and 4 to a second audio context whose output is `sinkId`.
 * Resolves with what to stop before the next route (the second device; the main path stays).
 * @param {AudioContext} ctx
 * @param {AudioNode} node
 * @param {'master' | 'split' | 'four' | 'device'} route
 * @param {{ sinkId?: string, g?: any }} [options]
 * @returns {Promise<{ route: string, second: AudioContext | null, stop: () => void }>}
 */
export async function connectRoute(ctx, node, route, { sinkId = '', g = globalThis } = {}) {
  const dest = ctx.destination;
  const four = route === 'four' && dest.maxChannelCount >= 4;
  let main = MAIN.get(node);
  if (main?.four !== four) {
    dest.channelCountMode = 'explicit';
    dest.channelInterpretation = 'discrete';
    dest.channelCount = four ? 4 : 2;
    const old = main;
    if (four) {
      node.connect(dest);
      main = { four, pick: null, undo: () => node.disconnect(dest) };
    } else {
      const pick = ctx.createChannelSplitter(4);
      const both = ctx.createChannelMerger(2);
      node.connect(pick);
      pick.connect(both, 0, 0);
      pick.connect(both, 1, 1);
      both.connect(dest);
      main = { four, pick, undo: () => (node.disconnect(pick), both.disconnect()) };
    }
    old?.undo(); // in the same task as the new path, so the change lands at once
    MAIN.set(node, main);
  }
  if (route !== 'device' || !main?.pick) return { route, second: null, stop: () => {} };
  const pick = main.pick;
  const merge = ctx.createChannelMerger(2);
  const stream = ctx.createMediaStreamDestination();
  pick.connect(merge, 2, 0);
  pick.connect(merge, 3, 1);
  merge.connect(stream);
  const second = new g.AudioContext({ latencyHint: 'interactive' });
  const stop = () => {
    pick.disconnect(merge);
    merge.disconnect();
    second.close().catch(() => {});
  };
  try {
    await second.setSinkId(sinkId);
    second.createMediaStreamSource(stream.stream).connect(second.destination);
    await second.resume();
  } catch (err) {
    stop();
    throw err;
  }
  return { route, second, stop };
}
