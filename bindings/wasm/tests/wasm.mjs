// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The engine's WebAssembly module in Node, for the tests: the same file the
// browser loads (pkg/web-audio-kit.wasm, from `npm run build`).
import { readFileSync } from 'node:fs';
import { KINDS } from '../js/table.js';

export const bytes = readFileSync(new URL('../pkg/web-audio-kit.wasm', import.meta.url));
export const module = new WebAssembly.Module(bytes);
const KIND_NAMES = Object.keys(KINDS);

/** A fresh instance with an engine at `sampleRate` and `limits`, driven as the audio thread drives it. */
export function instance(sampleRate, limits) {
  const x = new WebAssembly.Instance(module, {}).exports;
  const l = limits;
  if (!x.eng_init(sampleRate, l.decks, l.tones, l.gains, l.splits, l.crossfaders, l.limiters, l.filters, l.pads, l.drums, l.synths, l.fx, l.trackSamples, l.soundSamples)) throw new Error('eng_init refused');
  const engine = {
    x,
    layout: Array.from({ length: x.eng_blocks() }, (_, b) => KIND_NAMES[x.eng_kind(b)]),
    glideFrames: x.eng_glide_frames(),
    rejected: 0,
    /** As processor.js does: with `relative`, frames count from the next block, or from the last message still queued for a block the batch names. */
    send(messages, { relative = false } = {}) {
      const list = [messages].flat();
      const base = relative ? Math.max(x.eng_frame(), ...list.map((m) => x.eng_wait(m.block, m.control, m.value))) : 0;
      for (const m of list) {
        const ev = [base + (m.frame ?? 0), m.block, m.control, m.value];
        this.rejected += 1 - x.eng_event(ev[0], ev[1], ev[2], ev[3]);
      }
    },
    /** Renders `frames` frames (a multiple of 128) and returns them interleaved. */
    render(frames) {
      const out = new Float32Array(2 * frames);
      for (let f = 0; f < frames; f += 128) {
        x.eng_render(128);
        const o = new Float32Array(x.memory.buffer, x.eng_out_ptr(), 256);
        for (let i = 0; i < 128; i++) {
          out[2 * (f + i)] = o[i];
          out[2 * (f + i) + 1] = o[128 + i];
        }
      }
      return out;
    },
  };
  return engine;
}

export { largestJump } from './measure.mjs';
