// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// Makes the test files with ffmpeg (8.0.1 was used), so that our readers are checked against files
// another program wrote:
//   aiff     the AIFF files; the samples follow `sample` in samples.mjs, ffmpeg only changes the container;
//   alac     the Apple Lossless files of alac-source.mjs (the 20- and 32-bit ones, which ffmpeg cannot
//            write, with our test writer alac-writer.mjs); ffmpeg decodes every one again, which must
//            give the source exactly; alac.json keeps the SHA-256 of the source and of ffmpeg's decode;
//   formats  formats.json: the first bytes of a tiny file of each kind formatOf names (for MP4, up
//            to just past its moov box; otherwise the shortest head, 512 bytes to 4 KB, named right).
// Run in this folder: node make.mjs [aiff] [alac] [formats]   (needs ffmpeg on PATH; the files are kept in git)
import { execFileSync } from 'node:child_process';
import { createHash } from 'node:crypto';
import { readFileSync, rmSync, writeFileSync } from 'node:fs';
import { formatOf } from '../../js/decode.js';
import { boxes } from '../../js/mp4.js';
import { ALAC_FIXTURES, sourcePcm } from './alac-source.mjs';
import { writeAlac } from './alac-writer.mjs';
import { FIXTURES, FRAMES, sample } from './samples.mjs';

const asked = process.argv.slice(2);
const want = (/** @type {string} */ part) => !asked.length || asked.includes(part);
const ffmpeg = (/** @type {string[]} */ ...args) => execFileSync('ffmpeg', ['-v', 'error', '-y', ...args], { maxBuffer: 1 << 28 });
const exact = ['-fflags', '+bitexact', '-flags', '+bitexact']; // no version text in the files
/** SHA-256 of whole-number samples as little-endian 32-bit integers. @param {Int32Array} ints */
const sha = (ints) => createHash('sha256').update(new Uint8Array(ints.buffer, ints.byteOffset, ints.byteLength)).digest('hex');

/**
 * A WAV file of interleaved whole-number samples.
 * @param {Int32Array} pcm @param {number} bits @param {number} channels @param {number} rate
 */
function wav(pcm, bits, channels, rate) {
  const bytes = bits / 8;
  const data = Buffer.alloc(pcm.length * bytes);
  pcm.forEach((s, i) => data.writeIntLE(s, i * bytes, bytes));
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

if (want('aiff')) {
  for (const [file, bits, channels, rate, codec] of FIXTURES) {
    const pcm = Int32Array.from({ length: FRAMES * Number(channels) }, (_, k) => sample(Math.floor(k / Number(channels)), k % Number(channels), Number(bits)));
    writeFileSync('in.wav', wav(pcm, Number(bits), Number(channels), Number(rate)));
    ffmpeg('-i', 'in.wav', '-c:a', String(codec), '-f', 'aiff', String(file));
    console.log('wrote', file);
  }
}

if (want('alac')) {
  /** @type {Record<string, object>} */
  const manifest = {};
  for (const f of ALAC_FIXTURES) {
    const pcm = sourcePcm(f.plan, f.channels, f.bits);
    const frames = pcm.length / f.channels;
    if (f.maker === 'writer') {
      writeFileSync(f.file, writeAlac(pcm, f));
    } else {
      writeFileSync('in.wav', wav(pcm, f.bits, f.channels, f.rate));
      const video = f.video ? ['-f', 'lavfi', '-i', `color=c=black:s=16x16:r=5:d=${(frames / f.rate).toFixed(2)}`] : [];
      const maps = f.video ? ['-map', '0:v', '-map', '1:a', '-c:v', 'libx264', '-preset', 'ultrafast'] : [];
      ffmpeg(...video, '-i', 'in.wav', ...maps, '-c:a', 'alac', ...(f.bits === 24 ? ['-sample_fmt', 's32p'] : []), ...(f.faststart ? ['-movflags', '+faststart'] : []), ...exact, f.file);
    }
    // ffmpeg's own decode, left-justified in 32 bits, as whole numbers of the file's bits
    const raw = ffmpeg('-i', f.file, '-map', '0:a', '-f', 's32le', '-c:a', 'pcm_s32le', '-');
    const decoded = new Int32Array(raw.buffer.slice(raw.byteOffset, raw.byteOffset + raw.length)).map((v) => v >> (32 - f.bits));
    if (decoded.length !== pcm.length || decoded.some((v, i) => v !== pcm[i])) throw new Error(`${f.file}: ffmpeg's decode differs from the source`);
    manifest[f.file] = { frames, source: sha(pcm), ffmpeg: sha(decoded) };
    console.log('wrote', f.file, readFileSync(f.file).length, 'bytes; ffmpeg decodes it to the source exactly');
  }
  writeFileSync('alac.json', `${JSON.stringify(manifest, null, 2)}\n`);
}

/** Tiny files of each kind formatOf names: file name, what formatOf must say, ffmpeg's output options. */
const FORMATS = [
  ['pcm.wav', 'WAV', ['-c:a', 'pcm_s16le']],
  ['float.wav', 'WAV (floating point)', ['-c:a', 'pcm_f32le']],
  ['mulaw.wav', 'WAV (µ-law)', ['-c:a', 'pcm_mulaw']],
  ['ima.wav', 'WAV (IMA ADPCM)', ['-c:a', 'adpcm_ima_wav']],
  ['s24-3ch.wav', 'WAV', ['-c:a', 'pcm_s24le', '-ac', '3']], // WAVE_FORMAT_EXTENSIBLE, PCM inside
  ['pcm.aiff', 'AIFF', ['-c:a', 'pcm_s16be']],
  ['sowt.aifc', 'AIFF-C', ['-c:a', 'pcm_s16le', '-f', 'aiff']],
  ['ulaw.aifc', 'AIFF-C (µ-law telephone sound)', ['-c:a', 'pcm_mulaw', '-f', 'aiff']],
  ['x.flac', 'FLAC', ['-c:a', 'flac']],
  ['x.mp3', 'MP3', ['-c:a', 'libmp3lame', '-b:a', '64k']], // with an ID3v2 tag in front
  ['x.mp2', 'MP2 (MPEG audio layer II)', ['-c:a', 'mp2']],
  ['x.aac', 'AAC (ADTS)', ['-c:a', 'aac']],
  ['opus.ogg', 'Ogg Opus', ['-c:a', 'libopus']],
  ['vorbis.ogg', 'Ogg Vorbis', ['-c:a', 'libvorbis']],
  ['flac.oga', 'Ogg FLAC', ['-c:a', 'flac']],
  ['opus.webm', 'WebM', ['-c:a', 'libopus']],
  ['flac.mka', 'Matroska', ['-c:a', 'flac']],
  ['x.caf', 'Core Audio Format (CAF)', ['-c:a', 'pcm_s16le']],
  ['aac.m4a', 'AAC', ['-c:a', 'aac', '-movflags', '+faststart']],
  ['aac.mov', 'AAC', ['-c:a', 'aac', '-movflags', '+faststart']],
  ['mp3.mp4', 'MP3', ['-c:a', 'libmp3lame', '-f', 'mp4', '-movflags', '+faststart']], // 'mp4a' with MP3's object type
  ['pcm.mov', 'uncompressed PCM', ['-c:a', 'pcm_s16le', '-movflags', '+faststart']], // 'sowt'
  ['alaw.mov', 'A-law telephone sound', ['-c:a', 'pcm_alaw', '-movflags', '+faststart']],
  ['amr.3gp', 'AMR (phone voice recording)', ['-c:a', 'libopencore_amrnb', '-ar', '8000', '-ac', '1', '-movflags', '+faststart']], // 'samr'
  ['alac.m4a', 'Apple Lossless (ALAC)', ['-c:a', 'alac', '-movflags', '+faststart']],
  ['flac.mp4', 'FLAC', ['-c:a', 'flac', '-strict', '-2', '-movflags', '+faststart']],
  ['opus.mp4', 'Opus', ['-c:a', 'libopus', '-strict', '-2', '-movflags', '+faststart']],
  ['ac3.mp4', 'Dolby Digital (AC-3)', ['-c:a', 'ac3', '-movflags', '+faststart']],
  ['eac3.m4a', 'Dolby Digital Plus (E-AC-3)', ['-c:a', 'eac3', '-f', 'mp4', '-movflags', '+faststart']],
  ['video.mp4', null, ['-c:v', 'libx264', '-preset', 'ultrafast', '-movflags', '+faststart']], // no sound track
];

if (want('formats')) {
  const tone = ['-f', 'lavfi', '-i', 'sine=f=440:d=0.05:r=48000', '-ac', '2'];
  const picture = ['-f', 'lavfi', '-i', 'color=c=black:s=16x16:r=5:d=0.4'];
  /** @type {Record<string, { expect: string | null, base64: string }>} */
  const out = {};
  for (const [name, expect, args] of FORMATS) {
    const file = `fmt-${name}`;
    ffmpeg(...(name === 'video.mp4' ? picture : tone), .../** @type {string[]} */ (args), ...exact, file);
    const b = readFileSync(file);
    const moov = /\.(m4a|mp4|mov|3gp)$/.test(String(name)) ? boxes(b, 0, b.length).find((x) => x.type === 'moov') : undefined;
    // MP4: up to just past its moov box; others: the shortest head of 512 bytes to 4 KB that is named
    // right (MP2 needs its second frame header)
    const keep = moov ? moov.end + 16 : ([512, 1024, 2048].find((n) => formatOf(b.subarray(0, n)) === expect) ?? 4096);
    out[String(name)] = { expect: /** @type {string | null} */ (expect), base64: b.subarray(0, Math.min(keep, b.length)).toString('base64') };
    rmSync(file);
  }
  writeFileSync('formats.json', `${JSON.stringify(out, null, 1)}\n`);
  console.log('wrote formats.json:', Object.keys(out).length, 'kinds');
}
rmSync('in.wav', { force: true });
