// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The file decoder helper. The browser's own decoder first; when it cannot read a file and the
// file is AIFF, or MP4 whose sound is Apple Lossless (ALAC), our own reader. (Measured on 10 Dec
// 2026 with Soundcheck: AIFF is read by no browser outside Safari, on the laptop's Chromium,
// Chrome, Edge and Firefox and on Android Chrome; ALAC in .m4a was refused there too, while AAC
// in .m4a was read.) Which formats need our reader is found by trying, never by the browser's
// name. soundFormat and formatOf name what is inside a file, for messages.

import { samplesOf } from './device.js';
import { fourcc, isAlac, isMp4, objectType, readAlac, soundTrack, tooLong, u8, view } from './mp4.js';

/**
 * @typedef {import('./host.js').Track & { via: 'browser' | 'aiff reader' | 'alac reader', bits?: number }} Decoded
 * @typedef {object} DecodeOptions
 * @property {number} [maxSamples] The most samples our own readers read, counted as a deck keeps them
 *   (device.js' samplesOf: frames times channels, at most two, at the file's own rate; a deck holds
 *   engineLimits' trackSamples): a larger sound is refused (an Error named TooLongError, with its
 *   `frames`, `rate` and `channels`) before its memory is asked for. The browser's decoder has no limit.
 * @property {boolean} [transfer] The caller no longer needs `bytes`: they are moved to the ALAC
 *   worker instead of copied, and `bytes` may be detached afterwards.
 */

/**
 * Decodes a music file. Unless `transfer` is set, `bytes` is not changed (the browser's decoder
 * and the worker get copies). When the browser cannot read it and our own reader tries and fails,
 * the Error is the reader's (its message says why in plain words, its name and its fields are kept:
 * RangeError when the memory is not there, TooLongError past `maxSamples`) and carries `reader`,
 * the reader's name.
 * @param {BaseAudioContext} ctx
 * @param {ArrayBuffer} bytes
 * @param {DecodeOptions} [options]
 * @returns {Promise<Decoded>}
 */
export async function decodeFile(ctx, bytes, { maxSamples, transfer = false } = {}) {
  try {
    const buffer = await ctx.decodeAudioData(bytes.slice(0));
    const channels = Array.from({ length: buffer.numberOfChannels }, (_, c) => buffer.getChannelData(c));
    return { sampleRate: buffer.sampleRate, channels, via: 'browser' };
  } catch (err) {
    const reader = isAiff(bytes) ? 'aiff reader' : isAlac(bytes) ? 'alac reader' : null;
    if (!reader) throw err;
    try {
      return { ...(reader === 'aiff reader' ? readAiff(bytes, { maxSamples }) : await readAlacAside(bytes, maxSamples, transfer)), via: reader };
    } catch (failed) {
      throw Object.assign(failed instanceof Error ? failed : new Error(String(failed)), { reader });
    }
  }
}

/**
 * Our ALAC reader in a module Worker where the page has one, so that a long file does not block
 * the page while it decodes; on the page itself where there is no Worker (Node), or when the
 * worker does not start. The worker says when it has started, and only then gets the bytes, so
 * that the page can still read them itself when it does not. An Error from the worker comes back
 * with its message, its name and its fields.
 * @param {ArrayBuffer} bytes
 * @param {number | undefined} maxSamples
 * @param {boolean} transfer
 * @returns {Promise<{ sampleRate: number, channels: Float32Array[], bits: number }>}
 */
function readAlacAside(bytes, maxSamples, transfer) {
  const onPage = () => readAlac(bytes, { maxSamples });
  if (typeof Worker !== 'function') return Promise.resolve().then(onPage);
  return new Promise((resolve, reject) => {
    const settle = () => {
      try {
        resolve(onPage());
      } catch (err) {
        reject(err);
      }
    };
    /** @type {Worker} */
    let worker;
    try {
      worker = new Worker(new URL('./alac-worker.js', import.meta.url), { type: 'module' });
    } catch {
      settle();
      return;
    }
    let sent = false;
    worker.onmessage = (e) => {
      if (e.data === 'ready') {
        const given = transfer ? bytes : bytes.slice(0);
        worker.postMessage({ bytes: given, maxSamples }, [given]);
        sent = true;
        return;
      }
      worker.terminate();
      const { error, ...fields } = e.data;
      if (error) reject(Object.assign(new Error(error), fields));
      else resolve(e.data);
    };
    worker.onerror = (e) => {
      e.preventDefault();
      worker.terminate();
      if (!sent || !transfer) settle(); // it did not start, or the page still has the bytes
      else reject(new Error('the reader stopped before it finished'));
    };
  });
}

/**
 * True when the bytes start like an AIFF or AIFF-C file.
 * @param {ArrayBuffer | Uint8Array} bytes
 */
export function isAiff(bytes) {
  const b = u8(bytes);
  return b.length >= 12 && fourcc(b, 0) === 'FORM' && (fourcc(b, 8) === 'AIFF' || fourcc(b, 8) === 'AIFC');
}

/**
 * The IEEE 754 80-bit extended number at `at` (AIFF keeps its sample rate so).
 * @param {DataView} v
 * @param {number} at
 */
function extended(v, at) {
  const se = v.getUint16(at);
  const exp = (se & 0x7fff) - 16383 - 63;
  const mant = v.getUint32(at + 2) * 2 ** 32 + v.getUint32(at + 6);
  const x = mant * 2 ** exp;
  return se & 0x8000 ? -x : x;
}

/**
 * The COMM and SSND chunks of an AIFF or AIFF-C file (null when missing or cut off).
 * @param {Uint8Array} b
 */
function aiffChunks(b) {
  const v = view(b);
  const aifc = fourcc(b, 8) === 'AIFC';
  let comm = null;
  let ssnd = null;
  for (let at = 12; at + 8 <= b.length; ) {
    const id = fourcc(b, at);
    const size = v.getUint32(at + 4);
    const body = at + 8;
    if (id === 'COMM' && body + 18 <= b.length) {
      const compression = aifc && body + 22 <= b.length ? fourcc(b, body + 18) : 'NONE';
      comm = { channels: v.getInt16(body), frames: v.getUint32(body + 2), bits: v.getInt16(body + 6), sampleRate: extended(v, body + 8), compression };
    } else if (id === 'SSND' && body + 8 <= b.length) {
      ssnd = { start: body + 8 + v.getUint32(body), end: Math.min(body + size, b.length) };
    }
    at = body + size + (size & 1);
  }
  return { comm, ssnd };
}

/**
 * Reads an uncompressed AIFF or AIFF-C file: PCM of 8, 16, 24 or 32 bits,
 * big-endian ('NONE' or 'twos'), or little-endian ('sowt').
 * @param {ArrayBuffer} bytes
 * @param {{ maxSamples?: number }} [options] A sound of more samples (samplesOf) is refused before
 *   its memory is asked for (TooLongError).
 * @returns {{ sampleRate: number, channels: Float32Array[], bits: number }}
 */
export function readAiff(bytes, { maxSamples } = {}) {
  if (!isAiff(bytes)) throw new Error('not an AIFF file');
  const v = new DataView(bytes);
  const { comm, ssnd } = aiffChunks(new Uint8Array(bytes));
  if (!comm || !ssnd) throw new Error('the AIFF file lacks its format details or its sound');
  const { channels: n, frames, bits, sampleRate, compression } = comm;
  const little = compression === 'sowt';
  if (!little && compression !== 'NONE' && compression !== 'twos') throw new Error(`its sound is ${NAMES[compression] ?? `stored as “${compression.trim()}”`}, which this reader does not read`);
  if (bits < 1 || bits > 32 || n < 1 || !(sampleRate > 0)) throw new Error("the AIFF file's format details are damaged");
  const size = Math.ceil(bits / 8);
  const have = Math.max(0, Math.min(frames, Math.floor((ssnd.end - ssnd.start) / (size * n))));
  if (maxSamples != null && samplesOf(have, n) > maxSamples) throw tooLong(have, sampleRate, n, maxSamples);
  const scale = 1 / 2 ** (8 * size - 1);
  const channels = Array.from({ length: n }, () => new Float32Array(have));
  let at = ssnd.start;
  for (let i = 0; i < have; i++) {
    for (let c = 0; c < n; c++, at += size) {
      let s;
      if (size === 1) s = v.getInt8(at);
      else if (size === 2) s = v.getInt16(at, little);
      else if (size === 4) s = v.getInt32(at, little);
      else {
        const [hi, mid, lo] = little ? [v.getInt8(at + 2), v.getUint8(at + 1), v.getUint8(at)] : [v.getInt8(at), v.getUint8(at + 1), v.getUint8(at + 2)];
        s = hi * 65536 + mid * 256 + lo;
      }
      channels[c][i] = s * scale;
    }
  }
  return { sampleRate, channels, bits };
}

const PCM = 'uncompressed PCM';
/** Plain names of four-letter codes: MP4 sample entries and AIFF-C compression types. @type {Record<string, string>} */
const NAMES = {
  mp4a: 'AAC',
  alac: 'Apple Lossless (ALAC)',
  fLaC: 'FLAC',
  Opus: 'Opus',
  'ac-3': 'Dolby Digital (AC-3)',
  'ec-3': 'Dolby Digital Plus (E-AC-3)',
  'ac-4': 'Dolby AC-4',
  NONE: PCM,
  sowt: PCM,
  twos: PCM,
  lpcm: PCM,
  'raw ': PCM,
  in24: PCM,
  in32: PCM,
  fl32: `${PCM} (floating point)`,
  fl64: `${PCM} (floating point)`,
  alaw: 'A-law telephone sound',
  ulaw: 'µ-law telephone sound',
  samr: 'AMR (phone voice recording)',
  sawb: 'AMR-WB (phone voice recording)',
};
/** The codec names of MP4 sample entries in a media type (RFC 6381), where they differ from the entry. @type {Record<string, string>} */
const MP4_CODECS = { mp4a: 'mp4a.40.2', fLaC: 'flac', Opus: 'opus' };
/** The names of WAV format tags other than PCM (1). @type {Record<number, string>} */
const WAV_TAGS = { 2: 'Microsoft ADPCM', 3: 'floating point', 6: 'A-law', 7: 'µ-law', 0x11: 'IMA ADPCM', 0x50: 'MPEG audio', 0x55: 'MP3' };

/** Sample rates of MPEG audio by version (3: MPEG 1, 2: MPEG 2, 0: MPEG 2.5). @type {Record<number, number[]>} */
const MPEG_RATES = { 3: [44100, 48000, 32000], 2: [22050, 24000, 16000], 0: [11025, 12000, 8000] };
/** Bit rates of MPEG audio in kbit/s, by version and layer (3: layer I, 2: II, 1: III). @type {Record<string, number[]>} */
const MPEG_KBPS = {
  '1-3': [0, 32, 64, 96, 128, 160, 192, 224, 256, 288, 320, 352, 384, 416, 448],
  '1-2': [0, 32, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320, 384],
  '1-1': [0, 32, 40, 48, 56, 64, 80, 96, 112, 128, 160, 192, 224, 256, 320],
  '2-3': [0, 32, 48, 56, 64, 80, 96, 112, 128, 144, 160, 176, 192, 224, 256],
  '2-2': [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
  '2-1': [0, 8, 16, 24, 32, 40, 48, 56, 64, 80, 96, 112, 128, 144, 160],
};

/**
 * The length in bytes of the MPEG audio frame whose header is at `at`, or 0 when the four bytes
 * there are no valid header (a sync, a known version, layer, bit rate and sample rate).
 * @param {Uint8Array} b @param {number} at
 */
function mpegFrame(b, at) {
  if (at + 4 > b.length || b[at] !== 0xff || (b[at + 1] & 0xe0) !== 0xe0) return 0;
  const version = (b[at + 1] >> 3) & 3;
  const layer = (b[at + 1] >> 1) & 3;
  const kbpsIndex = b[at + 2] >> 4;
  const rateIndex = (b[at + 2] >> 2) & 3;
  if (version === 1 || layer === 0 || kbpsIndex === 0 || kbpsIndex === 15 || rateIndex === 3) return 0;
  const bitRate = MPEG_KBPS[`${version === 3 ? 1 : 2}-${layer}`][kbpsIndex] * 1000;
  const rate = MPEG_RATES[version][rateIndex];
  const pad = (b[at + 2] >> 1) & 1;
  if (layer === 3) return (Math.floor((12 * bitRate) / rate) + pad) * 4;
  return Math.floor(((layer === 1 && version !== 3 ? 72 : 144) * bitRate) / rate) + pad;
}

/**
 * What is inside a music file: its name in plain words, for messages, and a media type to ask the
 * browser about (an audio element's canPlayType); null when it is not known. For MP4 (and
 * QuickTime) the sample entry of its sound track names it ("AAC", MP3 by the entry's object type,
 * "Apple Lossless (ALAC)", "Dolby Digital Plus (E-AC-3)", "uncompressed PCM", "A-law telephone
 * sound", another entry by its four-letter code); otherwise the file's start: WAV (with its format
 * when not PCM), AIFF, AIFF-C, FLAC, Ogg Opus or Vorbis (from the first packet), MP3 (MP1 and MP2
 * only when a second frame header confirms the first), AAC in ADTS, WebM, Matroska, CAF.
 * The type is null where it would name only the container and not the sound inside (WebM,
 * Matroska, CAF, Ogg or WAV whose sound is not found, AIFF-C of another compression): a browser's
 * "maybe" for a container says nothing about the sound in it.
 * @param {ArrayBuffer | Uint8Array} bytes
 * @returns {{ name: string, type: string | null } | null}
 */
export function soundFormat(bytes) {
  const b = u8(bytes);
  if (isMp4(b)) {
    const track = soundTrack(b);
    if (!track) return null;
    const f = track.format;
    const object = f === 'mp4a' ? objectType(b, track.entry) : null;
    if (object === 0x69 || object === 0x6b) return { name: 'MP3', type: `audio/mp4; codecs="mp4a.${object.toString(16).toUpperCase()}"` };
    const name = NAMES[f] ?? (/^[\x20-\x7e]{4}$/.test(f) ? `“${f.trim()}” sound` : null);
    return name ? { name, type: `audio/mp4; codecs="${MP4_CODECS[f] ?? f.trim()}"` } : null;
  }
  if (isAiff(b)) {
    if (fourcc(b, 8) === 'AIFF') return { name: 'AIFF', type: 'audio/aiff' };
    const c = aiffChunks(b).comm?.compression ?? 'NONE';
    return ['NONE', 'twos', 'sowt'].includes(c) ? { name: 'AIFF-C', type: 'audio/aiff' } : { name: `AIFF-C (${NAMES[c] ?? c.trim()})`, type: null };
  }
  let at = 0;
  // ID3v2 tags in front (MP3, and some FLAC and AAC files): skip them, sizes are syncsafe
  for (let n = 0; n < 4 && at + 10 <= b.length && fourcc(b, at).startsWith('ID3'); n++) {
    at += 10 + (((b[at + 6] & 0x7f) << 21) | ((b[at + 7] & 0x7f) << 14) | ((b[at + 8] & 0x7f) << 7) | (b[at + 9] & 0x7f)) + (b[at + 5] & 0x10 ? 10 : 0);
  }
  if (at + 4 > b.length) return null;
  const id = fourcc(b, at);
  const text = (/** @type {number} */ from, /** @type {number} */ length) => (from + length <= b.length ? String.fromCharCode(...b.subarray(from, from + length)) : '');
  if ((id === 'RIFF' || id === 'RF64' || id === 'BW64') && text(at + 8, 4) === 'WAVE') {
    const v = view(b);
    for (let p = at + 12; p + 10 <= b.length; p += 8 + v.getUint32(p + 4, true) + (v.getUint32(p + 4, true) & 1)) {
      if (fourcc(b, p) !== 'fmt ') continue;
      let tag = v.getUint16(p + 8, true);
      if (tag === 0xfffe && p + 34 <= b.length) tag = v.getUint16(p + 32, true); // extensible: its sub-format
      return { name: tag === 1 ? 'WAV' : `WAV (${WAV_TAGS[tag] ?? `format tag 0x${tag.toString(16).padStart(4, '0')}`})`, type: `audio/wav; codecs="${tag}"` };
    }
    return { name: 'WAV', type: null };
  }
  if (id === 'fLaC') return { name: 'FLAC', type: 'audio/flac' };
  if (id === 'OggS' && at + 27 <= b.length) {
    const p = at + 27 + b[at + 26]; // the first packet, after the page's segment table
    const codec = text(p, 8) === 'OpusHead' ? 'Opus' : text(p, 7) === '\x01vorbis' ? 'Vorbis' : text(p, 5) === '\x7fFLAC' ? 'FLAC' : text(p, 8) === 'Speex   ' ? 'Speex' : '';
    return { name: codec ? `Ogg ${codec}` : 'Ogg', type: codec ? `audio/ogg; codecs="${codec.toLowerCase()}"` : null };
  }
  if (id === '\x1aE\xdf\xa3') return { name: text(at, Math.min(64, b.length - at)).includes('webm') ? 'WebM' : 'Matroska', type: null }; // the EBML header's DocType
  if (id === 'caff') return { name: 'Core Audio Format (CAF)', type: null };
  if (b[at] === 0xff && at + 6 <= b.length && (b[at + 1] & 0xf6) === 0xf0) {
    // ADTS: a sampling index in range, a frame length, and the next frame's sync where the file holds it
    const length = ((b[at + 3] & 3) << 11) | (b[at + 4] << 3) | (b[at + 5] >> 5);
    const next = at + length;
    if (((b[at + 2] >> 2) & 0xf) < 13 && length >= 7 && (next + 2 > b.length || (b[next] === 0xff && (b[next + 1] & 0xf6) === 0xf0))) return { name: 'AAC (ADTS)', type: 'audio/aac' };
    return null;
  }
  const length = mpegFrame(b, at);
  if (length) {
    // the next frame's header confirms the first where the file holds it; layers I and II need it
    const next = at + length + 4 <= b.length ? mpegFrame(b, at + length) > 0 : null;
    const layer = (b[at + 1] >> 1) & 3;
    if (next === false || (layer !== 1 && !next)) return null;
    return [null, { name: 'MP3', type: 'audio/mpeg' }, { name: 'MP2 (MPEG audio layer II)', type: 'audio/mpeg; codecs="mp2"' }, { name: 'MP1 (MPEG audio layer I)', type: 'audio/mpeg; codecs="mp1"' }][layer];
  }
  return null;
}

/**
 * The name of what is inside a music file, in plain words for messages (soundFormat's name), or
 * null when it is not known.
 * @param {ArrayBuffer | Uint8Array} bytes
 */
export const formatOf = (bytes) => soundFormat(bytes)?.name ?? null;
