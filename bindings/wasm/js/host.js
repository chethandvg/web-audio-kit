// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// Page half of the engine host: compiles the WebAssembly module on the page,
// starts the audio-thread processor with it, sends messages, loads tracks in
// paced 16-bit chunks and receives the readings. Everything travels as
// messages over the node's port: no shared memory, so it works on hosting that
// cannot send the cross-origin isolation headers.

import { engineLimits, settings } from './device.js';
import { CHUNK_SAMPLES, CONTROLS, KINDS, READING_STRIDE } from './table.js';

/**
 * "Set this control of this block to this value, at this frame" (schema/message.schema.json).
 * @typedef {object} Message
 * @property {number} [frame] The engine frame it lands on; left out, the start of the next block.
 * @property {number} block The block id.
 * @property {string} control The control's name (CONTROLS).
 * @property {number} value The value.
 */

/**
 * How many blocks of each kind the engine holds (the device limits).
 * @typedef {object} Limits
 * @property {number} decks
 * @property {number} tones
 * @property {number} gains
 * @property {number} splits
 * @property {number} crossfaders
 * @property {number} limiters
 * @property {number} filters DJ filters.
 * @property {number} [pads] Sets of sampler pads.
 * @property {number} [drums] Drum machines.
 * @property {number} [synths] Synths.
 * @property {number} fx Effects units.
 * @property {number} trackSamples The most 16-bit samples one deck may hold.
 * @property {number} [soundSamples] The most 16-bit samples one sound of the pads or the drum machine may hold.
 */

/**
 * A decoded track: its sample rate and its channels (the first two are used).
 * @typedef {object} Track
 * @property {number} sampleRate
 * @property {Float32Array[]} channels
 */

/**
 * One block's reading.
 * @typedef {object} Reading
 * @property {number} frame The engine frame of the reading.
 * @property {number} low RMS level of the low band of the block's output.
 * @property {number} mid RMS level of the mid band.
 * @property {number} high RMS level of the high band.
 * @property {number} position A deck's place in its track, in track frames; the output's: the desk's place in beats (its clock); a drum machine's: the step it played last (0 to 15, -1 at rest); pads' and a synth's: the engine frame on which their newest hit or note began to sound (0 for other kinds).
 * @property {number} peak The largest absolute sample of the block's output since the reading before (above 1 is over full scale).
 * @property {number} rms RMS level of the block's whole output. Where two bands overlap (at a crossover each carries half the sound) the bands' powers add to less than it, so it is measured on its own.
 * @property {number} left RMS level of the left channel of the block's output.
 * @property {number} right RMS level of its right channel.
 */

/** The audio-thread module. */
export const PROCESSOR_URL = new URL('./processor.js', import.meta.url);
/** The engine, built by `npm run build`. */
export const ENGINE_URL = new URL('../pkg/web-audio-kit.wasm', import.meta.url);
const KIND_NAMES = Object.keys(KINDS);

/**
 * Fetches and compiles the engine on the page.
 * @param {string | URL} [url]
 * @returns {Promise<{ module: WebAssembly.Module, bytes: ArrayBuffer }>}
 */
export async function compileEngine(url = ENGINE_URL) {
  const bytes = await (await fetch(url)).arrayBuffer();
  return { module: await WebAssembly.compile(bytes), bytes };
}

/**
 * A message as the numbers the engine takes.
 * @param {Message} m
 * @returns {[number, number, number, number]} frame, block, control id, value
 */
export function toEvent(m) {
  const c = CONTROLS[m.control];
  if (!c) throw new Error(`unknown control "${m.control}"`);
  return [m.frame ?? 0, m.block, c.id, m.value];
}

export class Engine {
  /**
   * Starts the processor. The compiled module is handed over in the node's
   * options; a browser that cannot pass a module gets the bytes instead.
   * @param {BaseAudioContext} ctx
   * @param {{ module: WebAssembly.Module, bytes: ArrayBuffer }} wasm From compileEngine.
   * @param {object} [options] Left out, the limits and the readings per second come from this device's row of the settings table (device.js).
   * @param {Limits} [options.limits] Blocks of each kind.
   * @param {[number, number, number][]} [options.reserve] [deck, frames, channels]: room set up before the first block.
   * @param {Message[]} [options.messages] Queued before the first block.
   * @param {{ block: number, sound?: number, channels: number, sampleRate: number, data: Int16Array }[]} [options.preload] Tracks (and, with `sound`, sounds of pads or a drum machine) loaded before the first block (scripts).
   * @param {number} [options.readingsPerSecond]
   * @param {2 | 4} [options.channels] The node's output channels: 2, the main output (the master, or Split); 4 adds the
   *   headphones in stereo on channels 3 and 4, for a four-channel output or a second device. Connect a node of four with
   *   device.js's connectRoute: for a destination of two it picks channels 1 and 2 out (a destination that mixed four
   *   channels down to two would add the headphones to the master).
   * @returns {Promise<Engine>}
   */
  static async create(ctx, { module, bytes }, options = {}) {
    const row = settings();
    const { limits = engineLimits(row, ctx.sampleRate), reserve = [], messages = [], preload = [], readingsPerSecond = row.readingsPerSecond, channels = 2 } = options;
    await ctx.audioWorklet.addModule(PROCESSOR_URL);
    const events = messages.map(toEvent);
    /** @param {object} wasm */
    const nodeOptions = (wasm) => ({
      numberOfInputs: 0,
      numberOfOutputs: 1,
      outputChannelCount: [channels],
      processorOptions: { ...wasm, limits, reserve, events, preload, readingsPerSecond },
    });
    try {
      return new Engine(new AudioWorkletNode(ctx, 'web-audio-kit', nodeOptions({ module })), 'module');
    } catch (err) {
      if (/** @type {Error} */ (err)?.name !== 'DataCloneError') throw err;
      return new Engine(new AudioWorkletNode(ctx, 'web-audio-kit', nodeOptions({ bytes })), 'bytes');
    }
  }

  /**
   * @param {AudioWorkletNode} node
   * @param {'module' | 'bytes'} handoff How the WebAssembly module reached the audio thread.
   */
  constructor(node, handoff) {
    this.node = node;
    this.port = node.port;
    this.handoff = handoff;
    /** @type {Map<string, Set<(data: any) => void>>} */
    this.listeners = new Map();
    this.loads = 0;
    /** @type {Map<number, (result: object) => void>} block -> ends the load still arriving */
    this.stopLoad = new Map();
    /** @type {Float64Array | null} The latest readings. */
    this.last = null;
    /** Each block's largest peak, held until `peak(block)` takes it. */
    this.peaks = new Peaks();
    /** Messages refused when applied, and refused by the queue, as of the latest readings. */
    this.refused = 0;
    this.rejected = 0;
    /**
     * @type {number | null} The context's frame of engine frame 0, as of the latest readings: engine frame f is
     * context time (f + origin) / sampleRate. The engine counts its own frames from its first block, which is
     * not the context's first; null where the audio thread does not count the context's frames (currentFrame).
     */
    this.origin = null;
    /** @type {string[]} The kind of every block, by id. */
    this.layout = [];
    this.glideFrames = 0;
    /** @type {string | null} */
    this.error = null;
    this.port.onmessage = ({ data }) => {
      if (data.type === 'r') {
        this.last = data.v;
        this.peaks.add(data.v);
        this.refused = data.refused;
        this.rejected = data.rejected;
        this.origin = data.origin ?? null;
      }
      for (const fn of this.listeners.get(data.type) ?? []) fn(data);
    };
    node.onprocessorerror = (e) => {
      this.error = /** @type {any} */ (e).message || 'processor error';
    };
    /** Resolves with what the audio thread can see (its first message). */
    this.ready = this.next('probe').then((p) => {
      this.layout = p.kinds.map((/** @type {number} */ k) => KIND_NAMES[k]);
      this.glideFrames = p.glideFrames;
      return p;
    });
  }

  /**
   * @param {string} type Message type from the audio thread ('r' readings, 'ack', 'stats', 'bench', 'probe').
   * @param {(data: any) => void} fn
   * @returns {() => boolean} Stops listening.
   */
  on(type, fn) {
    if (!this.listeners.has(type)) this.listeners.set(type, new Set());
    this.listeners.get(type)?.add(fn);
    return () => this.listeners.get(type)?.delete(fn) ?? false;
  }

  /**
   * @param {string} type
   * @param {number} [timeoutMs]
   * @returns {Promise<any>}
   */
  next(type, timeoutMs = 20000) {
    return new Promise((resolve, reject) => {
      const timer = setTimeout(() => {
        off();
        reject(new Error(`no "${type}" message`));
      }, timeoutMs);
      const off = this.on(type, (m) => {
        clearTimeout(timer);
        off();
        resolve(m);
      });
    });
  }

  /**
   * @param {object} message
   * @param {string} replyType
   * @param {number} [timeoutMs]
   */
  request(message, replyType, timeoutMs) {
    const reply = this.next(replyType, timeoutMs);
    this.port.postMessage(message);
    return reply;
  }

  /**
   * Sends messages. With `relative`, each frame counts from the start of the
   * block in which the batch arrives, so the batch keeps its own timing (the
   * Rig's add and remove use this); and the batch lands no earlier than the
   * last message still queued that names a block it names (as its block, or as
   * the source of a wiring). So relative batches take effect in the order they
   * were sent: one that follows a removal waits for the removal's rewiring,
   * one glide later. A message queued for a frame further ahead holds back the
   * batches that name its blocks until then.
   * @param {Message | Message[]} messages
   * @param {{ relative?: boolean }} [options]
   */
  send(messages, { relative = false } = {}) {
    const ev = [messages].flat().map(toEvent);
    this.port.postMessage({ type: 'events', ev, relative });
  }

  /**
   * "Set this control of this block to this value", at the start of the next block or at `frame`.
   * @param {number} block
   * @param {string} control
   * @param {number} value
   * @param {number} [frame]
   */
  set(block, control, value, frame) {
    this.send({ block, control, value, frame });
  }

  /**
   * The latest reading of a block.
   * @param {number} block
   * @returns {Reading | null}
   */
  reading(block) {
    const v = this.last;
    if (!v) return null;
    const o = 1 + READING_STRIDE * block;
    return { frame: v[0], low: v[o], mid: v[o + 1], high: v[o + 2], position: v[o + 3], peak: v[o + 4], rms: v[o + 5], left: v[o + 6], right: v[o + 7] };
  }

  /**
   * The largest peak of a block over the readings that arrived since this was last asked for (see Peaks).
   * @param {number} block
   */
  peak(block) {
    return this.peaks.take(block);
  }

  /**
   * The RMS level of each band of a block over the readings that arrived since the last peak or mean
   * of it was asked for (see Peaks): a page that draws slower than readings come still sees all of the sound.
   * @param {number} block
   * @returns {{ low: number, mid: number, high: number }}
   */
  mean(block) {
    return this.peaks.mean(block);
  }

  /**
   * Hands a decoded track to a deck, or with `sound` a decoded sound to sound `sound` of pads or a drum
   * machine (it must be at the engine's own rate, and the engine refuses it while that sound plays). Each chunk is converted to 16 bits here,
   * just before it is sent. At most `window` chunks are in flight: the audio
   * thread stores one per block and answers each, and every answer lets the
   * next chunk go. The engine refuses a load while the deck can be heard
   * (pause it first). Resolves with { ok, frames, chunks, ms } when the deck
   * holds the whole track; ok is false when the engine refused it or a newer
   * load of the same deck replaced it. Left out, the chunk size and the window
   * come from this device's row of the settings table (device.js).
   * @param {number} block
   * @param {Track} track
   * @param {{ chunkSamples?: number, window?: number, timeoutMs?: number, sound?: number }} [options]
   * @returns {Promise<{ ok: boolean, block: number, frames: number, chunks: number, ms: number, replaced?: boolean }>}
   */
  load(block, { sampleRate, channels }, options = {}) {
    const row = settings();
    const { chunkSamples = row.chunkSamples, window = row.loadWindow, timeoutMs = 120000, sound } = options;
    const ch = channels.slice(0, 2);
    const n = ch.length;
    const frames = ch[0].length;
    const per = Math.floor(Math.min(chunkSamples, CHUNK_SAMPLES) / n);
    const id = ++this.loads;
    const t0 = performance.now();
    let sent = 0;
    this.stopLoad.get(block)?.({ ok: false, replaced: true });
    return new Promise((resolve, reject) => {
      /** @param {object} result */
      const end = (result) => {
        off();
        clearTimeout(timer);
        if (this.stopLoad.get(block) === end) this.stopLoad.delete(block);
        resolve({ ok: false, block, frames: 0, chunks: sent, ms: performance.now() - t0, ...result });
      };
      const timer = setTimeout(() => {
        off();
        this.stopLoad.delete(block);
        reject(new Error(`deck ${block} did not load in ${timeoutMs} ms`));
      }, timeoutMs);
      const send = () => {
        const start = sent++ * per;
        const data = pcm16(ch, start, Math.min(per, frames - start));
        this.port.postMessage({ type: 'chunk', id, block, data }, [data.buffer]);
      };
      const off = this.on('ack', (m) => {
        if (m.id !== id) return;
        if (m.done || !m.ok) end({ ok: m.ok && m.done, frames: m.got });
        else if (sent * per < frames) send();
      });
      this.stopLoad.set(block, end);
      this.port.postMessage({ type: 'load', id, block, sound, frames, channels: n, sampleRate: Math.round(sampleRate) });
      if (frames === 0) end({ ok: false });
      while (sent < window && sent * per < frames) send();
    });
  }

  /** The audio thread's counters since the last call: late blocks, the longest gap, chunks stored. */
  stats() {
    return this.request({ type: 'stats' }, 'stats');
  }

  /**
   * Renders `blocks` blocks of a rig on a second engine on the audio thread,
   * one block at a time, at `sampleRate` (the context's when left out):
   * `rig` 0 the full two-deck rig, 1 the four-deck rig with Keep key on every
   * deck, 2 the same with all four decks jumping together every 2 s. Resolves
   * with the whole time (`ms`) and the largest block (`maxMs`, to the clock's
   * resolution). It blocks that thread: for tests only.
   * @param {number} blocks
   * @param {number} [sampleRate]
   * @param {0 | 1 | 2} [rig]
   */
  bench(blocks, sampleRate, rig = 0) {
    return this.request({ type: 'bench', blocks, sampleRate, rig }, 'bench', 120000);
  }
}

/**
 * Each block's largest peak, and the power of each of its bands, over the readings, held until they
 * are taken. Readings can come faster than a page draws, so a Clip sign drawn from the latest reading
 * alone could miss a short clip, and a light fed only the latest reading would see the sound at the
 * moments the page happens to draw (on a slow page, short beats alias into a slow swing). A page can
 * also draw faster than readings come, so a take with no reading since the one before gives what that
 * one gave. Every reading covers the same span of frames, so the mean of their powers is the power
 * over all of them.
 */
export class Peaks {
  held = new Float64Array(0);
  shown = new Float64Array(0);
  /** The three bands' summed powers since the last take, three numbers per block, and their RMS at it. */
  power = new Float64Array(0);
  bands = new Float64Array(0);
  count = new Uint32Array(0);
  fresh = new Uint8Array(0);

  /** @param {Float64Array} v A reading: the engine frame, then READING_STRIDE numbers per block. */
  add(v) {
    const n = (v.length - 1) / READING_STRIDE;
    if (this.held.length !== n) {
      Object.assign(this, { held: new Float64Array(n), shown: new Float64Array(n), power: new Float64Array(3 * n), bands: new Float64Array(3 * n), count: new Uint32Array(n), fresh: new Uint8Array(n) });
    }
    // A block's first three numbers are its bands' RMS levels, the fifth its peak.
    for (let b = 0, o = 1; b < n; b += 1, o += READING_STRIDE) {
      if (v[o + 4] > this.held[b]) this.held[b] = v[o + 4];
      for (let k = 0; k < 3; k += 1) this.power[3 * b + k] += v[o + k] * v[o + k];
      this.count[b] += 1;
    }
    this.fresh.fill(1);
  }

  /** The largest peak since the last take. @param {number} block */
  take(block) {
    if (this.fresh[block]) {
      this.shown[block] = this.held[block];
      this.held[block] = 0;
      for (let k = 3 * block; k < 3 * block + 3; k += 1) {
        this.bands[k] = Math.sqrt(this.power[k] / this.count[block]);
        this.power[k] = 0;
      }
      this.count[block] = 0;
      this.fresh[block] = 0;
    }
    return this.shown[block] ?? 0;
  }

  /** The bands' RMS levels since the last take (one take serves both this and the peak). @param {number} block */
  mean(block) {
    this.take(block);
    const o = 3 * block;
    return { low: this.bands[o] ?? 0, mid: this.bands[o + 1] ?? 0, high: this.bands[o + 2] ?? 0 };
  }
}

/**
 * A float sample in -1..1 as a 16-bit sample, exactly as the engine's
 * `quantize` does it: rounded half away from zero, clamped, NaN gives 0 (a test checks it).
 * @param {number} x
 */
export function quantize(x) {
  const v = Math.fround(x) * 32768;
  const r = v < 0 ? -Math.round(-v) : Math.round(v);
  return r > 32767 ? 32767 : r < -32768 ? -32768 : r || 0;
}

/**
 * Frames `start` to `start + frames` of the channels as interleaved 16-bit samples.
 * @param {Float32Array[]} channels
 * @param {number} [start]
 * @param {number} [frames]
 */
export function pcm16(channels, start = 0, frames = channels[0].length - start) {
  const n = channels.length;
  const out = new Int16Array(frames * n);
  for (let c = 0; c < n; c++) {
    const src = channels[c];
    for (let i = 0; i < frames; i++) out[i * n + c] = quantize(src[start + i]);
  }
  return out;
}

/**
 * The channels of an AudioBuffer as a Track.
 * @param {AudioBuffer} buffer
 * @returns {Track}
 */
export function trackOf(buffer) {
  return {
    sampleRate: buffer.sampleRate,
    channels: Array.from({ length: Math.min(2, buffer.numberOfChannels) }, (_, c) => buffer.getChannelData(c)),
  };
}
