// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// A small MP4 reader: what Apple Lossless (ALAC) needs, and what decode.js needs to name a file's
// sound and to tell its length from the header. The boxes are found wherever they sit (moov before
// or after mdat), one header at a time: a search stops at the first box it looks for and keeps no
// list. Every size, count and offset is checked against the file, so a broken file ends in an Error
// or in the packets that are whole, never in a read outside the file or a loop without end.

import { AlacDecoder, alacConfig } from './alac.js';
import { samplesOf } from './device.js';

/**
 * One box: its four-letter type, where its header starts, where its body starts and where it ends.
 * `cut` is true when its size runs past what holds it (the end of the file, or its parent).
 * @typedef {{ type: string, start: number, body: number, end: number, cut: boolean }} Box
 */

/**
 * The sound track of an MP4 file: the first track whose handler is 'soun' and has a sample entry,
 * with its length in seconds and its time scale from its media header (null when the header does
 * not say).
 * @typedef {{ format: string, entry: Box, stbl: Box, moov: Box, seconds: number | null, scale: number | null }} SoundTrack
 */

/**
 * What an MP4 file's header says of its sound: its sample entry's four-letter code, its length in
 * seconds, its sample rate and its channels (null where the header does not say).
 * @typedef {{ format: string, seconds: number | null, rate: number | null, channels: number | null }} SoundHeader
 */

/** The bytes as a Uint8Array (the same memory). @param {ArrayBuffer | Uint8Array} bytes */
export const u8 = (bytes) => (bytes instanceof Uint8Array ? bytes : new Uint8Array(bytes));
/** @param {Uint8Array} b */
export const view = (b) => new DataView(b.buffer, b.byteOffset, b.byteLength);
/** Four bytes as text. @param {Uint8Array} b @param {number} at */
export const fourcc = (b, at) => String.fromCharCode(b[at], b[at + 1], b[at + 2], b[at + 3]);
/** Four bytes as a whole number, big-endian. @param {Uint8Array} b @param {number} at */
const word = (b, at) => ((b[at] << 24) | (b[at + 1] << 16) | (b[at + 2] << 8) | b[at + 3]) >>> 0;
/** A four-letter type as the number `word` reads. @param {string} type */
const code = (type) => ((type.charCodeAt(0) << 24) | (type.charCodeAt(1) << 16) | (type.charCodeAt(2) << 8) | type.charCodeAt(3)) >>> 0;

/** The moov box this reader takes at most when it reads only a file's header (mp4Header). */
const LARGEST_MOOV = 64 * 1024 * 1024;

/** Types a file can start with when it is MP4 (or QuickTime). */
const FIRST = new Set(['ftyp', 'moov', 'mdat', 'free', 'skip', 'wide', 'pnot', 'styp']);

/** True when the bytes start like an MP4 or QuickTime file. @param {ArrayBuffer | Uint8Array} bytes */
export function isMp4(bytes) {
  const b = u8(bytes);
  if (b.length < 8 || !FIRST.has(fourcc(b, 4))) return false;
  const size = word(b, 0);
  return size >= 8 || size <= 1;
}

/** Where the body of the box `boxEnd` measured last starts. */
let bodyAt = 0;

/**
 * Where the box whose header starts at `at` ends (its size may run past `end`), with where its body
 * starts left in `bodyAt`; -1 when no whole header fits before `end` or the size is too small for
 * the header. Size 0 means "to the end".
 * @param {Uint8Array} b @param {number} at @param {number} end
 */
function boxEnd(b, at, end) {
  if (at + 8 > end) return -1;
  let size = word(b, at);
  bodyAt = at + 8;
  if (size === 1) {
    if (at + 16 > end) return -1;
    size = word(b, at + 8) * 2 ** 32 + word(b, at + 12);
    bodyAt = at + 16;
  } else if (size === 0) {
    size = end - at;
  }
  return size < bodyAt - at ? -1 : at + size;
}

/** The box `boxEnd` just measured. @param {Uint8Array} b @param {number} at @param {number} stop @param {number} end @returns {Box} */
const made = (b, at, stop, end) => ({ type: fourcc(b, at + 4), start: at, body: bodyAt, end: Math.min(stop, end), cut: stop > end });

/**
 * All the boxes in [start, end) of `b`, in order (for the tests and tools; the reader uses findBox).
 * A box whose size runs past `end` is cut there and ends the walk; a broken size ends it too.
 * @param {Uint8Array} b @param {number} start @param {number} end
 * @returns {Box[]}
 */
export function boxes(b, start, end) {
  const out = [];
  for (let at = start, stop; (stop = boxEnd(b, at, end)) >= 0; at = stop) out.push(made(b, at, stop, end));
  return out;
}

/**
 * The first box of `type` in [start, end), or null. It reads one header at a time and stops there.
 * @param {Uint8Array} b @param {number} start @param {number} end @param {string} type
 */
export function findBox(b, start, end, type) {
  const want = code(type);
  for (let at = start, stop; (stop = boxEnd(b, at, end)) >= 0; at = stop) if (word(b, at + 4) === want) return made(b, at, stop, end);
  return null;
}

/** The first box of `type` inside `parent`. @param {Uint8Array} b @param {Box | null} parent @param {string} type */
const child = (b, parent, type) => (parent ? findBox(b, parent.body, parent.end, type) : null);

/**
 * A track's length in seconds and its time scale (units a second) from its media header (mdhd,
 * version 0 or 1); null where it does not say.
 * @param {Uint8Array} b @param {Box | null} mdhd
 */
function mediaTime(b, mdhd) {
  if (!mdhd || mdhd.body + 4 > mdhd.end) return { seconds: null, scale: null };
  const wide = b[mdhd.body] === 1; // version 1: 64-bit times
  const at = mdhd.body + (wide ? 20 : 12);
  if (at + (wide ? 12 : 8) > mdhd.end) return { seconds: null, scale: null };
  const scale = word(b, at);
  const duration = wide ? word(b, at + 4) * 2 ** 32 + word(b, at + 8) : word(b, at + 4);
  const unknown = wide ? duration === 2 ** 64 - 1 : duration === 0xffffffff;
  return { seconds: scale && duration && !unknown ? duration / scale : null, scale: scale || null };
}

/**
 * The sound track of an MP4 file, or null (not MP4, no sound track). Lenient: a file cut short
 * still gives its sound track when the boxes up to its sample entry are there.
 * @param {ArrayBuffer | Uint8Array} bytes
 * @returns {SoundTrack | null}
 */
export function soundTrack(bytes) {
  const b = u8(bytes);
  if (!isMp4(b)) return null;
  const moov = findBox(b, 0, b.length, 'moov');
  if (!moov) return null;
  for (let trak = child(b, moov, 'trak'); trak; trak = findBox(b, trak.end, moov.end, 'trak')) {
    const mdia = child(b, trak, 'mdia');
    const hdlr = child(b, mdia, 'hdlr');
    if (!hdlr || hdlr.body + 12 > hdlr.end || fourcc(b, hdlr.body + 8) !== 'soun') continue;
    const stbl = child(b, child(b, mdia, 'minf'), 'stbl');
    const stsd = child(b, stbl, 'stsd'); // version and flags, entry count, then the entries
    const stop = stsd ? boxEnd(b, stsd.body + 8, stsd.end) : -1;
    const entry = stsd && stop >= 0 ? made(b, stsd.body + 8, stop, stsd.end) : null; // the first sample entry
    if (stbl && entry) return { format: entry.type, entry, stbl, moov, ...mediaTime(b, child(b, mdia, 'mdhd')) };
  }
  return null;
}

/** True when the bytes are an MP4 file whose sound is Apple Lossless. @param {ArrayBuffer | Uint8Array} bytes */
export const isAlac = (bytes) => soundTrack(bytes)?.format === 'alac';

/**
 * What the header of an MP4 file says of its sound track: its length from the media header (mdhd);
 * its rate and channels from the Apple Lossless settings, else from the sample entry (a rate past
 * 65535 Hz, which version 0 entries cannot hold, from the media header's time scale). Null when the
 * bytes are not MP4 or hold no sound track.
 * @param {ArrayBuffer | Uint8Array} bytes
 * @returns {SoundHeader | null}
 */
export function soundHeader(bytes) {
  const b = u8(bytes);
  const track = soundTrack(b);
  if (!track) return null;
  const { format, entry, seconds, scale } = track;
  let rate = null;
  let channels = null;
  const cookie = format === 'alac' ? alacCookie(b, entry) : null;
  try {
    if (cookie) ({ sampleRate: rate, numChannels: channels } = alacConfig(b, cookie.at, cookie.end));
  } catch {
    // broken settings: the reader says why; the sample entry may still say
  }
  if (rate == null && entry.body + 28 <= entry.end) {
    const v2 = ((b[entry.body + 8] << 8) | b[entry.body + 9]) === 2 && entry.body + 44 <= entry.end; // QuickTime: its rate as a double
    channels = (v2 ? word(b, entry.body + 40) : (b[entry.body + 16] << 8) | b[entry.body + 17]) || null;
    rate = (v2 ? view(b).getFloat64(entry.body + 32) : word(b, entry.body + 24) >>> 16) || null; // version 0 and 1: 16.16
  }
  return { format, seconds, rate: rate ?? scale, channels };
}

/**
 * soundHeader of an MP4 file read from a Blob (a File), reading only the boxes' headers and the moov
 * box: no sound. Null when the file is not MP4, its moov is larger than 64 MB, or it holds no sound track.
 * @param {Blob} blob
 * @returns {Promise<SoundHeader | null>}
 */
export async function mp4Header(blob) {
  const read = async (/** @type {number} */ from, /** @type {number} */ to) => new Uint8Array(await blob.slice(from, to).arrayBuffer());
  for (let at = 0, n = 0; at + 8 <= blob.size && n < 64; n++) {
    const head = await read(at, at + 16);
    if (at === 0 && !isMp4(head)) return null;
    const toEnd = word(head, 0) === 0;
    const stop = toEnd ? blob.size - at : boxEnd(head, 0, head.length);
    if (stop < 0) return null;
    if (fourcc(head, 4) === 'moov') return stop > LARGEST_MOOV ? null : soundHeader(await read(at, at + stop));
    if (toEnd) return null;
    at += stop;
  }
  return null;
}

/**
 * A box among the children of a sample entry, after its fields (sound sample entries of version 0,
 * 1 and 2), or inside its QuickTime 'wave' box.
 * @param {Uint8Array} b @param {Box} entry @param {string} type
 */
function entryChild(b, entry, type) {
  if (entry.body + 10 > entry.end) return null;
  const version = (b[entry.body + 8] << 8) | b[entry.body + 9];
  const from = entry.body + 28 + (version === 1 ? 16 : version === 2 ? 36 : 0);
  return findBox(b, from, entry.end, type) ?? child(b, findBox(b, from, entry.end, 'wave'), type);
}

/**
 * The object type of an 'mp4a' sample entry's decoder settings (its esds box): 0x40 and 0x66 to
 * 0x68 are AAC, 0x69 and 0x6B MP3; null when the entry does not say.
 * @param {ArrayBuffer | Uint8Array} bytes @param {Box} entry
 */
export function objectType(bytes, entry) {
  const b = u8(bytes);
  const esds = entryChild(b, entry, 'esds');
  if (!esds) return null;
  let at = esds.body + 4; // version and flags
  // a descriptor: its tag, then its length in 1 to 4 bytes (7 bits each, the top bit says "more")
  const descriptor = (/** @type {number} */ tag) => {
    if (at >= esds.end || b[at] !== tag) return false;
    at++;
    for (let i = 0; i < 4 && at < esds.end; i++) if (!(b[at++] & 0x80)) break;
    return true;
  };
  if (!descriptor(0x03) || at + 3 > esds.end) return null; // ES_Descriptor: ES_ID, flags
  const flags = b[at + 2];
  at += 3;
  if (flags & 0x80) at += 2; // depends on another stream
  if (flags & 0x40) at += 1 + (b[at] ?? 0); // a URL
  if (flags & 0x20) at += 2; // an OCR stream
  return descriptor(0x04) && at < esds.end ? b[at] : null; // DecoderConfigDescriptor: objectTypeIndication
}

/**
 * The ALAC magic cookie of an 'alac' sample entry: its 'alac' box. Handed on from its header when
 * its body has a version and flags in front of the 24-byte ALACSpecificConfig (alacConfig skips
 * that header), else from its body.
 * @param {Uint8Array} b @param {Box} entry
 */
function alacCookie(b, entry) {
  const box = entryChild(b, entry, 'alac');
  return box && { at: (box.end - box.body) % 24 === 0 ? box.body : box.start, end: box.end };
}

/**
 * Where each packet of the track is: from stsz (one size or one per packet), stsc (any number of
 * entries) and stco or co64. Packets that run past the end of the file are left out (a file cut
 * short); a table that does not fit the file is refused. The tables are walked twice, once to count
 * the packets that are in the file and once to keep them, so their arrays hold no more. `counted`
 * gets the count between the two walks, before the arrays are asked for: it may refuse by throwing.
 * @param {Uint8Array} b
 * @param {Box} stbl
 * @param {(count: number) => void} [counted]
 */
export function packetTable(b, stbl, counted) {
  const broken = () => new Error('its table of where the sound lies is damaged');
  const stsz = child(b, stbl, 'stsz');
  const stsc = child(b, stbl, 'stsc');
  const stco = child(b, stbl, 'stco') ?? child(b, stbl, 'co64');
  if (!stsz || !stsc || !stco) throw new Error('its table of where the sound lies is missing');
  if (stsz.cut || stsc.cut || stco.cut || stsz.body + 12 > stsz.end || stsc.body + 8 > stsc.end || stco.body + 8 > stco.end) throw new Error('the file is cut short');
  const fixed = word(b, stsz.body + 4);
  const listed = word(b, stsz.body + 8);
  const wide = stco.type === 'co64';
  const chunks = word(b, stco.body + 4);
  const entries = word(b, stsc.body + 4);
  if ((!fixed && stsz.body + 12 + 4 * listed > stsz.end) || stco.body + 8 + chunks * (wide ? 8 : 4) > stco.end || stsc.body + 8 + 12 * entries > stsc.end) throw broken();
  /**
   * Walks the packets the tables place inside the file, handing each to `keep` when given; returns
   * how many. Every packet adds at least one byte, and their sum may not pass the file's size, so
   * the walk is bounded by the file.
   * @param {((k: number, offset: number, size: number) => void) | null} keep
   */
  const walk = (keep) => {
    let k = 0;
    let total = 0;
    outer: for (let e = 0; e < entries && k < listed; e++) {
      const first = word(b, stsc.body + 8 + 12 * e);
      const per = word(b, stsc.body + 12 + 12 * e);
      const next = e + 1 < entries ? word(b, stsc.body + 20 + 12 * e) : chunks + 1;
      if (first < 1 || next <= first) throw broken();
      for (let c = first; c < next && c <= chunks && k < listed; c++) {
        const at = stco.body + 8 + (c - 1) * (wide ? 8 : 4);
        let offset = wide ? word(b, at) * 2 ** 32 + word(b, at + 4) : word(b, at);
        for (let s = 0; s < per && k < listed; s++, k++) {
          const size = fixed || word(b, stsz.body + 12 + 4 * k);
          if (size === 0) throw broken();
          if (offset + size > b.length) break outer; // cut short: the whole packets before it
          keep?.(k, offset, size);
          offset += size;
          total += size;
          if (total > b.length) throw broken(); // packets that overlap
        }
      }
    }
    return k;
  };
  const count = walk(null);
  counted?.(count);
  const offsets = new Float64Array(count);
  const sizes = new Uint32Array(count);
  walk((k, offset, size) => {
    offsets[k] = offset;
    sizes[k] = size;
  });
  return { offsets, sizes, count, listed };
}

/** Whole seconds as minutes and seconds ("3:07"). @param {number} s */
const clock = (s) => `${Math.floor(s / 60)}:${String(Math.floor(s % 60)).padStart(2, '0')}`;

/**
 * The Error for a sound with more samples than allowed (samplesOf against `maxSamples`): its name is
 * TooLongError, and it carries the sound's `frames`, `rate` and `channels`. Its length is rounded up
 * and the length allowed down, so that the two never read the same.
 * @param {number} frames @param {number} rate @param {number} channels @param {number} maxSamples
 */
export function tooLong(frames, rate, channels, maxSamples) {
  const kind = `${rate / 1000} kHz ${channels === 1 ? 'mono' : channels === 2 ? 'stereo' : `${channels}-channel`} sound`;
  const message = `it lasts ${clock(Math.ceil(frames / rate))}, more than the ${clock(Math.floor(maxSamples / samplesOf(1, channels) / rate))} of ${kind} allowed here`;
  return Object.assign(new Error(message), { name: 'TooLongError', frames, rate, channels });
}

/**
 * @typedef {object} ReadOptions
 * @property {import('./alac.js').AlacStats} [stats] Counts what the decoder met (for the tests).
 * @property {number} [maxSamples] The most samples to read, counted as samplesOf counts them (frames
 *   times channels, at most two, at the file's own rate): a longer sound is refused by its header and
 *   its packet count before its tables and its output are asked for (TooLongError).
 */

/**
 * Reads the Apple Lossless sound of an MP4 (.m4a, .mp4, .mov) file: mono or stereo, 16, 20, 24 or
 * 32 bits, as floats from -1 to 1. Every channel is a view on one output buffer. A file cut short
 * gives the whole packets that are there; a broken one throws an Error whose message says why in
 * plain words (a RangeError when the memory is not there, a TooLongError past `maxSamples`).
 * @param {ArrayBuffer | Uint8Array} bytes
 * @param {ReadOptions} [options]
 * @returns {{ sampleRate: number, channels: Float32Array[], bits: number }}
 */
export const readAlac = (bytes, options = {}) => /** @type {any} */ (read(bytes, false, options));

/**
 * The same as readAlac, with the samples as whole numbers of the file's bit depth.
 * @param {ArrayBuffer | Uint8Array} bytes
 * @param {ReadOptions} [options]
 * @returns {{ sampleRate: number, channels: Int32Array[], bits: number }}
 */
export const readAlacIntegers = (bytes, options = {}) => /** @type {any} */ (read(bytes, true, options));

/**
 * @param {ArrayBuffer | Uint8Array} bytes
 * @param {boolean} integers
 * @param {ReadOptions} options
 */
function read(bytes, integers, { stats, maxSamples }) {
  const b = u8(bytes);
  const track = soundTrack(b);
  if (!track || track.format !== 'alac') throw new Error('it is not an Apple Lossless (ALAC) file');
  if (findBox(b, 0, b.length, 'moof') || child(b, track.moov, 'mvex')) throw new Error('its sound is stored in fragments (a streaming form of MP4), which this reader does not read');
  const cookie = alacCookie(b, track.entry);
  if (!cookie) throw new Error('its Apple Lossless settings are missing');
  const config = alacConfig(b, cookie.at, cookie.end);
  const decoder = new AlacDecoder(config); // refuses more than two channels, other bit depths, too long packets
  const rate = config.sampleRate;
  const n = config.numChannels;
  let room = 0;
  /** @type {Float32Array | Int32Array | undefined} */
  let buffer;
  // counted before the tables and the output are asked for
  const { offsets, sizes, count } = packetTable(b, track.stbl, (count) => {
    if (!count) throw new Error('it is cut short before its sound begins');
    // every packet but the last holds a whole frame; the media header says how many frames there are
    room = count * config.frameLength;
    const least = room - config.frameLength + 1;
    const frames = Math.min(room, Math.max(least, Math.round((track.seconds ?? 0) * rate)));
    if (maxSamples != null && samplesOf(frames, n) > maxSamples) throw tooLong(frames, rate, n, maxSamples);
    try {
      buffer = integers ? new Int32Array(room * n) : new Float32Array(room * n);
    } catch {
      throw new RangeError(`its sound needs more memory than this device has free (${clock(frames / rate)} of sound)`);
    }
  });
  if (!buffer) throw new Error('it is cut short before its sound begins');
  /** @type {(Float32Array | Int32Array)[]} */
  const out = [];
  for (let c = 0; c < n; c++) out.push(buffer.subarray(c * room, (c + 1) * room));
  const scale = integers ? 1 : 1 / 2 ** (config.bitDepth - 1);
  let at = 0;
  for (let p = 0; p < count; p++) {
    try {
      at += decoder.decode(b, offsets[p], sizes[p], /** @type {any} */ (out), at, scale, stats);
    } catch (err) {
      throw new Error(`the file is damaged ${clock(at / rate)} into its sound`, { cause: err });
    }
  }
  return { sampleRate: rate, channels: out.map((c) => c.subarray(0, at)), bits: config.bitDepth };
}
