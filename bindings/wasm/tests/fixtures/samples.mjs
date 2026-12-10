// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The samples of the AIFF test files (made by make.mjs with ffmpeg); the
// tests in Node and in the browser compute the same numbers.

/**
 * The test's sample `i` of channel `c` at `bits` bits, as an integer.
 * @param {number} i
 * @param {number} c
 * @param {number} bits
 */
export function sample(i, c, bits) {
  const span = 2 ** bits;
  return ((i * 7919 * (bits === 24 ? 257 : 1) + c * 3001) % span) - span / 2;
}

/** The files: name, bits, channels, sample rate, ffmpeg codec. */
export const FIXTURES = [
  ['s16-stereo-44100.aiff', 16, 2, 44100, 'pcm_s16be'],
  ['s24-mono-48000.aiff', 24, 1, 48000, 'pcm_s24be'],
  ['s16-sowt-22050.aifc', 16, 2, 22050, 'pcm_s16le'],
];
export const FRAMES = 1500;
