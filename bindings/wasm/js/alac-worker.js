// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The module Worker in which decodeFile (decode.js) runs our Apple Lossless reader, so that the page
// stays responsive while a long file decodes. It says "ready" once it has started; then it takes
// { bytes, maxSamples } and answers with the sound (its one output buffer handed over, not copied)
// or with the reason it could not be read, the Error's name (RangeError when the memory is not
// there, TooLongError past maxSamples) and its own fields (a TooLongError's frames, rate and
// channels), which the page gives back to its caller.

import { readAlac } from './mp4.js';

const scope = /** @type {any} */ (globalThis);
scope.onmessage = (/** @type {MessageEvent<{ bytes: ArrayBuffer, maxSamples?: number }>} */ e) => {
  try {
    const { sampleRate, channels, bits } = readAlac(e.data.bytes, { maxSamples: e.data.maxSamples });
    scope.postMessage({ sampleRate, channels, bits }, [channels[0].buffer]);
  } catch (err) {
    const fields = err instanceof Error ? { ...err } : {}; // its own fields: no stack, no cause
    scope.postMessage({ ...fields, error: String(/** @type {any} */ (err)?.message ?? err), name: String(/** @type {any} */ (err)?.name ?? 'Error') });
  }
};
scope.postMessage('ready');
