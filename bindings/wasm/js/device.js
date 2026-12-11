// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The sound part of the device module (DJ build plan, section 8.6): every
// sound difference between devices lives here and nowhere else.
// - Each difference is found by checking what the browser can do (a property
//   that exists, a measured value), never by the browser's or the device's name.
// - Limits are values in one settings table, SETTINGS: a result from a new
//   device changes a value there, not code.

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
 * @property {number} trackMinutes The longest stereo track a deck holds: the memory per track.
 * @property {number} chunkSamples 16-bit samples per loading chunk (at most 32768).
 * @property {number} loadWindow Chunks in flight while a track loads.
 * @property {number} outputOffsetMs Added to the delay the browser reports (from a tap calibration).
 * @property {readonly number[]} offsetRangeMs The smallest and the largest output offset a person may set, in ms.
 * @property {number} readingsPerSecond Readings from the audio thread.
 * @property {readonly string[]} ownReaders Formats our own reader can take when the browser cannot (decode.js).
 * @property {number} memoryGB The most memory (GB, as `navigator.deviceMemory` reports it) of the
 *   devices the row is for: `small` up to this, `standard` above it and wherever nothing is reported.
 */

/**
 * The settings table: one row per kind of device. `standard` is the row for
 * the laptop and the owner's Android phone (DJ build plan, section 17: that
 * phone held eight 5-minute tracks in the memory test). `small` is for devices
 * that report 4 GB of memory or less; its values are a guess until such a
 * device is measured. No iPhone has been measured: it gets `standard` until
 * Soundcheck results from one arrive, and then a value here changes. The
 * blocks of each kind must hold every level of the app that fits the row's
 * decks (Patchdeck's tests count them): `standard` the four-deck level, with
 * two gains per channel and one for the master (9), `small` the two-deck ones (5).
 * @type {Readonly<Record<'standard' | 'small', Readonly<DeviceSettings>>>}
 */
export const SETTINGS = Object.freeze({
  standard: Object.freeze({
    decks: 4,
    tones: 2,
    gains: 9,
    splits: 4,
    crossfaders: 2,
    limiters: 2,
    filters: 4,
    trackMinutes: 10,
    chunkSamples: 32768,
    loadWindow: 16,
    outputOffsetMs: 0,
    offsetRangeMs: Object.freeze([-500, 1000]),
    readingsPerSecond: 60,
    ownReaders: Object.freeze(['aiff', 'alac']),
    memoryGB: Infinity,
  }),
  small: Object.freeze({
    decks: 2,
    tones: 1,
    gains: 5,
    splits: 2,
    crossfaders: 1,
    limiters: 1,
    filters: 2,
    trackMinutes: 6,
    chunkSamples: 16384,
    loadWindow: 8,
    outputOffsetMs: 0,
    offsetRangeMs: Object.freeze([-500, 1000]),
    readingsPerSecond: 30,
    ownReaders: Object.freeze(['aiff', 'alac']),
    memoryGB: 4,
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
  const { decks, tones, gains, splits, crossfaders, limiters, filters } = s;
  return { decks, tones, gains, splits, crossfaders, limiters, filters, trackSamples: Math.round(s.trackMinutes * 60 * sampleRate * 2) };
}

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
