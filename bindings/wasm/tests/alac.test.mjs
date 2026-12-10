// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// Our Apple Lossless reader (js/alac.js, js/mp4.js) against files that ffmpeg 8.0.1 wrote or
// decoded (tests/fixtures/make.mjs), against broken and hostile files, its worker's messages, the
// length from the header, and soundFormat and formatOf (js/decode.js).
import assert from 'node:assert/strict';
import { createHash } from 'node:crypto';
import { readFileSync } from 'node:fs';
import { test } from 'node:test';
import { MAX_FRAME_LENGTH, alacStats } from '../js/alac.js';
import { decodeFile, formatOf, readAiff, soundFormat } from '../js/decode.js';
import { samplesOf } from '../js/device.js';
import { boxes, findBox, isAlac, mp4Header, packetTable, readAlac, readAlacIntegers, soundHeader, soundTrack } from '../js/mp4.js';
import { ALAC_FIXTURES, sourcePcm } from './fixtures/alac-source.mjs';
import { alacFile, writeAlac } from './fixtures/alac-writer.mjs';

const fixture = (name) => new Uint8Array(readFileSync(new URL(`./fixtures/${name}`, import.meta.url)));
const json = (name) => JSON.parse(readFileSync(new URL(`./fixtures/${name}`, import.meta.url), 'utf8'));
const MANIFEST = json('alac.json');
const FORMATS = json('formats.json');
const sha = (ints) => createHash('sha256').update(new Uint8Array(ints.buffer, ints.byteOffset, ints.byteLength)).digest('hex');
const interleaved = (channels) => {
  const n = channels.length;
  const out = new Int32Array(channels[0].length * n);
  channels.forEach((ch, c) => ch.forEach((v, i) => (out[i * n + c] = v)));
  return out;
};
const firstDifference = (a, b) => (a.length !== b.length ? `${a.length} samples, not ${b.length}` : a.findIndex((v, i) => v !== b[i]));
const refusing = { decodeAudioData: () => Promise.reject(new Error('EncodingError')) };
/** The 'alac' box inside the sound track's sample entry, and where its 24-byte config starts. */
const alacBox = (b) => {
  const { entry } = soundTrack(b);
  const box = boxes(b, entry.body + 28, entry.end).find((x) => x.type === 'alac');
  return { box, config: box.body + 4 };
};

test('every sample of every ALAC file equals its source and ffmpeg 8.0.1\'s decode, as whole numbers and as floats', () => {
  const seen = alacStats();
  for (const f of ALAC_FIXTURES) {
    const bytes = fixture(f.file);
    const stats = alacStats();
    const r = readAlacIntegers(bytes, { stats });
    const want = sourcePcm(f.plan, f.channels, f.bits);
    assert.deepEqual([r.sampleRate, r.bits, r.channels.length], [f.rate, f.bits, f.channels], f.file);
    const got = interleaved(r.channels);
    assert.equal(firstDifference(got, want), -1, `${f.file}: the first sample that differs from the source`);
    assert.equal(sha(want), MANIFEST[f.file].source, `${f.file}: the source as make.mjs made it`);
    assert.equal(sha(got), MANIFEST[f.file].ffmpeg, `${f.file}: equal to ffmpeg's decode`);
    const floats = readAlac(bytes);
    const scale = 2 ** (f.bits - 1);
    const bad = floats.channels.findIndex((ch, c) => ch.some((v, i) => v !== Math.fround(want[i * f.channels + c] / scale)));
    assert.equal(bad, -1, `${f.file}: the floats are the samples over 2^${f.bits - 1}`);
    for (const key of ['compressed', 'escape', 'mixed', 'shifted', 'mode31', 'partial']) seen[key] += stats[key];
    seen.orders.push(...stats.orders);
  }
  // what the files made the decoder do
  assert.ok(seen.escape >= 5 && seen.mixed > 0 && seen.shifted > 0 && seen.mode31 > 0 && seen.partial === ALAC_FIXTURES.length, JSON.stringify(seen));
  for (const order of [0, 4, 5, 6, 8]) assert.ok(seen.orders.includes(order), `prediction order ${order}`);
});

test('what only Apple\'s decoder reads: fill and data elements, mode 1, verbatim 32-bit stereo', () => {
  for (const [channels, bits] of [[2, 32], [1, 20], [2, 16]]) {
    const want = sourcePcm('small', channels, bits);
    const stats = alacStats();
    const r = readAlacIntegers(writeAlac(want, { bits, channels, rate: 48000, frameLength: 256, appleOnly: true }), { stats });
    assert.equal(firstDifference(interleaved(r.channels), want), -1, `${channels} channels, ${bits} bits`);
    assert.ok(stats.skipped === 2 && stats.escape === 1 && stats.mode31 > 0, JSON.stringify(stats));
  }
});

test('the MP4 walk: moov after or before mdat, the sound track after a video track, two stsc entries, co64', () => {
  const late = fixture('alac-s16-stereo-44100.m4a');
  const early = fixture('alac-s16-stereo-44100-faststart.m4a');
  const order = (b) => boxes(b, 0, b.length).map((x) => x.type).filter((t) => t === 'moov' || t === 'mdat');
  assert.deepEqual(order(late), ['mdat', 'moov']);
  assert.deepEqual(order(early), ['moov', 'mdat']);
  const moov = boxes(late, 0, late.length).find((x) => x.type === 'moov');
  const traks = boxes(late, moov.body, moov.end).filter((x) => x.type === 'trak');
  assert.equal(traks.length, 2, 'a video track and the sound track');
  const track = soundTrack(late);
  assert.ok(track.stbl.start > traks[1].start, 'the sound track is the second');
  const stsc = boxes(late, track.stbl.body, track.stbl.end).find((x) => x.type === 'stsc');
  assert.ok(new DataView(late.buffer, late.byteOffset).getUint32(stsc.body + 4) >= 2, 'stsc has more than one entry');
  // co64: the moov at the end grows by four bytes for each chunk, and the offsets stay right
  const stco = boxes(late, track.stbl.body, track.stbl.end).find((x) => x.type === 'stco');
  const v = new DataView(late.buffer, late.byteOffset);
  const chunks = v.getUint32(stco.body + 4);
  const co64 = new Uint8Array(stco.end - stco.start + 4 * chunks);
  const w = new DataView(co64.buffer);
  w.setUint32(0, co64.length);
  co64.set(new TextEncoder().encode('co64'), 4);
  w.setUint32(12, chunks);
  for (let c = 0; c < chunks; c++) w.setUint32(16 + 8 * c + 4, v.getUint32(stco.body + 8 + 4 * c));
  const copy = new Uint8Array(late.length + 4 * chunks);
  copy.set(late.subarray(0, stco.start));
  copy.set(co64, stco.start);
  copy.set(late.subarray(stco.end), stco.start + co64.length);
  // every box that holds stco grows by the same amount
  const grow = new DataView(copy.buffer);
  const holders = [];
  for (let start = 0, end = late.length; ; ) {
    const b = boxes(late, start, end).find((x) => x.start <= stco.start && stco.end <= x.end);
    if (!b || b.start === stco.start) break;
    holders.push(b);
    [start, end] = [b.body, b.end];
  }
  for (const b of holders) grow.setUint32(b.start, v.getUint32(b.start) + 4 * chunks);
  assert.deepEqual(holders.map((b) => b.type), ['moov', 'trak', 'mdia', 'minf', 'stbl']);
  const from64 = readAlacIntegers(copy);
  assert.ok(boxes(copy, soundTrack(copy).stbl.body, soundTrack(copy).stbl.end).some((x) => x.type === 'co64'));
  assert.equal(firstDifference(interleaved(from64.channels), sourcePcm('long', 2, 16)), -1, 'co64 reads the same samples');
});

test('refused with a plain reason: fragmented MP4, more than two channels, other bit depths, missing settings, not ALAC', () => {
  const good = fixture('alac-s16-stereo-44100-faststart.m4a');
  const patched = (at, bytes) => {
    const copy = good.slice();
    copy.set(bytes, at);
    return copy;
  };
  const moof = new Uint8Array(good.length + 8);
  moof.set(good);
  moof.set([0, 0, 0, 8, 0x6d, 0x6f, 0x6f, 0x66], good.length);
  assert.throws(() => readAlac(moof), /its sound is stored in fragments \(a streaming form of MP4\)/);
  const { box, config } = alacBox(good);
  assert.deepEqual([new DataView(good.buffer).getUint32(config), good[config + 5], good[config + 9]], [4096, 16, 2], 'the config found');
  assert.throws(() => readAlac(patched(config + 9, [6])), /it has 6 channels, and only mono and stereo are read/);
  assert.throws(() => readAlac(patched(config + 5, [8])), /8-bit samples/);
  // packets longer than 16384 frames (Apple's ReadMe: not supported) are refused in plain words; 16384 is taken
  const length = (n) => patched(config, [n >>> 24, (n >> 16) & 255, (n >> 8) & 255, n & 255]);
  assert.equal(MAX_FRAME_LENGTH, 16384);
  assert.throws(() => readAlac(length(16385)), /^Error: its sound is stored in blocks of more than 16,384 samples, more than Apple Lossless allows$/);
  assert.throws(() => readAlac(length(0)), /its Apple Lossless settings are damaged/);
  assert.throws(() => readAlac(length(16384)), /the file is damaged \d+:\d\d into its sound/, 'read with 16384, then a packet does not fit');
  assert.throws(() => readAlac(patched(box.start + 4, new TextEncoder().encode('xxxx'))), /settings are missing/);
  // read both ways: the 24-byte config with and without a version and flags in front
  const want = sourcePcm('small', 2, 20);
  for (const bareConfig of [false, true]) {
    const file = writeAlac(want, { bits: 20, channels: 2, rate: 44100, frameLength: 256, bareConfig });
    assert.equal(alacBox(file).box.end - alacBox(file).box.body, bareConfig ? 24 : 28);
    assert.equal(firstDifference(interleaved(readAlacIntegers(file).channels), want), -1, `bareConfig ${bareConfig}`);
  }
  const aac = Buffer.from(FORMATS['aac.m4a'].base64, 'base64');
  assert.equal(isAlac(aac), false);
  assert.throws(() => readAlac(aac), /not an Apple Lossless/);
  assert.throws(() => readAlac(new TextEncoder().encode('RIFF\0\0\0\0WAVE')), /not an Apple Lossless/);
});

/** Every message the reader gave the broken copies. */
const told = new Set();
/** Words that are no plain words for the person who reads the message. */
const JARGON = /residual|element|moof|mvex|COMM|SSND|stsz|stsc|stco|sample table|packet|cookie|header/i;

/**
 * Runs the reader on a broken copy: it must give a result or throw a plain Error (no TypeError or
 * RangeError, which would mean a read outside the file or a bad length), and a result's floats
 * must be finite and within -1 to 1.
 */
function survives(bytes, what) {
  let r;
  try {
    r = readAlac(bytes);
  } catch (err) {
    assert.equal(err.constructor, Error, `${what}: ${err.stack}`);
    told.add(err.message.replace(/\d+/g, 'N'));
    return 'refused';
  }
  for (const ch of r.channels) for (const x of ch) if (!(x >= -1 && x <= 1)) assert.fail(`${what}: a sample ${x}`);
  return 'read';
}

test('broken files: cut at many places, and bytes changed at random, end in a result or a plain Error', { timeout: 120_000 }, (t) => {
  let seed = 0x9e3779b9;
  const random = () => ((seed = (Math.imul(seed, 1664525) + 1013904223) >>> 0) / 2 ** 32);
  const tally = { read: 0, refused: 0 };
  t.after(() => t.diagnostic(`broken copies: ${JSON.stringify(tally)}`));
  for (const name of ['alac-s16-stereo-44100-faststart.m4a', 'alac-s16-stereo-44100.m4a', 'alac-s32-stereo-48000.m4a', 'alac-s24-stereo-48000.m4a']) {
    const good = fixture(name);
    for (let cut = 0; cut < good.length; cut += 7) tally[survives(good.subarray(0, cut), `${name} cut at ${cut}`)]++;
    for (let trial = 0; trial < 250; trial++) {
      const copy = good.slice();
      const flips = 1 + Math.floor(random() * 8);
      for (let k = 0; k < flips; k++) copy[Math.floor(random() * copy.length)] ^= 1 + Math.floor(random() * 255);
      tally[survives(copy, `${name} trial ${trial}`)]++;
    }
  }
  assert.ok(tally.read > 100 && tally.refused > 100, JSON.stringify(tally));
  t.diagnostic(`the messages: ${[...told].join(' | ')}`);
  for (const m of told) assert.doesNotMatch(m, JARGON, 'a message in plain words');
});

test('a file cut inside its sound gives the whole packets before the cut', () => {
  const good = fixture('alac-s16-stereo-44100-faststart.m4a');
  const all = readAlacIntegers(good).channels[0].length;
  const cut = readAlacIntegers(good.subarray(0, good.length - 1500)).channels[0];
  assert.ok(cut.length > 0 && cut.length < all && cut.length % 4096 === 0, `${cut.length} of ${all} frames`);
});

test('decodeFile: our ALAC reader where the browser refuses; a broken ALAC file names the reader', async () => {
  const bytes = fixture('alac-s20-stereo-44100.m4a');
  const d = await decodeFile(/** @type {any} */ (refusing), bytes.buffer.slice(bytes.byteOffset, bytes.byteOffset + bytes.byteLength));
  assert.deepEqual([d.via, d.bits, d.sampleRate, d.channels[0].length], ['alac reader', 20, 44100, 1174]);
  // moov first, then the file ends before its first packet is whole
  const early = fixture('alac-s16-stereo-44100-faststart.m4a');
  const broken = early.slice(0, boxes(early, 0, early.length).find((x) => x.type === 'moov').end + 20);
  await assert.rejects(decodeFile(/** @type {any} */ (refusing), broken.buffer), (err) => err.reader === 'alac reader' && /it is cut short before its sound begins/.test(err.message));
  // with the moov at the end and the end cut off, nothing says it is ALAC: the browser's error stays
  await assert.rejects(decodeFile(/** @type {any} */ (refusing), fixture('alac-s16-mono-22050.m4a').slice(0, 900).buffer), /EncodingError/);
  await assert.rejects(decodeFile(/** @type {any} */ (refusing), new ArrayBuffer(64)), /EncodingError/);
  // a limit in samples, counted as a deck keeps them (samplesOf): both of our readers refuse a
  // larger sound by name, with its frames, rate and channels, before they read it; the length is
  // rounded up and the length allowed down, so the two never read the same
  const tooLong = (err, frames, reader) => err.name === 'TooLongError' && err.reader === reader && err.frames === frames && err.rate === 44100 && err.channels === 2 && /^it lasts 0:01, more than the 0:00 of 44\.1 kHz stereo sound allowed here$/.test(err.message);
  await assert.rejects(decodeFile(/** @type {any} */ (refusing), bytes.slice().buffer, { maxSamples: 2 * 1174 - 1 }), (err) => tooLong(err, 1174, 'alac reader'));
  assert.equal((await decodeFile(/** @type {any} */ (refusing), bytes.slice().buffer, { maxSamples: 2 * 1174 })).channels[0].length, 1174, 'exactly the samples allowed are read');
  const aiff = fixture('s16-stereo-44100.aiff');
  await assert.rejects(decodeFile(/** @type {any} */ (refusing), aiff.slice().buffer, { maxSamples: 2999 }), (err) => tooLong(err, 1500, 'aiff reader'));
  assert.equal(readAiff(aiff.slice().buffer, { maxSamples: 3000 }).channels[0].length, 1500, 'a sound within the limit is read');
});

/** A file of `count` copies of one packet of 16384 frames of stereo silence: hours of sound in a few MB. */
function silence(count) {
  const one = writeAlac(new Int32Array(2 * 16384), { bits: 16, channels: 2, rate: 44100, frameLength: 16384 });
  const { offsets, sizes } = packetTable(one, soundTrack(one).stbl);
  const packet = one.subarray(offsets[0], offsets[0] + sizes[0]);
  return alacFile(Array(count).fill(packet), { bits: 16, channels: 2, rate: 44100, frameLength: 16384, frames: count * 16384 });
}

test('the header, and limits that come before any memory is asked for', async () => {
  // mp4Header reads the box headers and the moov box only: the length, the rate and the channels,
  // and the reader's limit counts the same frames as the decoded sound has
  for (const f of ALAC_FIXTURES) {
    const bytes = fixture(f.file);
    let read = 0;
    const blob = { size: bytes.length, slice: (from, to) => ({ arrayBuffer: async () => (read += Math.min(to, bytes.length) - from, bytes.slice(from, to).buffer) }) };
    const frames = sourcePcm(f.plan, f.channels, f.bits).length / f.channels;
    const head = await mp4Header(/** @type {any} */ (blob));
    assert.deepEqual([head.format, head.rate, head.channels], ['alac', f.rate, f.channels], f.file);
    assert.ok(Math.abs(head.seconds - frames / f.rate) < 1e-9, f.file);
    const moov = findBox(bytes, 0, bytes.length, 'moov');
    assert.ok(read <= moov.end - moov.start + 64, `${f.file}: read ${read} bytes for its header; its moov box is ${moov.end - moov.start}`);
    // exactly a deck's count: mono counts each frame once, stereo twice
    assert.equal(readAlac(bytes, { maxSamples: samplesOf(frames, f.channels) }).channels[0].length, frames, f.file);
    assert.throws(() => readAlac(bytes, { maxSamples: samplesOf(frames, f.channels) - 1 }), (err) => err.name === 'TooLongError' && err.frames === frames, f.file);
  }
  assert.equal(await mp4Header(new Blob([new TextEncoder().encode('RIFF\0\0\0\0WAVEfmt ')])), null);
  // the rate and channels of other sound: from the sample entry; a 96 kHz ALAC from its settings
  const head = (name) => Buffer.from(FORMATS[name].base64, 'base64');
  assert.deepEqual(['aac.m4a', 'eac3.m4a', 'pcm.mov', 'amr.3gp'].map((n) => [soundHeader(head(n)).rate, soundHeader(head(n)).channels]), [[48000, 2], [48000, 2], [48000, 2], [8000, 1]]);
  const hires = writeAlac(sourcePcm('small', 2, 24), { bits: 24, channels: 2, rate: 96000, frameLength: 256 });
  assert.deepEqual([soundHeader(hires).rate, soundHeader(hires).channels], [96000, 2]);
  assert.throws(() => readAlac(hires, { maxSamples: 100 }), (err) => err.rate === 96000 && /of 96 kHz stereo sound allowed here$/.test(err.message));
  // a too-long sound: 200 000 packets of 16384 frames, 20.6 hours in 8 MB, is told by its header and
  // refused before it is read (never read it without a limit: that asks for 26 GB of floats)
  const long = silence(200_000);
  assert.ok(long.length < 9e6, `${long.length} bytes`);
  assert.equal(Math.round((await mp4Header(new Blob([long]))).seconds), Math.round((200_000 * 16384) / 44100));
  const tenMinutes = samplesOf(10 * 60 * 44100, 2);
  let before = process.memoryUsage().arrayBuffers;
  let t0 = performance.now();
  assert.throws(() => readAlac(long, { maxSamples: tenMinutes }), (err) => err.name === 'TooLongError' && /^it lasts \d+:\d\d, more than the 10:00 of 44\.1 kHz stereo sound allowed here$/.test(err.message));
  const refusedMs = performance.now() - t0;
  assert.ok(refusedMs < 500, `refused in ${refusedMs} ms`);
  assert.ok(process.memoryUsage().arrayBuffers - before < 32e6, 'no output buffer was asked for');
  // that file with every byte after its first packet's start called a packet of its own (stsz "every
  // packet 1 byte, 2^32 - 1 of them", stsc "2^32 - 1 packets a chunk"): counted, and refused, before
  // its tables (12 bytes a packet: 6.4 million packets, 77 MB here) are asked for
  const crafted = long.slice();
  const st = soundTrack(crafted).stbl;
  const dv = new DataView(crafted.buffer);
  const stszBox = findBox(crafted, st.body, st.end, 'stsz');
  const stscBox = findBox(crafted, st.body, st.end, 'stsc');
  dv.setUint32(stszBox.body + 4, 1);
  dv.setUint32(stszBox.body + 8, 0xffffffff);
  dv.setUint32(stscBox.body + 4, 1);
  dv.setUint32(stscBox.body + 12, 0xffffffff);
  let counted = 0;
  const stop = (n) => {
    counted = n;
    throw new Error('stop');
  };
  assert.throws(() => packetTable(crafted, st, stop), /stop/);
  before = process.memoryUsage().arrayBuffers;
  t0 = performance.now();
  assert.throws(() => readAlac(crafted, { maxSamples: tenMinutes }), (err) => err.name === 'TooLongError');
  assert.ok(counted > 6e6, `${counted} packets counted`);
  assert.ok(process.memoryUsage().arrayBuffers - before < 32e6, `no tables were asked for (${performance.now() - t0} ms)`);
  // stsz "every packet 1 byte, 2^32 - 1 of them": the tables hold only the packets the file places
  const late = fixture('alac-s16-stereo-44100.m4a').slice();
  const stsz = findBox(late, soundTrack(late).stbl.body, soundTrack(late).stbl.end, 'stsz');
  new DataView(late.buffer).setUint32(stsz.body + 4, 1);
  new DataView(late.buffer).setUint32(stsz.body + 8, 0xffffffff);
  const table = packetTable(late, soundTrack(late).stbl);
  assert.ok(table.offsets.length === table.count && table.count < 100, `${table.count} packets kept, arrays of ${table.offsets.length}`);
  // a million empty boxes inside moov after the tracks: the search stops at what it looks for
  const good = fixture('alac-s16-stereo-44100-faststart.m4a');
  const moov = findBox(good, 0, good.length, 'moov');
  const filler = new Uint8Array(8 * 2 ** 20);
  for (let i = 0; i < filler.length; i += 8) filler.set([0, 0, 0, 8, 0x66, 0x72, 0x65, 0x65], i);
  const crowded = new Uint8Array(good.length + filler.length);
  crowded.set(good.subarray(0, moov.end));
  crowded.set(filler, moov.end);
  crowded.set(good.subarray(moov.end), moov.end + filler.length);
  new DataView(crowded.buffer).setUint32(moov.start, moov.end - moov.start + filler.length);
  t0 = performance.now();
  assert.deepEqual([isAlac(crowded), formatOf(crowded)], [true, 'Apple Lossless (ALAC)']);
  const crowdedMs = performance.now() - t0;
  assert.ok(crowdedMs < 200, `isAlac and formatOf with a million boxes: ${crowdedMs} ms`);
});

test('the worker says when it started, and gives back the sound or the reason with its name and fields', async () => {
  /** @type {any[]} */
  const posted = [];
  globalThis.postMessage = (message) => posted.push(message);
  try {
    await import('../js/alac-worker.js');
    assert.equal(posted.shift(), 'ready');
    const send = (bytes, maxSamples) => /** @type {any} */ (globalThis).onmessage({ data: { bytes, maxSamples } }) ?? posted.shift();
    const sound = send(fixture('alac-s16-mono-22050.m4a'));
    assert.deepEqual([sound.sampleRate, sound.bits, sound.channels.length, sound.channels[0].length], [22050, 16, 1, 12588]);
    const { error, ...refused } = send(silence(200_000), samplesOf(10 * 60 * 44100, 2));
    assert.match(error, /^it lasts \d+:\d\d, more than the 10:00 of 44\.1 kHz stereo sound allowed here$/);
    assert.deepEqual(refused, { name: 'TooLongError', frames: 200_000 * 16384, rate: 44100, channels: 2 });
    assert.deepEqual(send(new Uint8Array(16)), { error: 'it is not an Apple Lossless (ALAC) file', name: 'Error' });
  } finally {
    delete globalThis.postMessage;
    delete globalThis.onmessage;
  }
});

test('formatOf names what is inside a file', () => {
  for (const [name, { expect, base64 }] of Object.entries(FORMATS)) assert.equal(formatOf(Buffer.from(base64, 'base64')), expect, name);
  const head = (name) => Buffer.from(FORMATS[name].base64, 'base64');
  assert.equal(head('x.mp3').subarray(0, 3).toString(), 'ID3', 'the MP3 sample has an ID3v2 tag in front');
  assert.equal(head('s24-3ch.wav').readUInt16LE(20), 0xfffe, 'the 3-channel WAV sample is WAVE_FORMAT_EXTENSIBLE');
  // sample entries ffmpeg cannot write: the E-AC-3 header with its entry renamed
  const renamed = (code) => {
    const b = Buffer.from(head('eac3.m4a'));
    const track = soundTrack(b);
    b.write(code, track.entry.start + 4, 'latin1');
    return b;
  };
  assert.equal(formatOf(renamed('ac-4')), 'Dolby AC-4');
  assert.equal(formatOf(renamed('in24')), 'uncompressed PCM');
  assert.equal(formatOf(renamed('ulaw')), 'µ-law telephone sound');
  assert.equal(formatOf(renamed('qdm2')), '“qdm2” sound');
  assert.equal(formatOf(renamed('\x00\x01\x02\x03')), null);
  for (const f of ALAC_FIXTURES) assert.equal(formatOf(fixture(f.file)), 'Apple Lossless (ALAC)', f.file);
  assert.equal(formatOf(fixture('s16-stereo-44100.aiff')), 'AIFF');
  assert.equal(formatOf(fixture('s16-sowt-22050.aifc')), 'AIFF-C');
  // things that only start like MPEG audio: UTF-16 text (FF FE), a JPEG picture; and MP2 with no second frame to confirm it
  const utf16 = Buffer.from('﻿hello, this is text', 'utf16le');
  for (const [what, bytes] of [['UTF-16 text', utf16], ['JPEG', Uint8Array.from([0xff, 0xd8, 0xff, 0xe0, 0, 16, 74, 70, 73, 70])], ['MP2, one frame', head('x.mp2').subarray(0, 512)]]) assert.equal(formatOf(bytes), null, what);
  for (const unknown of [new Uint8Array(0), new Uint8Array(3), Uint8Array.from({ length: 2000 }, (_, i) => (i * 7919) % 251)]) assert.equal(formatOf(unknown), null);
  // the media types to ask a browser about; none where a type would name only the container
  // (Firefox answers "maybe" for audio/x-matroska and still refuses to decode FLAC in it)
  const types = Object.fromEntries(['x.mp3', 'mp3.mp4', 'aac.m4a', 'eac3.m4a', 'alac.m4a', 'mulaw.wav', 'vorbis.ogg', 'x.flac', 'pcm.aiff', 'ulaw.aifc', 'flac.mka', 'opus.webm', 'x.caf'].map((n) => [n, soundFormat(head(n))?.type]));
  assert.deepEqual(types, {
    'x.mp3': 'audio/mpeg',
    'mp3.mp4': 'audio/mp4; codecs="mp4a.6B"',
    'aac.m4a': 'audio/mp4; codecs="mp4a.40.2"',
    'eac3.m4a': 'audio/mp4; codecs="ec-3"',
    'alac.m4a': 'audio/mp4; codecs="alac"',
    'mulaw.wav': 'audio/wav; codecs="7"',
    'vorbis.ogg': 'audio/ogg; codecs="vorbis"',
    'x.flac': 'audio/flac',
    'pcm.aiff': 'audio/aiff',
    'ulaw.aifc': null,
    'flac.mka': null,
    'opus.webm': null,
    'x.caf': null,
  });
});
