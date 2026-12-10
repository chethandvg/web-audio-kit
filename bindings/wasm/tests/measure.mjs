// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The click measure, for the tests in Node and in the browser (the Rust tests
// in tests/no_click.rs use the same one).

/**
 * The largest jump between neighbouring samples of one channel of interleaved
 * stereo `x`, over frames `from` to `to`.
 * @param {ArrayLike<number>} x
 * @param {number} [from]
 * @param {number} [to]
 */
export function largestJump(x, from = 1, to = x.length / 2) {
  let worst = 0;
  for (let f = Math.max(1, from); f < Math.min(to, x.length / 2); f++) {
    for (let c = 0; c < 2; c++) worst = Math.max(worst, Math.abs(x[2 * f + c] - x[2 * (f - 1) + c]));
  }
  return worst;
}

/**
 * The bound around an event at frame `f`: the sound's own largest step in the
 * steady stretches before and after, plus 2 · its peak / the glide (the most a
 * straight crossfade over `glide` frames can add).
 * @param {ArrayLike<number>} x
 * @param {number} f
 * @param {number} glide
 */
export function clickBound(x, f, glide) {
  const own = Math.max(largestJump(x, f - 3000, f - 100), largestJump(x, f + 3 * glide, f + 3 * glide + 3000));
  let peak = 0;
  for (let i = 2 * Math.max(0, f - 3000); i < Math.min(x.length, 2 * (f + 3 * glide + 3000)); i++) peak = Math.max(peak, Math.abs(x[i]));
  return { own, bound: own + (2 * peak) / glide };
}

/**
 * Every message frame of a script after 0, with the largest jump around it and its bound.
 * @param {ArrayLike<number>} x
 * @param {{ frame?: number }[]} messages
 * @param {number} glide
 */
export function clicks(x, messages, glide) {
  const frames = [...new Set(messages.map((m) => m.frame ?? 0).filter((f) => f > 0))];
  return frames.map((f) => ({ frame: f, jump: largestJump(x, f - 64, f + 2 * glide + 64), ...clickBound(x, f, glide) }));
}
