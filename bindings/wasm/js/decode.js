// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The file decoder helper. The browser's own decoder first; when it cannot
// read a file and the file is AIFF, our own small reader. (Measured on 10 Dec
// 2026 with Soundcheck: AIFF is read by no browser outside Safari, on the
// laptop's Chromium, Chrome, Edge and Firefox and on Android Chrome.)
// Which formats need our reader is found by trying, never by the browser's name.

/**
 * @typedef {import('./host.js').Track & { via: 'browser' | 'aiff reader', bits?: number }} Decoded
 */

/**
 * Decodes a music file. `bytes` is not changed (the browser's decoder gets a copy).
 * @param {BaseAudioContext} ctx
 * @param {ArrayBuffer} bytes
 * @returns {Promise<Decoded>}
 */
export async function decodeFile(ctx, bytes) {
  try {
    const buffer = await ctx.decodeAudioData(bytes.slice(0));
    const channels = Array.from({ length: buffer.numberOfChannels }, (_, c) => buffer.getChannelData(c));
    return { sampleRate: buffer.sampleRate, channels, via: 'browser' };
  } catch (err) {
    if (!isAiff(bytes)) throw err;
    return { ...readAiff(bytes), via: 'aiff reader' };
  }
}

/**
 * True when the bytes start like an AIFF or AIFF-C file.
 * @param {ArrayBuffer} bytes
 */
export function isAiff(bytes) {
  if (bytes.byteLength < 12) return false;
  const tag = (/** @type {number} */ at) => String.fromCharCode(...new Uint8Array(bytes, at, 4));
  return tag(0) === 'FORM' && (tag(8) === 'AIFF' || tag(8) === 'AIFC');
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
 * Reads an uncompressed AIFF or AIFF-C file: PCM of 8, 16, 24 or 32 bits,
 * big-endian ('NONE' or 'twos'), or little-endian ('sowt').
 * @param {ArrayBuffer} bytes
 * @returns {{ sampleRate: number, channels: Float32Array[], bits: number }}
 */
export function readAiff(bytes) {
  if (!isAiff(bytes)) throw new Error('not an AIFF file');
  const v = new DataView(bytes);
  const aifc = String.fromCharCode(...new Uint8Array(bytes, 8, 4)) === 'AIFC';
  let comm = null;
  let ssnd = null;
  for (let at = 12; at + 8 <= v.byteLength; ) {
    const id = String.fromCharCode(...new Uint8Array(bytes, at, 4));
    const size = v.getUint32(at + 4);
    const body = at + 8;
    if (id === 'COMM') {
      const compression = aifc ? String.fromCharCode(...new Uint8Array(bytes, body + 18, 4)) : 'NONE';
      comm = { channels: v.getInt16(body), frames: v.getUint32(body + 2), bits: v.getInt16(body + 6), sampleRate: extended(v, body + 8), compression };
    } else if (id === 'SSND') {
      ssnd = { start: body + 8 + v.getUint32(body), end: Math.min(body + size, v.byteLength) };
    }
    at = body + size + (size & 1);
  }
  if (!comm || !ssnd) throw new Error('the AIFF file has no COMM or no SSND chunk');
  const { channels: n, frames, bits, sampleRate, compression } = comm;
  const little = compression === 'sowt';
  if (!little && compression !== 'NONE' && compression !== 'twos') throw new Error(`AIFF-C compression "${compression}" is not read`);
  if (bits < 1 || bits > 32 || n < 1 || !(sampleRate > 0)) throw new Error('the AIFF file has a bad format');
  const size = Math.ceil(bits / 8);
  const have = Math.min(frames, Math.floor((ssnd.end - ssnd.start) / (size * n)));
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
