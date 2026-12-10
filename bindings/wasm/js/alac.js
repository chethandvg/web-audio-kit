// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2011 Apple Inc.
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The Apple Lossless (ALAC) decoder: a port to JavaScript of Apple's open-source ALAC decoder
// (https://github.com/macosforge/alac, codec/: ALACDecoder.cpp, ag_dec.c, dp_dec.c,
// matrix_dec.c, ALACBitUtilities.c and their headers). Their notice follows, in a comment that
// bundlers keep in what they build:

/*! Apple Lossless (ALAC) decoder, ported to JavaScript from Apple's ALAC decoder
 *  (https://github.com/macosforge/alac) by Chethan Dandebala Venkatarama, 2026.
 *
 *  Copyright (c) 2011 Apple Inc. All rights reserved.
 *
 *  Licensed under the Apache License, Version 2.0 (the "License");
 *  you may not use this file except in compliance with the License.
 *  You may obtain a copy of the License at
 *
 *      http://www.apache.org/licenses/LICENSE-2.0
 *
 *  Unless required by applicable law or agreed to in writing, software
 *  distributed under the License is distributed on an "AS IS" BASIS,
 *  WITHOUT WARRANTIES OR CONDITIONS OF ANY KIND, either express or implied.
 *  See the License for the specific language governing permissions and
 *  limitations under the License.
 */

// What this port changes (Apache-2.0, section 4(b)):
// - The bit buffer is a bit position inside the file's bytes; a read past the end of the file
//   gives zero bits.
// - It refuses what Apple's code leaves to its caller: a frame longer than the configured frame
//   length, and an element that reads past the end of its packet (Apple's dyn_decomp counts its
//   limit from the start of the element; here it is the packet's end).
// - The unrolled predictor loops for 4 and 8 coefficients are not repeated: the general loop
//   computes the same numbers.
// - The output is written straight into planar arrays (32-bit floats, or the whole-number samples)
//   instead of interleaved bytes; a channel the packet does not fill stays zero, as Apple's code
//   writes it.
// - Integer arithmetic keeps C's 32-bit wrap-around (Math.imul, | 0, >>> 0), so the samples are
//   the same bit for bit.

// Element tags (ALACBitUtilities.h).
const ID_SCE = 0;
const ID_CPE = 1;
const ID_CCE = 2;
const ID_LFE = 3;
const ID_DSE = 4;
const ID_PCE = 5;
const ID_FIL = 6;
// ID_END = 7

// Adaptive Golomb constants (aglib.h, ag_dec.c).
const QBSHIFT = 9;
const QB = 1 << QBSHIFT;
const MMULSHIFT = 2;
const MDENSHIFT = QBSHIFT - MMULSHIFT - 1;
const MOFF = 1 << (MDENSHIFT - 2);
const BITOFF = 24;
const MAX_PREFIX_16 = 9;
const MAX_PREFIX_32 = 9;
const MAX_DATATYPE_BITS_16 = 16;
const N_MAX_MEAN_CLAMP = 0xffff;
const N_MEAN_CLAMP_VAL = 0xffff;

/** kALACVersion (ALACAudioTypes.h): the newest stream version this decoder reads. */
const ALAC_VERSION = 0;
/**
 * The longest packet this port takes, in sample frames: Apple's limit. Apple's ReadMe.txt (line 19)
 * says that packets above 16,384 sample frames are not supported; its encoder writes 4096 by
 * default. The bound also keeps a broken setting from asking for huge buffers.
 */
export const MAX_FRAME_LENGTH = 16384;

/**
 * ALACSpecificConfig (ALACAudioTypes.h).
 * @typedef {object} AlacConfig
 * @property {number} frameLength
 * @property {number} compatibleVersion
 * @property {number} bitDepth
 * @property {number} pb
 * @property {number} mb
 * @property {number} kb
 * @property {number} numChannels
 * @property {number} maxRun
 * @property {number} maxFrameBytes
 * @property {number} avgBitRate
 * @property {number} sampleRate
 */

/**
 * What the decoder met, counted per audio element (for the tests).
 * @typedef {object} AlacStats
 * @property {number} compressed
 * @property {number} escape Verbatim (uncompressed) elements.
 * @property {number} mixed Stereo elements with mixRes not 0 (mid-side and its kin).
 * @property {number} shifted Elements with shifted-off low bytes.
 * @property {number} mode31 Channels with the first-order pre-pass (mode not 0).
 * @property {number} partial Elements with their own sample count.
 * @property {number} skipped Fill and data stream elements passed over.
 * @property {number[]} orders The numbers of predictor coefficients seen.
 */

/** @returns {AlacStats} */
export const alacStats = () => ({ compressed: 0, escape: 0, mixed: 0, shifted: 0, mode31: 0, partial: 0, skipped: 0, orders: [] });

/**
 * A broken packet, in the decoder's own terms: readAlac (mp4.js) tells the person in plain words
 * where in the sound the file is damaged, and keeps this Error as its cause.
 * @param {string} why
 */
const damaged = (why) => new Error(`broken ALAC packet: ${why}`);

/** One byte, or 0 past the end. @param {Uint8Array} d @param {number} i */
const byteAt = (d, i) => (i < d.length ? d[i] : 0);

/** read32bit (ag_dec.c): four bytes, big-endian, as 32 bits. @param {Uint8Array} d @param {number} i */
const read32 = (d, i) => (i + 3 < d.length ? (d[i] << 24) | (d[i + 1] << 16) | (d[i + 2] << 8) | d[i + 3] : (byteAt(d, i) << 24) | (byteAt(d, i + 1) << 16) | (byteAt(d, i + 2) << 8) | byteAt(d, i + 3));

/**
 * BitBufferRead (ALACBitUtilities.c): `n` bits (at most 16) at bit `pos` after byte `base`.
 * @param {Uint8Array} d
 * @param {number} base
 * @param {number} pos
 * @param {number} n
 */
function bits(d, base, pos, n) {
  const i = base + (pos >> 3);
  const x = i + 2 < d.length ? (d[i] << 16) | (d[i + 1] << 8) | d[i + 2] : (byteAt(d, i) << 16) | (byteAt(d, i + 1) << 8) | byteAt(d, i + 2);
  return ((x << (pos & 7)) & 0xffffff) >>> (24 - n);
}

/**
 * getstreambits (ag_dec.c): `numbits` (at most 32) bits at bit `bitoffset` after byte `base`.
 * @param {Uint8Array} d
 * @param {number} base
 * @param {number} bitoffset
 * @param {number} numbits
 */
function streamBits(d, base, bitoffset, numbits) {
  const at = base + (bitoffset >> 3);
  const sh = bitoffset & 7;
  const load1 = read32(d, at);
  let result;
  if (numbits + sh > 32) {
    result = ((load1 << sh) >>> (32 - numbits)) | (byteAt(d, at + 4) >>> (8 - (numbits + sh - 32)));
  } else {
    result = load1 >>> (32 - numbits - sh);
  }
  if (numbits !== 32) result &= ~(-1 << numbits);
  return result >>> 0;
}

/**
 * dyn_decomp (ag_dec.c), with dyn_get and dyn_get_32bit written in: the adaptive Golomb decoding
 * of `numSamples` residuals into `pc`. Returns the bit position after them, or -1 for a broken stream.
 * @param {Uint8Array} d
 * @param {number} base The packet's first byte.
 * @param {number} pos The bit position, from `base`.
 * @param {number} maxPos The packet's end, in bits from `base`.
 * @param {Int32Array} pc
 * @param {number} numSamples
 * @param {number} maxSize
 * @param {number} mb0
 * @param {number} pb
 * @param {number} kb
 */
function dynDecomp(d, base, pos, maxPos, pc, numSamples, maxSize, mb0, pb, kb) {
  const wb = (1 << kb) - 1;
  let mb = mb0;
  let zmode = 0;
  let c = 0;
  while (c < numSamples) {
    if (pos >= maxPos) return -1;
    let m = mb >>> QBSHIFT;
    let k = 31 - Math.clz32(m + 3); // lg3a
    if (k > kb) k = kb;
    m = (1 << k) - 1;
    // dyn_get_32bit
    const stream = read32(d, base + (pos >> 3)) << (pos & 7);
    let n = Math.clz32(~stream);
    if (n >= MAX_PREFIX_32) {
      n = streamBits(d, base, pos + MAX_PREFIX_32, maxSize);
      pos += MAX_PREFIX_32 + maxSize;
    } else {
      pos += n + 1;
      if (k !== 1) {
        const v = (stream << (n + 1)) >>> (32 - k);
        pos += k - 1;
        n = Math.imul(n, m) >>> 0;
        if (v >= 2) {
          n = (n + v - 1) >>> 0;
          pos += 1;
        }
      }
    }
    // least significant bit is sign bit
    const nd = (n + zmode) >>> 0;
    pc[c++] = nd & 1 ? 0 - ((nd + 1) >>> 1) : nd >>> 1;
    // mb is kept as its 32 bits (| 0): every use below reads it as unsigned, as C does
    mb = (Math.imul(pb, nd) + mb - (Math.imul(pb, mb) >>> QBSHIFT)) | 0;
    // update mean tracking
    if (n > N_MAX_MEAN_CLAMP) mb = N_MEAN_CLAMP_VAL;
    zmode = 0;
    if ((mb << MMULSHIFT) >>> 0 < QB && c < numSamples) {
      zmode = 1;
      const kz = Math.clz32(mb) - BITOFF + ((mb + MOFF) >>> MDENSHIFT);
      const mz = ((1 << kz) - 1) & wb;
      // dyn_get
      let s = read32(d, base + (pos >> 3)) << (pos & 7);
      const pre = Math.clz32(~s);
      let run;
      if (pre >= MAX_PREFIX_16) {
        pos += MAX_PREFIX_16;
        s <<= MAX_PREFIX_16;
        run = s >>> (32 - MAX_DATATYPE_BITS_16);
        pos += MAX_DATATYPE_BITS_16;
      } else {
        pos += pre + 1;
        s <<= pre + 1;
        const v = s >>> (32 - kz);
        pos += kz;
        run = pre * mz + v - 1;
        if (v < 2) {
          run -= v - 1;
          pos -= 1;
        }
      }
      if (c + run > numSamples) return -1;
      pc.fill(0, c, c + run);
      c += run;
      if (run >= 65535) zmode = 0;
      mb = 0;
    }
  }
  return pos;
}

/**
 * unpc_block (dp_dec.c): the dynamic predictor, from the residuals `pc1` to the samples `out`
 * (which may be `pc1` itself for `numactive` 31). Adapts `coefs` as it goes.
 * @param {Int32Array} pc1
 * @param {Int32Array} out
 * @param {number} num
 * @param {Int16Array} coefs
 * @param {number} numactive
 * @param {number} chanbits
 * @param {number} denshift
 */
function unpcBlock(pc1, out, num, coefs, numactive, chanbits, denshift) {
  const chanshift = 32 - chanbits;
  const denhalf = 1 << (denshift - 1);
  out[0] = pc1[0];
  if (numactive === 0) {
    // just copy if numactive == 0 (but don't bother if in/out are the same)
    if (num > 1 && pc1 !== out) out.set(pc1.subarray(1, num), 1);
    return;
  }
  if (numactive === 31) {
    // short-circuit if numactive == 31; in place is allowed
    let prev = out[0];
    for (let j = 1; j < num; j++) {
      prev = ((pc1[j] + prev) << chanshift) >> chanshift;
      out[j] = prev;
    }
    return;
  }
  for (let j = 1; j <= numactive; j++) out[j] = ((pc1[j] + out[j - 1]) << chanshift) >> chanshift;
  const lim = numactive + 1;
  for (let j = lim; j < num; j++) {
    const top = out[j - lim];
    const p = j - 1; // pout: out[p - k] is pout[-k]
    let sum1 = 0;
    for (let k = 0; k < numactive; k++) sum1 = (sum1 + Math.imul(coefs[k], out[p - k] - top)) | 0;
    let del0 = pc1[j];
    const del = (del0 + top + ((sum1 + denhalf) >> denshift)) | 0;
    out[j] = (del << chanshift) >> chanshift;
    // sign_of_int written as comparisons, which also hold for -2^31
    if (del0 > 0) {
      for (let k = numactive - 1; k >= 0; k--) {
        const dd = (top - out[p - k]) | 0;
        const sgn = dd > 0 ? 1 : dd < 0 ? -1 : 0;
        coefs[k] -= sgn;
        del0 = (del0 - Math.imul(numactive - k, Math.imul(sgn, dd) >> denshift)) | 0;
        if (del0 <= 0) break;
      }
    } else if (del0 < 0) {
      for (let k = numactive - 1; k >= 0; k--) {
        const dd = (top - out[p - k]) | 0;
        const sgn = dd > 0 ? 1 : dd < 0 ? -1 : 0;
        coefs[k] += sgn;
        del0 = (del0 - Math.imul(numactive - k, Math.imul(-sgn, dd) >> denshift)) | 0;
        if (del0 >= 0) break;
      }
    }
  }
}

/**
 * ALACDecoder::Init (ALACDecoder.cpp): reads the ALACSpecificConfig from a magic cookie, skipping a
 * 'frma' atom and an 'alac' atom header (size, type, version and flags) in front of it.
 * @param {Uint8Array} d
 * @param {number} at
 * @param {number} end
 * @returns {AlacConfig}
 */
export function alacConfig(d, at, end) {
  const isType = (/** @type {number} */ p, /** @type {string} */ t) => p + 8 <= end && String.fromCharCode(d[p + 4], d[p + 5], d[p + 6], d[p + 7]) === t;
  if (isType(at, 'frma')) at += 12;
  if (isType(at, 'alac')) at += 12;
  if (end - at < 24) throw new Error('its Apple Lossless settings are missing or cut short');
  const v = new DataView(d.buffer, d.byteOffset + at, 24);
  const config = {
    frameLength: v.getUint32(0),
    compatibleVersion: v.getUint8(4),
    bitDepth: v.getUint8(5),
    pb: v.getUint8(6),
    mb: v.getUint8(7),
    kb: v.getUint8(8),
    numChannels: v.getUint8(9),
    maxRun: v.getUint16(10),
    maxFrameBytes: v.getUint32(12),
    avgBitRate: v.getUint32(16),
    sampleRate: v.getUint32(20),
  };
  if (config.compatibleVersion > ALAC_VERSION) throw new Error(`it is Apple Lossless of version ${config.compatibleVersion}, newer than this reader`);
  return config;
}

/** The decoder of one stream: Apple's ALACDecoder, with every buffer set up once. */
export class AlacDecoder {
  /** @param {AlacConfig} config */
  constructor(config) {
    const { frameLength, bitDepth, numChannels, sampleRate } = config;
    if (![16, 20, 24, 32].includes(bitDepth)) throw new Error(`it has ${bitDepth}-bit samples; 16, 20, 24 and 32 bits are read`);
    if (numChannels > 2) throw new Error(`it has ${numChannels} channels, and only mono and stereo are read`);
    if (frameLength > MAX_FRAME_LENGTH) throw new Error(`its sound is stored in blocks of more than ${MAX_FRAME_LENGTH.toLocaleString('en')} samples, more than Apple Lossless allows`);
    if (numChannels < 1 || !(frameLength >= 1) || !(sampleRate > 0)) throw new Error('its Apple Lossless settings are damaged');
    this.config = config;
    // The predictor writes up to 31 places past a short frame, as Apple's does into its own buffers.
    const room = frameLength + 32;
    this.mixU = new Int32Array(room);
    this.mixV = new Int32Array(room);
    this.predictor = new Int32Array(room);
    // the "shift off" buffer shares memory with the predictor buffer, as in Apple's decoder
    this.shiftBuffer = new Uint16Array(this.predictor.buffer);
    this.coefsU = new Int16Array(32);
    this.coefsV = new Int16Array(32);
  }

  /**
   * ALACDecoder::Decode: one packet, `size` bytes from byte `start` of `d`, into the planar
   * `out` from index `at` on, each sample times `scale` (1 keeps the whole numbers). Returns the
   * number of samples per channel; throws when the packet is broken.
   * @param {Uint8Array} d
   * @param {number} start
   * @param {number} size
   * @param {Float32Array[] | Int32Array[]} out
   * @param {number} at
   * @param {number} scale
   * @param {AlacStats} [stats]
   */
  decode(d, start, size, out, at, scale, stats) {
    const { config, mixU, mixV, predictor, shiftBuffer, coefsU, coefsV } = this;
    const numChannels = config.numChannels;
    const bitDepth = config.bitDepth;
    const maxPos = size * 8;
    let pos = 0;
    let numSamples = config.frameLength;
    let outNumSamples = numSamples;
    let channelIndex = 0;
    for (;;) {
      // bail if we ran off the end of the buffer
      if (pos >> 3 >= size) throw damaged('a packet ends too early');
      const pb = config.pb;
      const tag = bits(d, start, pos, 3);
      pos += 3;
      if (tag === ID_SCE || tag === ID_LFE || tag === ID_CPE) {
        const pair = tag === ID_CPE;
        // if decoding this pair would take us over the max channels limit, bail
        if (pair && channelIndex + 2 > numChannels) break;
        pos += 4; // element instance tag
        // the 12 unused header bits
        if (bits(d, start, pos, 12) !== 0) throw damaged('a bad element header');
        pos += 12;
        // the 1-bit "partial frame" flag, 2-bit "shift-off" flag and 1-bit "escape" flag
        let headerByte = bits(d, start, pos, 4);
        pos += 4;
        const partialFrame = headerByte >> 3;
        let bytesShifted = (headerByte >> 1) & 3;
        if (bytesShifted === 3) throw damaged('a bad element header');
        const escapeFlag = headerByte & 1;
        let chanBits = bitDepth - bytesShifted * 8 + (pair ? 1 : 0);
        if (partialFrame !== 0) {
          numSamples = ((bits(d, start, pos, 16) << 16) | bits(d, start, pos + 16, 16)) >>> 0;
          pos += 32;
          if (stats) stats.partial++;
        }
        if (numSamples > config.frameLength) throw damaged('a frame longer than the stream allows');
        let mixBits = 0;
        let mixRes = 0;
        let shiftPos = 0;
        if (escapeFlag === 0) {
          // compressed frame: the rest of the parameters
          mixBits = bits(d, start, pos, 8);
          mixRes = (bits(d, start, pos + 8, 8) << 24) >> 24; // int8
          pos += 16;
          headerByte = bits(d, start, pos, 8);
          const modeU = headerByte >> 4;
          const denShiftU = headerByte & 0xf;
          headerByte = bits(d, start, pos + 8, 8);
          const pbFactorU = headerByte >> 5;
          const numU = headerByte & 0x1f;
          pos += 16;
          for (let i = 0; i < numU; i++, pos += 16) coefsU[i] = bits(d, start, pos, 16);
          let modeV = 0;
          let denShiftV = 0;
          let pbFactorV = 0;
          let numV = 0;
          if (pair) {
            headerByte = bits(d, start, pos, 8);
            modeV = headerByte >> 4;
            denShiftV = headerByte & 0xf;
            headerByte = bits(d, start, pos + 8, 8);
            pbFactorV = headerByte >> 5;
            numV = headerByte & 0x1f;
            pos += 16;
            for (let i = 0; i < numV; i++, pos += 16) coefsV[i] = bits(d, start, pos, 16);
          }
          // if shift active, skip the shifted values but remember where they start
          if (bytesShifted !== 0) {
            shiftPos = pos;
            pos += bytesShifted * 8 * (pair ? 2 : 1) * numSamples;
          }
          // decompress and run the predictor for the "left" channel
          pos = dynDecomp(d, start, pos, maxPos, predictor, numSamples, chanBits, config.mb, (pb * pbFactorU) >>> 2, config.kb);
          if (pos < 0) throw damaged('bad residuals');
          if (modeU !== 0) unpcBlock(predictor, predictor, numSamples, coefsU, 31, chanBits, 0); // in place
          unpcBlock(predictor, mixU, numSamples, coefsU, numU, chanBits, denShiftU);
          if (pair) {
            // and for the "right" channel
            pos = dynDecomp(d, start, pos, maxPos, predictor, numSamples, chanBits, config.mb, (pb * pbFactorV) >>> 2, config.kb);
            if (pos < 0) throw damaged('bad residuals');
            if (modeV !== 0) unpcBlock(predictor, predictor, numSamples, coefsV, 31, chanBits, 0);
            unpcBlock(predictor, mixV, numSamples, coefsV, numV, chanBits, denShiftV);
          }
          if (stats) {
            stats.compressed++;
            if (mixRes !== 0) stats.mixed++;
            if (bytesShifted !== 0) stats.shifted++;
            stats.mode31 += Number(modeU !== 0) + Number(pair && modeV !== 0);
            for (const order of pair ? [numU, numV] : [numU]) if (!stats.orders.includes(order)) stats.orders.push(order);
          }
        } else {
          // uncompressed frame: copy the samples into the mix buffers to use the common output code
          if (pair) chanBits = bitDepth;
          const shift = 32 - chanBits;
          const extraBits = chanBits - 16;
          for (let i = 0; i < numSamples; i++) {
            for (let c = 0; c < (pair ? 2 : 1); c++) {
              let val;
              if (chanBits <= 16) {
                val = (bits(d, start, pos, chanBits) << shift) >> shift;
                pos += chanBits;
              } else {
                // BitBufferRead() can't read more than 16 bits at a time so break up the reads
                val = ((bits(d, start, pos, 16) << 16) >> shift) | bits(d, start, pos + 16, extraBits);
                pos += chanBits;
              }
              (c === 0 ? mixU : mixV)[i] = val;
            }
          }
          bytesShifted = 0;
          if (stats) stats.escape++;
        }
        if (pos > maxPos) throw damaged('an element runs past its packet');
        // now read the shifted values into the shift buffer
        if (bytesShifted !== 0) {
          const shift = bytesShifted * 8;
          for (let i = 0, n = numSamples * (pair ? 2 : 1); i < n; i++, shiftPos += shift) shiftBuffer[i] = bits(d, start, shiftPos, shift);
        }
        // convert the 32-bit integers into the output, as Apple's output code does
        if (pair) unmix(out[channelIndex], out[channelIndex + 1], at, mixU, mixV, numSamples, mixBits, mixRes, shiftBuffer, bytesShifted, bitDepth, scale);
        else copyPredictor(out[channelIndex], at, mixU, numSamples, shiftBuffer, bytesShifted, bitDepth, scale);
        channelIndex += pair ? 2 : 1;
        outNumSamples = numSamples;
      } else if (tag === ID_CCE || tag === ID_PCE) {
        throw damaged('an element Apple Lossless does not use');
      } else if (tag === ID_DSE) {
        // data stream element: parse but ignore
        pos += 4; // element instance tag
        const align = bits(d, start, pos, 1);
        let count = bits(d, start, pos + 1, 8);
        pos += 9;
        if (count === 255) {
          count += bits(d, start, pos, 8);
          pos += 8;
        }
        if (align) pos = (pos + 7) & ~7;
        pos += count * 8;
        if (pos >> 3 > size) throw damaged('a data element runs past its packet');
        if (stats) stats.skipped++;
      } else if (tag === ID_FIL) {
        // fill element: parse but ignore
        let count = bits(d, start, pos, 4);
        pos += 4;
        if (count === 15) {
          count += bits(d, start, pos, 8) - 1;
          pos += 8;
        }
        pos += count * 8;
        if (pos >> 3 > size) throw damaged('a fill element runs past its packet');
        if (stats) stats.skipped++;
      } else {
        // ID_END: the frame is done
        break;
      }
      // if we've decoded all of our channels, bail
      if (channelIndex >= numChannels) break;
    }
    // Channels the packet did not fill stay zero: `out` starts zeroed and each place is written once.
    return outNumSamples;
  }
}

/**
 * The mono output: (int16) for 16 bits, copyPredictorTo20, copyPredictorTo24(Shift),
 * copyPredictorTo32(Shift) (matrix_dec.c); as the sample's value, times `scale`.
 * @param {Float32Array | Int32Array} o
 * @param {number} at
 * @param {Int32Array} u
 * @param {number} n
 * @param {Uint16Array} sh
 * @param {number} bytesShifted
 * @param {number} bitDepth
 * @param {number} scale
 */
function copyPredictor(o, at, u, n, sh, bytesShifted, bitDepth, scale) {
  const ext = 32 - bitDepth; // the container's sign extension (0 for 32 bits)
  const shift = bytesShifted * 8;
  if (bytesShifted !== 0 && bitDepth >= 24) {
    for (let j = 0; j < n; j++) o[at + j] = ((((u[j] << shift) | sh[j]) << ext) >> ext) * scale;
  } else {
    for (let j = 0; j < n; j++) o[at + j] = ((u[j] << ext) >> ext) * scale;
  }
}

/**
 * unmix16, unmix20, unmix24, unmix32 (matrix_dec.c): the inverse of the generalised mid-side mix,
 * L = u + v - [mixres·v / 2^mixbits], R = L - v; as the samples' values, times `scale`.
 * @param {Float32Array | Int32Array} ol
 * @param {Float32Array | Int32Array} or
 * @param {number} at
 * @param {Int32Array} u
 * @param {Int32Array} v
 * @param {number} n
 * @param {number} mixbits
 * @param {number} mixres
 * @param {Uint16Array} sh
 * @param {number} bytesShifted
 * @param {number} bitDepth
 * @param {number} scale
 */
function unmix(ol, or, at, u, v, n, mixbits, mixres, sh, bytesShifted, bitDepth, scale) {
  const ext = 32 - bitDepth;
  const shift = bytesShifted * 8;
  // unmix32 ORs the shift buffer in whenever it mixes, shifted or not; unmix24 only when shifted;
  // unmix16 and unmix20 never.
  const withShift = bitDepth === 32 ? mixres !== 0 || bytesShifted !== 0 : bitDepth === 24 && bytesShifted !== 0;
  for (let j = 0, k = 0; j < n; j++, k += 2) {
    let l = u[j];
    let r = v[j];
    if (mixres !== 0) {
      l = l + r - (Math.imul(mixres, r) >> mixbits);
      r = l - r;
    }
    if (withShift) {
      l = (l << shift) | sh[k];
      r = (r << shift) | sh[k + 1];
    }
    ol[at + j] = ((l << ext) >> ext) * scale;
    or[at + j] = ((r << ext) >> ext) * scale;
  }
}
