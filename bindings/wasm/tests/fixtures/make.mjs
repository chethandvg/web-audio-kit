// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// Makes the AIFF test files with ffmpeg, so that our reader is checked
// against files another program wrote. The samples follow `sample` in
// samples.mjs (the tests compute the same numbers); ffmpeg only changes the container.
// Run once, in this folder: node make.mjs   (needs ffmpeg on PATH; the files are kept in git)
import { execFileSync } from 'node:child_process';
import { rmSync, writeFileSync } from 'node:fs';
import { FIXTURES, FRAMES, sample } from './samples.mjs';

function wav(bits, channels, rate) {
  const bytes = bits / 8;
  const data = Buffer.alloc(FRAMES * channels * bytes);
  for (let i = 0; i < FRAMES; i++) {
    for (let c = 0; c < channels; c++) data.writeIntLE(sample(i, c, bits), (i * channels + c) * bytes, bytes);
  }
  const h = Buffer.alloc(44);
  h.write('RIFF', 0);
  h.writeUInt32LE(36 + data.length, 4);
  h.write('WAVEfmt ', 8);
  h.writeUInt32LE(16, 16);
  h.writeUInt16LE(1, 20);
  h.writeUInt16LE(channels, 22);
  h.writeUInt32LE(rate, 24);
  h.writeUInt32LE(rate * channels * bytes, 28);
  h.writeUInt16LE(channels * bytes, 32);
  h.writeUInt16LE(bits, 34);
  h.write('data', 36);
  h.writeUInt32LE(data.length, 40);
  return Buffer.concat([h, data]);
}

for (const [file, bits, channels, rate, codec] of FIXTURES) {
  writeFileSync('in.wav', wav(bits, channels, rate));
  execFileSync('ffmpeg', ['-v', 'error', '-y', '-i', 'in.wav', '-c:a', codec, '-f', 'aiff', file]);
  console.log('wrote', file);
}
rmSync('in.wav');
