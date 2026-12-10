// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The source sound of the Apple Lossless test files (made by make.mjs): silence, sharp steps,
// tones and white noise, computed with whole numbers only (an integer oscillator and xorshift
// noise), so that Node and every browser compute the same samples. The tests in Node and in the
// browser compare every decoded sample with these.

/** The sound's parts in order: [kind, frames]. */
export const PLANS = {
  // three full frames of 4096 samples (ffmpeg's frame) and a short last one of white noise
  long: [['silence', 2048], ['up', 1024], ['down', 1024], ['tone', 1024], ['silence', 3072], ['low', 1024], ['silence', 3072], ['noise', 300]],
  // one short frame (24 bits: ffmpeg keeps each sample's low byte apart, a byte per sample)
  short: [['silence', 300], ['up', 200], ['down', 200], ['tone', 600]],
  // for frames of 256 samples (alac-writer.mjs): four full frames, the fourth noise, and a short one
  small: [['silence', 128], ['up', 64], ['down', 64], ['tone', 256], ['low', 256], ['noise', 256], ['tone', 150]],
};

/**
 * The test files: name, bits, channels, sample rate, plan, and what made them (`ffmpeg`, or
 * `writer`, with its frame length, for the bit depths ffmpeg cannot write).
 * @type {{ file: string, bits: number, channels: number, rate: number, plan: keyof typeof PLANS, maker: 'ffmpeg' | 'writer', frameLength?: number, video?: boolean, faststart?: boolean }[]}
 */
export const ALAC_FIXTURES = [
  // moov at the end; a small video track first, so that the sound comes in chunks of different lengths
  { file: 'alac-s16-stereo-44100.m4a', bits: 16, channels: 2, rate: 44100, plan: 'long', maker: 'ffmpeg', video: true },
  { file: 'alac-s16-stereo-44100-faststart.m4a', bits: 16, channels: 2, rate: 44100, plan: 'long', maker: 'ffmpeg', faststart: true },
  { file: 'alac-s16-mono-22050.m4a', bits: 16, channels: 1, rate: 22050, plan: 'long', maker: 'ffmpeg' },
  { file: 'alac-s24-stereo-48000.m4a', bits: 24, channels: 2, rate: 48000, plan: 'short', maker: 'ffmpeg' },
  { file: 'alac-s20-stereo-44100.m4a', bits: 20, channels: 2, rate: 44100, plan: 'small', maker: 'writer', frameLength: 256 },
  { file: 'alac-s20-mono-48000.m4a', bits: 20, channels: 1, rate: 48000, plan: 'small', maker: 'writer', frameLength: 256 },
  { file: 'alac-s32-stereo-48000.m4a', bits: 32, channels: 2, rate: 48000, plan: 'small', maker: 'writer', frameLength: 256 },
  { file: 'alac-s32-mono-44100.m4a', bits: 32, channels: 1, rate: 44100, plan: 'small', maker: 'writer', frameLength: 256 },
];

/**
 * The source samples of a plan, interleaved, as whole numbers of `bits` bits.
 * @param {keyof typeof PLANS} plan
 * @param {number} channels
 * @param {number} bits
 */
export function sourcePcm(plan, channels, bits) {
  const parts = PLANS[plan];
  const frames = parts.reduce((n, [, f]) => n + Number(f), 0);
  const out = new Int32Array(frames * channels);
  const full = 2 ** (bits - 1) - 1;
  let seed = 0x2545f491;
  let i = 0;
  for (const [kind, length] of parts) {
    for (let c = 0; c < channels; c++) {
      // an integer oscillator ("magic circle": x -= y >> k; y += x >> k) from x = 0, y = level;
      // k 4, 3 and 6 sound about 440, 880 and 110 Hz at 44.1 kHz
      const k = kind === 'low' ? 6 : 4 - c;
      const level = Math.floor(full * (kind === 'low' ? 0.05 : kind === 'tone' ? 0.3 - 0.1 * c : 0.4));
      let x = 0;
      let y = level;
      for (let t = 0; t < Number(length); t++) {
        let s = 0;
        if (kind === 'up') s = c ? -level : level;
        else if (kind === 'down') s = c ? level : -level;
        else if (kind === 'tone' || kind === 'low') {
          x = (x - (y >> k)) | 0;
          y = (y + (x >> k)) | 0;
          s = x;
        } else if (kind === 'noise') {
          seed ^= seed << 13;
          seed ^= seed >>> 17;
          seed ^= seed << 5;
          s = seed >> (32 - bits); // full scale
        }
        out[(i + t) * channels + c] = s;
      }
    }
    i += Number(length);
  }
  return out;
}
