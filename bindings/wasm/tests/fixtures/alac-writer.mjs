// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// A small Apple Lossless writer, for the tests only: it makes the 20- and 32-bit files, which
// ffmpeg cannot write. Each step is the inverse of a step of our decoder (js/alac.js), and
// make.mjs checks every file it writes with ffmpeg's own decoder, so that the writer and the
// reader are not judged by each other alone. It writes what the decoder must read: mono and
// stereo elements, the mid-side mix (mixRes 0 to 4), shifted-off low bytes (32 bits), predictor
// orders 0 to 8 and the first-order pre-pass (mode 15; mode 1 with `appleOnly`), verbatim frames
// (where compressing would be larger), a short last frame, and (with `appleOnly`) fill and data
// elements in front of the sound.

/** Bits, most significant first, into a growing buffer. */
class Bits {
  constructor() {
    this.buf = new Uint8Array(1 << 12);
    this.pos = 0;
  }

  /** `value` (two's complement for a negative one) in `n` bits, n at most 32. @param {number} value @param {number} n */
  put(value, n) {
    const u = ((value % 2 ** n) + 2 ** n) % 2 ** n;
    for (let i = n - 1; i >= 0; i--, this.pos++) {
      if (this.pos >> 3 >= this.buf.length) {
        const bigger = new Uint8Array(this.buf.length * 2);
        bigger.set(this.buf);
        this.buf = bigger;
      }
      if (Math.floor(u / 2 ** i) % 2) this.buf[this.pos >> 3] |= 0x80 >> (this.pos & 7);
    }
  }

  align() {
    this.pos = (this.pos + 7) & ~7;
  }

  bytes() {
    return this.buf.slice(0, (this.pos + 7) >> 3);
  }
}

/**
 * One adaptive Golomb code, as dyn_get_32bit (with `escape` = the sample size) and dyn_get
 * (`escape` = 16) read it: q ones and a zero, then k - 1 zero bits for no remainder or r + 1 in
 * k bits; nine ones and the value itself when q would be nine or more.
 * @param {Bits} w @param {number} code @param {number} m @param {number} k @param {number} escape
 */
function golomb(w, code, m, k, escape) {
  const q = k === 1 ? code : Math.floor(code / m);
  if (q >= 9) {
    w.put(0x1ff, 9);
    w.put(code, escape);
    return;
  }
  w.put(2 ** q - 1, q);
  w.put(0, 1);
  if (k === 1) return;
  const r = code - q * m;
  if (r === 0) w.put(0, k - 1);
  else w.put(r + 1, k);
}

/**
 * The residuals of one channel, as dyn_decomp reads them back (the same mean tracking and zero runs).
 * @param {Bits} w @param {Int32Array} values @param {number} chanBits @param {number} pb
 */
function residuals(w, values, chanBits, pb, { mb0 = 10, kb = 14 } = {}) {
  const wb = (1 << kb) - 1;
  let mb = mb0;
  let zmode = 0;
  for (let c = 0; c < values.length; ) {
    let k = 31 - Math.clz32((mb >>> 9) + 3);
    if (k > kb) k = kb;
    const nd = values[c] >= 0 ? 2 * values[c] : -2 * values[c] - 1;
    const code = nd - zmode;
    golomb(w, code, (1 << k) - 1, k, chanBits);
    c++;
    mb = (Math.imul(pb, nd) + mb - (Math.imul(pb, mb) >>> 9)) | 0;
    if (code > 0xffff) mb = 0xffff;
    zmode = 0;
    if ((mb << 2) >>> 0 < 512 && c < values.length) {
      zmode = 1;
      const kz = Math.clz32(mb) - 24 + ((mb + 16) >>> 6);
      let run = 0;
      while (c + run < values.length && values[c + run] === 0 && run < 65535) run++;
      golomb(w, run, ((1 << kz) - 1) & wb, kz, 16);
      c += run;
      if (run >= 65535) zmode = 0;
      mb = 0;
    }
  }
}

/**
 * The residuals that make unpc_block give back `x`: the same prediction and the same adaptation of
 * `coefs`, solved for the residual. Mode 1 adds the first-order pre-pass the decoder undoes first.
 * @param {Int32Array} x @param {number} order @param {number} mode @param {number} chanBits
 */
function predict(x, order, mode, chanBits, denshift = 9) {
  const sh = 32 - chanBits;
  const ext = (/** @type {number} */ v) => (v << sh) >> sh;
  const coefs = new Int16Array(32);
  coefs.set([1024, -512].slice(0, order)); // 2x[j-1] - x[j-2], over 2^9
  const header = coefs.slice(0, order);
  const pc = new Int32Array(x.length);
  pc[0] = x[0];
  if (order === 0) pc.set(x);
  for (let j = 1; j <= order && j < x.length; j++) pc[j] = ext(x[j] - x[j - 1]);
  const lim = order + 1;
  for (let j = lim; order && j < x.length; j++) {
    const top = x[j - lim];
    const p = j - 1;
    let sum = 0;
    for (let k = 0; k < order; k++) sum = (sum + Math.imul(coefs[k], x[p - k] - top)) | 0;
    let del0 = ext(x[j] - top - ((sum + (1 << (denshift - 1))) >> denshift));
    pc[j] = del0;
    const sign = (/** @type {number} */ v) => (v > 0 ? 1 : v < 0 ? -1 : 0);
    if (del0 > 0) {
      for (let k = order - 1; k >= 0; k--) {
        const dd = (top - x[p - k]) | 0;
        coefs[k] -= sign(dd);
        del0 = (del0 - Math.imul(order - k, Math.imul(sign(dd), dd) >> denshift)) | 0;
        if (del0 <= 0) break;
      }
    } else if (del0 < 0) {
      for (let k = order - 1; k >= 0; k--) {
        const dd = (top - x[p - k]) | 0;
        coefs[k] += sign(dd);
        del0 = (del0 - Math.imul(order - k, Math.imul(-sign(dd), dd) >> denshift)) | 0;
        if (del0 >= 0) break;
      }
    }
  }
  if (mode !== 0) for (let j = x.length - 1; j > 0; j--) pc[j] = ext(pc[j] - pc[j - 1]);
  return { pc, header };
}

/**
 * One packet: optional fill and data elements, one mono (SCE) or stereo (CPE) element, compressed
 * or verbatim, whichever is smaller, and the end tag.
 * @param {Int32Array[]} chans The frame's samples per channel.
 * @param {number} bits @param {number} frameLength
 * @param {{ order: number, mode: number, mixRes: number, extras?: boolean, verbatim?: boolean }} choice
 *   `verbatim`: allowed where it is smaller.
 */
function packet(chans, bits, frameLength, { order, mode, mixRes, extras, verbatim = true }) {
  const n = chans[0].length;
  const pair = chans.length === 2;
  const head = (/** @type {Bits} */ w, /** @type {number} */ flags) => {
    w.put(pair ? 1 : 0, 3); // ID_CPE or ID_SCE
    w.put(0, 4); // element instance
    w.put(0, 12); // unused
    w.put((n !== frameLength ? 8 : 0) | flags, 4); // partial frame, bytes shifted, escape
    if (n !== frameLength) w.put(n, 32);
  };
  // compressed
  const shiftBytes = bits === 32 ? 2 : 0;
  const shift = shiftBytes * 8;
  const chanBits = bits - shift + (pair ? 1 : 0);
  const hi = chans.map((ch) => ch.map((v) => v >> shift));
  const mixBits = 2;
  const mix = pair ? mixRes : 0;
  const uv = pair && mix ? [hi[0].map((l, i) => (mix * l + (4 - mix) * hi[1][i]) >> mixBits), hi[0].map((l, i) => l - hi[1][i])] : hi;
  const packed = new Bits();
  head(packed, shiftBytes << 1);
  packed.put(pair ? mixBits : 0, 8);
  packed.put(mix, 8);
  const predicted = uv.map((x) => predict(x, order, mode, chanBits));
  for (const { header } of predicted) {
    packed.put((mode << 4) | 9, 8); // mode, denShift
    packed.put((4 << 5) | order, 8); // pbFactor, number of coefficients
    for (const c of header) packed.put(c, 16);
  }
  for (let i = 0; i < n && shift; i++) for (const ch of chans) packed.put(ch[i] & 0xffff, shift);
  for (const { pc } of predicted) residuals(packed, pc, chanBits, 40);
  // verbatim
  const plain = new Bits();
  head(plain, 1);
  for (let i = 0; i < n; i++) for (const ch of chans) plain.put(ch[i], bits);
  const w = new Bits();
  if (extras) {
    w.put(6, 3); // a fill element of two bytes
    w.put(2, 4);
    w.put(0xa5c3, 16);
    w.put(4, 3); // a data stream element, byte-aligned, of three bytes
    w.put(0, 4);
    w.put(1, 1);
    w.put(3, 8);
    w.align();
    w.put(0x123456, 24);
  }
  const body = verbatim && plain.pos < packed.pos ? plain : packed;
  for (const byte of body.bytes().subarray(0, body.pos >> 3)) w.put(byte, 8);
  if (body.pos & 7) w.put(body.bytes()[body.pos >> 3] >> (8 - (body.pos & 7)), body.pos & 7);
  w.put(7, 3); // ID_END
  w.align();
  return w.bytes();
}

/** The choices of each frame, in turn (mode 15: the first-order pre-pass). */
const CHOICES = [
  { order: 4, mode: 0, mixRes: 0 },
  { order: 8, mode: 0, mixRes: 2 },
  { order: 4, mode: 15, mixRes: 1 },
  { order: 0, mode: 0, mixRes: 4 },
  { order: 6, mode: 15, mixRes: 3 },
];

/** @param {string} type @param {...Uint8Array} parts */
function box(type, ...parts) {
  const body = Buffer.concat(parts);
  const h = Buffer.alloc(8);
  h.writeUInt32BE(8 + body.length);
  h.write(type, 4, 'latin1');
  return Buffer.concat([h, body]);
}
/** @param {number} v */
const be32 = (v) => {
  const b = Buffer.alloc(4);
  b.writeUInt32BE(v >>> 0);
  return b;
};
/** @param {number[]} values @param {number} bytes */
const be = (values, bytes) => Buffer.concat(values.map((v) => (bytes === 2 ? Buffer.from([v >> 8, v & 255]) : be32(v))));

/**
 * An .m4a file of Apple Lossless sound: ftyp, moov (one sound track), mdat. Packets go into
 * chunks of 2, 2, then 1, so that stsc has more than one entry. `appleOnly` writes what Apple's
 * decoder reads and ffmpeg 8.0.1's does not, so the files ffmpeg checks have none of it: a fill and
 * a data stream element in front of the sound of the second packet (ffmpeg: "not yet
 * implemented"), mode 1 for the pre-pass (Apple's decoder runs it for every mode but 0;
 * ffmpeg's gave other samples for mode 1 and the same for mode 15), and verbatim frames in 32-bit
 * stereo (ffmpeg: "not yet implemented"; 32-bit mono ones it reads).
 * `bareConfig` writes the 'alac' box as the 24-byte config alone, without a version and flags.
 * @param {Int32Array} pcm Interleaved whole-number samples.
 * @param {{ bits: number, channels: number, rate: number, frameLength?: number, appleOnly?: boolean, bareConfig?: boolean }} format
 */
export function writeAlac(pcm, { bits, channels, rate, frameLength = 512, appleOnly = false, bareConfig = false }) {
  const frames = pcm.length / channels;
  const packets = [];
  for (let f = 0, i = 0; f < frames; f += frameLength, i++) {
    const n = Math.min(frameLength, frames - f);
    const chans = Array.from({ length: channels }, (_, c) => Int32Array.from({ length: n }, (_, t) => pcm[(f + t) * channels + c]));
    const choice = CHOICES[i % CHOICES.length];
    packets.push(packet(chans, bits, frameLength, appleOnly ? { ...choice, mode: choice.mode && 1, extras: i === 1 } : { ...choice, verbatim: !(channels === 2 && bits === 32) }));
  }
  return alacFile(packets, { bits, channels, rate, frameLength, frames, bareConfig });
}

/**
 * The .m4a file around ALAC packets (writeAlac's; a test also repeats one packet many times).
 * @param {Uint8Array[]} packets
 * @param {{ bits: number, channels: number, rate: number, frameLength: number, frames: number, bareConfig?: boolean }} format
 */
export function alacFile(packets, { bits, channels, rate, frameLength, frames, bareConfig = false }) {
  const sizes = packets.map((p) => p.length);
  const perChunk = [2, 2];
  const chunks = [];
  for (let at = 0, c = 0; at < packets.length; c++) {
    const take = Math.min(perChunk[c] ?? 1, packets.length - at);
    chunks.push(take);
    at += take;
  }
  const config = Buffer.concat([be32(frameLength), Buffer.from([0, bits, 40, 10, 14, channels]), be([255], 2), be32(sizes.reduce((a, s) => Math.max(a, s), 0)), be32(0), be32(rate)]);
  const stsc = [];
  chunks.forEach((n, c) => (stsc.length && stsc[stsc.length - 1][1] === n ? null : stsc.push([c + 1, n])));
  const moov = (/** @type {number} */ dataAt) => {
    const offsets = [];
    for (let c = 0, at = dataAt, p = 0; c < chunks.length; c++) {
      offsets.push(at);
      for (let k = 0; k < chunks[c]; k++, p++) at += sizes[p];
    }
    const last = frames - (packets.length - 1) * frameLength;
    const stts = last === frameLength ? [[packets.length, frameLength]] : [[packets.length - 1, frameLength], [1, last]];
    const full = (/** @type {string} */ type, /** @type {Buffer[]} */ ...parts) => box(type, be32(0), ...parts);
    const matrix = be([0x10000, 0, 0, 0, 0x10000, 0, 0, 0, 0x40000000], 4);
    const entry = box('alac', Buffer.alloc(6), be([1, 0, 0], 2), be32(0), be([channels, bits, 0, 0], 2), be32(rate * 65536), bareConfig ? box('alac', config) : full('alac', config));
    const stbl = box(
      'stbl',
      full('stsd', be32(1), entry),
      full('stts', be32(stts.length), ...stts.map((e) => be(e, 4))),
      full('stsc', be32(stsc.length), ...stsc.map(([first, n]) => be([first, n, 1], 4))),
      full('stsz', be32(0), be32(sizes.length), be(sizes, 4)),
      full('stco', be32(offsets.length), be(offsets, 4)),
    );
    const minf = box('minf', full('smhd', be32(0)), box('dinf', full('dref', be32(1), box('url ', be32(1)))), stbl);
    const hdlr = full('hdlr', be32(0), Buffer.from('soun'), Buffer.alloc(12), Buffer.from('SoundHandler\0'));
    const mdhd = full('mdhd', be([0, 0, rate, frames], 4), be([0x55c4, 0], 2));
    const ms = Math.round((frames / rate) * 1000);
    const tkhd = box('tkhd', be32(7), be([0, 0, 1, 0, ms, 0, 0], 4), be([0, 0, 0x0100, 0], 2), matrix, be([0, 0], 4));
    const mvhd = full('mvhd', be([0, 0, 1000, ms, 0x10000], 4), be([0x0100, 0], 2), Buffer.alloc(8), matrix, Buffer.alloc(24), be32(2));
    return box('moov', mvhd, box('trak', tkhd, box('mdia', mdhd, hdlr, minf)));
  };
  const ftyp = box('ftyp', Buffer.from('M4A '), be32(0), Buffer.from('M4A mp42isom'));
  const size = moov(0).length;
  return Buffer.concat([ftyp, moov(ftyp.length + size + 8), box('mdat', Buffer.concat(packets))]);
}
