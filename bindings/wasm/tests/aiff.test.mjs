// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// Our AIFF reader against files that ffmpeg wrote (tests/fixtures/make.mjs).
import assert from 'node:assert/strict';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { decodeFile, isAiff, readAiff } from '../js/decode.js';
import { FIXTURES, FRAMES, sample } from './fixtures/samples.mjs';

const read = (name) => {
  const b = readFileSync(new URL(`./fixtures/${name}`, import.meta.url));
  return b.buffer.slice(b.byteOffset, b.byteOffset + b.byteLength);
};

test('every sample of the ffmpeg files reads back exactly', () => {
  for (const [file, bits, channels, rate] of FIXTURES) {
    const a = readAiff(read(file));
    assert.equal(a.sampleRate, rate, file);
    assert.equal(a.bits, bits, file);
    assert.equal(a.channels.length, channels, file);
    for (let c = 0; c < channels; c++) {
      assert.equal(a.channels[c].length, FRAMES, file);
      for (let i = 0; i < FRAMES; i++) {
        const want = Math.fround(sample(i, c, bits) / 2 ** (bits - 1));
        if (a.channels[c][i] !== want) assert.fail(`${file}: channel ${c}, frame ${i}: ${a.channels[c][i]} != ${want}`);
      }
    }
  }
});

test('other files are told apart, and broken ones refused', async () => {
  const wav = new TextEncoder().encode('RIFF\0\0\0\0WAVE').buffer;
  assert.equal(isAiff(wav), false);
  assert.equal(isAiff(read('s16-stereo-44100.aiff')), true);
  assert.throws(() => readAiff(wav), /not an AIFF/);
  // AIFF-C with a compression we do not read.
  const ulaw = new Uint8Array(read('s16-sowt-22050.aifc'));
  const at = Buffer.from(ulaw).indexOf('sowt');
  ulaw.set(new TextEncoder().encode('ulaw'), at);
  assert.throws(() => readAiff(ulaw.buffer), /its sound is µ-law telephone sound, which this reader does not read/);
  ulaw.set(new TextEncoder().encode('Xy12'), at);
  assert.throws(() => readAiff(ulaw.buffer), /its sound is stored as “Xy12”, which this reader does not read/);
  assert.throws(() => readAiff(new TextEncoder().encode('FORM\0\0\0\x04AIFF').buffer), /the AIFF file lacks its format details or its sound/);
  // Cut short: only the whole frames that are there.
  const cut = read('s16-stereo-44100.aiff').slice(0, 1000);
  assert.ok(readAiff(cut).channels[0].length < FRAMES);
  // The helper falls back to our reader when the browser's decoder refuses.
  const refusing = { decodeAudioData: () => Promise.reject(new Error('EncodingError')) };
  const d = await decodeFile(/** @type {any} */ (refusing), read('s24-mono-48000.aiff'));
  assert.equal(d.via, 'aiff reader');
  await assert.rejects(decodeFile(/** @type {any} */ (refusing), wav), /EncodingError/);
});
