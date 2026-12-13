// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The engine test page: a tone and a deck through a crossfader to the output,
// with a split and a limiter that can be added, removed and switched off while
// it plays. `window.wak` holds the hooks the browser tests call (tests/browser/run.mjs).
import { DEFAULT_LIMITS, Engine, KINDS, Rig, capabilities, compileEngine, connectRoute, decodeFile, engineLimits, outputDelay, pcm16, readAlac, setOutputOffset, settings, startFromTap, watchSound, askPlayback } from '../js/index.js';
import { clicks } from '../tests/measure.mjs';
import { FIXTURES, FRAMES, sample } from '../tests/fixtures/samples.mjs';
import { ALAC_FIXTURES, sourcePcm } from '../tests/fixtures/alac-source.mjs';

const $ = (/** @type {string} */ id) => /** @type {HTMLElement} */ (document.getElementById(id));
const sleep = (/** @type {number} */ ms) => new Promise((r) => setTimeout(r, ms));
const BANDS = ['low', 'mid', 'high'];

/** @type {AudioContext} */
let ctx;
/** @type {Engine} */
let engine;
/** @type {Rig} */
let rig;
let wasm;
let device;
let session = 'absent';
const ids = { tone: -1, gainA: -1, deck: -1, gainB: -1, xf: -1, split: -1, limiter: -1 };

const wak = /** @type {any} */ (window).wak = { ready: false, failed: null, ids };

async function start() {
  if (ctx) return;
  $('status').textContent = 'Starting…';
  try {
    ctx = new AudioContext({ latencyHint: 'interactive' });
    session = askPlayback();
    await startFromTap(ctx);
    device = settings();
    Object.assign($('offset'), { min: device.offsetRangeMs[0], max: device.offsetRangeMs[1] });
    wasm = await compileEngine();
    engine = await Engine.create(ctx, wasm, { limits: engineLimits(device, ctx.sampleRate), readingsPerSecond: device.readingsPerSecond });
    engine.node.connect(ctx.destination);
    wak.probe = await engine.ready;
    rig = new Rig(engine);
    ids.tone = rig.add('tone', { controls: { freq: 440, level: 0.3 } });
    ids.gainA = rig.add('gain', { a: ids.tone });
    ids.deck = rig.add('deck');
    ids.gainB = rig.add('gain', { a: ids.deck });
    ids.xf = rig.add('crossfader', { a: ids.gainA, b: ids.gainB, controls: { x: 0 }, into: [[0, 'in_a']] });
    watchSound(ctx, ({ context, needsTap }) => {
      $('again').hidden = !needsTap;
      $('status').textContent = needsTap ? `Sound stopped (${context}). Tap "Start again".` : 'Playing.';
    });
    wak.mute = new URLSearchParams(location.search).has('mute');
    if (wak.mute) rig.set(0, 'on', 0);
    $('status').textContent = 'Playing.';
    /** @type {HTMLButtonElement} */ ($('start')).disabled = true;
    showDevice();
    requestAnimationFrame(draw);
    wak.ready = true;
  } catch (err) {
    wak.failed = String(/** @type {Error} */ (err)?.message ?? err);
    $('status').textContent = `Could not start: ${wak.failed}`;
  }
}

function showDevice() {
  const d = outputDelay(ctx, device);
  const rows = {
    'Context': `${ctx.state}, ${ctx.sampleRate} Hz`,
    'Audio session': session,
    'Browser delay': `base ${fmt(d.baseLatency)}, output ${fmt(d.outputLatency)}`,
    'Delay with offset': `${d.totalMs.toFixed(1)} ms`,
    'Module handed over as': engine.handoff,
    'Shared memory': capabilities().sharedArrayBuffer ? 'available' : 'not used (not needed)',
  };
  $('device').replaceChildren(...Object.entries(rows).flatMap(([k, v]) => [Object.assign(document.createElement('dt'), { textContent: k }), Object.assign(document.createElement('dd'), { textContent: v })]));
}
const fmt = (/** @type {number | null} */ s) => (s === null ? 'not reported' : `${(s * 1000).toFixed(1)} ms`);

/** Draws a meter for every present block from the latest readings. */
function draw() {
  const box = $('meters');
  const present = rig.blocks.map((b, id) => ({ ...b, id })).filter((b) => b.present);
  if (box.childElementCount !== present.length || box.dataset.ids !== present.map((b) => b.id).join()) {
    box.dataset.ids = present.map((b) => b.id).join();
    box.replaceChildren(...present.map((b) => {
      const row = document.createElement('div');
      row.className = 'meter';
      row.innerHTML = `<span>${b.kind} ${b.id}</span><span class="bars">${BANDS.map((n, i) => `<i style="--c: var(--${n})" title="${n}" data-b="${i}"></i>`).join('')}</span><span class="pos"></span>`;
      row.dataset.id = String(b.id);
      return row;
    }));
  }
  for (const row of /** @type {NodeListOf<HTMLElement>} */ (box.querySelectorAll('.meter'))) {
    const r = engine.reading(Number(row.dataset.id));
    if (!r) continue;
    row.querySelectorAll('i').forEach((el, i) => { /** @type {HTMLElement} */ (el).style.transform = `scaleX(${Math.min(1, 2 * [r.low, r.mid, r.high][i])})`; });
    /** @type {HTMLElement} */ (row.querySelector('.pos')).textContent = rig.blocks[Number(row.dataset.id)].kind === 'deck' ? `${(r.position / ctx.sampleRate).toFixed(2)} s` : '';
  }
  requestAnimationFrame(draw);
}

/** @param {HTMLButtonElement} b @param {boolean} on */
const press = (b, on) => b.setAttribute('aria-pressed', String(on));
/** @param {string} act */
const button = (act) => /** @type {HTMLButtonElement} */ (document.querySelector(`[data-act="${act}"]`));

const actions = {
  'tone-on': (/** @type {HTMLButtonElement} */ b) => { const on = b.getAttribute('aria-pressed') !== 'true'; rig.switch(ids.tone, on); press(b, on); },
  'split-add': (/** @type {HTMLButtonElement} */ b) => {
    if (ids.split < 0) { ids.split = rig.insert('split', ids.tone); b.textContent = 'Remove'; press(button('split-on'), true); }
    else { rig.remove(ids.split); ids.split = -1; b.textContent = 'Add'; press(button('split-on'), false); press(button('split-kill'), false); }
    button('split-on').disabled = button('split-kill').disabled = ids.split < 0;
  },
  'split-on': (/** @type {HTMLButtonElement} */ b) => { const on = b.getAttribute('aria-pressed') !== 'true'; rig.switch(ids.split, on); press(b, on); },
  'split-kill': (/** @type {HTMLButtonElement} */ b) => { const k = b.getAttribute('aria-pressed') !== 'true'; rig.set(ids.split, 'kill_low', k ? 1 : 0); press(b, k); },
  'limiter-add': (/** @type {HTMLButtonElement} */ b) => {
    if (ids.limiter < 0) { ids.limiter = rig.insert('limiter', ids.xf); b.textContent = 'Remove'; press(button('limiter-on'), true); }
    else { rig.remove(ids.limiter); ids.limiter = -1; b.textContent = 'Add'; press(button('limiter-on'), false); }
    button('limiter-on').disabled = ids.limiter < 0;
  },
  'limiter-on': (/** @type {HTMLButtonElement} */ b) => { const on = b.getAttribute('aria-pressed') !== 'true'; rig.switch(ids.limiter, on); press(b, on); },
  'deck-play': (/** @type {HTMLButtonElement} */ b) => { const on = b.getAttribute('aria-pressed') !== 'true'; rig.set(ids.deck, 'play', on ? 1 : 0); press(b, on); b.textContent = on ? 'Pause' : 'Play'; },
};

$('start').addEventListener('click', start);
$('again').addEventListener('click', () => startFromTap(ctx));
for (const [act, fn] of Object.entries(actions)) button(act).addEventListener('click', (e) => ctx && fn(/** @type {HTMLButtonElement} */ (e.currentTarget)));
$('freq').addEventListener('input', (e) => ctx && rig.set(ids.tone, 'freq', Number(/** @type {HTMLInputElement} */ (e.target).value)));
$('rate').addEventListener('input', (e) => ctx && rig.set(ids.deck, 'rate', Number(/** @type {HTMLInputElement} */ (e.target).value)));
$('x').addEventListener('input', (e) => ctx && rig.set(ids.xf, 'x', Number(/** @type {HTMLInputElement} */ (e.target).value)));
$('offset').addEventListener('change', (e) => { if (setOutputOffset(Number(/** @type {HTMLInputElement} */ (e.target).value))) { device = settings(); showDevice(); } });
$('file').addEventListener('change', async (e) => {
  const f = /** @type {HTMLInputElement} */ (e.target).files?.[0];
  if (!f || !ctx) return;
  $('status').textContent = `Reading ${f.name}…`;
  try {
    const track = await decodeFile(ctx, await f.arrayBuffer());
    await pause(ids.deck);
    const ack = await engine.load(ids.deck, track, { chunkSamples: device.chunkSamples, window: device.loadWindow });
    button('deck-play').disabled = !ack.ok;
    $('status').textContent = ack.ok ? `Loaded ${f.name} (${track.via}).` : 'The deck refused the track.';
  } catch (err) {
    $('status').textContent = `Could not read ${f.name}: ${/** @type {Error} */ (err).message}`;
  }
});

/** Pauses a deck and waits out its glide, so that a load is not refused. @param {number} deck */
async function pause(deck) {
  if (rig.value(deck, 'play') === 1) {
    rig.set(deck, 'play', 0);
    press(button('deck-play'), false);
    button('deck-play').textContent = 'Play';
    await sleep(30);
  }
}

// ---- Hooks for the browser tests ----

/** Counts the readings for `ms`. @param {number} ms */
wak.readingsRate = async (ms) => {
  let n = 0;
  const off = engine.on('r', () => n++);
  const t = performance.now();
  await sleep(ms);
  off();
  return { received: n, perSecond: (n * 1000) / (performance.now() - t) };
};

/** The tone's band readings at each frequency. @param {number[]} freqs */
wak.toneBands = async (freqs) => {
  const out = [];
  for (const hz of freqs) {
    rig.set(ids.tone, 'freq', hz);
    await sleep(400);
    const r = /** @type {any} */ (engine.reading(ids.tone));
    const levels = BANDS.map((b) => r[b]);
    out.push({ hz, levels, loudest: BANDS[levels.indexOf(Math.max(...levels))] });
  }
  rig.set(ids.tone, 'freq', 440);
  return out;
};

/** Adds, removes and switches blocks while the tone plays, and checks the engine took every message. */
wak.live = async () => {
  await engine.stats();
  const log = [];
  const step = async (/** @type {string} */ what, /** @type {() => void} */ act) => {
    act();
    await sleep(200);
    log.push({ what, refused: engine.refused, rejected: engine.rejected });
  };
  let split = -1;
  let lim = -1;
  await step('insert a split after the tone', () => (split = rig.insert('split', ids.tone)));
  const splitOn = engine.reading(split);
  await step('kill its low band', () => rig.set(split, 'kill_low', 1));
  await step('switch the split off', () => rig.switch(split, false));
  await step('insert a limiter after the crossfader', () => (lim = rig.insert('limiter', ids.xf)));
  const limOn = engine.reading(lim);
  // A filter after the tone: in the middle it passes the tone; turned to a low-pass at 80 Hz it
  // takes the tone down; turned across the middle to a high-pass, then removed.
  let filter = -1;
  await step('insert a filter after the tone', () => (filter = rig.insert('filter', ids.tone)));
  const filterOpen = /** @type {any} */ (engine.reading(filter)).mid;
  await step('turn it to a low-pass at 80 Hz', () => rig.set(filter, 'filter', -0.8));
  const filterShut = /** @type {any} */ (engine.reading(filter)).mid;
  await step('turn it across the middle to a high-pass', () => rig.set(filter, 'filter', 0.3));
  await step('remove the filter', () => rig.remove(filter));
  // Two operations in one go on the same blocks: the gain lands after the split's removal rewires its reader.
  let swap = -1;
  await step('remove the split and at once put a gain in its place', () => {
    rig.remove(split);
    swap = rig.insert('gain', ids.tone);
  });
  await step('silence that gain', () => rig.set(swap, 'gain', 0));
  const after = /** @type {any} */ (engine.reading(ids.gainA)); // silent only if it reads the new gain, as the Rig says
  const swapLevel = after.low + after.mid + after.high;
  await step('remove that gain', () => rig.remove(swap));
  await step('switch the tone off', () => rig.switch(ids.tone, false));
  await step('switch the tone on', () => rig.switch(ids.tone, true));
  await step('remove the limiter', () => rig.remove(lim));
  await sleep(100);
  const stats = await engine.stats();
  return { log, splitLevel: splitOn && splitOn.mid, splitAfter: engine.reading(split), limiterLevel: limOn && limOn.mid, filterOpen, filterShut, swapLevel, refused: engine.refused, rejected: engine.rejected, stats, present: rig.blocks.filter((b) => b.present).length };
};

/**
 * Decodes the test track with the browser, loads it into the deck while the
 * tone plays, and measures the deck's speed from the readings.
 * @param {string} url
 */
wak.deck = async (url) => {
  await engine.stats();
  const bytes = await (await fetch(url)).arrayBuffer();
  let t = performance.now();
  const track = await decodeFile(ctx, bytes);
  const decodeMs = performance.now() - t;
  await pause(ids.deck);
  const ack = await engine.load(ids.deck, track, { chunkSamples: device.chunkSamples, window: device.loadWindow });
  const loadStats = await engine.stats();
  const speed = async (/** @type {number} */ rate) => {
    rig.set(ids.deck, 'rate', rate);
    rig.set(ids.deck, 'play', 1);
    await sleep(300);
    const a = /** @type {any} */ (engine.reading(ids.deck));
    await sleep(1000);
    const b = /** @type {any} */ (engine.reading(ids.deck));
    return { rate, measured: (b.position - a.position) / (b.frame - a.frame) / (track.sampleRate / ctx.sampleRate) };
  };
  const speeds = [await speed(1.08), await speed(-1), await speed(0.92)];
  await pause(ids.deck);
  return { via: track.via, frames: track.channels[0].length, sampleRate: track.sampleRate, decodeMs, ack, loadStats, speeds };
};

/**
 * Loads a 5-minute track (the decoded test track 10 times) into the deck while
 * the tone plays and the page is kept busy 50 ms of every 100 ms.
 * @param {string} url
 */
wak.longLoad = async (url) => {
  const one = await decodeFile(ctx, await (await fetch(url)).arrayBuffer());
  const n = one.channels[0].length;
  const channels = one.channels.slice(0, 2).map((c) => {
    const long = new Float32Array(n * 10);
    for (let k = 0; k < 10; k++) long.set(c, k * n);
    return long;
  });
  await pause(ids.deck);
  await engine.stats();
  const busy = setInterval(() => { const t = performance.now(); while (performance.now() < t + 50); }, 100);
  const ack = await engine.load(ids.deck, { sampleRate: one.sampleRate, channels }, { chunkSamples: device.chunkSamples, window: device.loadWindow });
  clearInterval(busy);
  const stats = await engine.stats();
  return { seconds: (channels[0].length / one.sampleRate), ack, stats };
};

/** Reads each AIFF test file through the decoder helper. */
wak.aiff = async () => {
  const out = [];
  for (const [file, bits, channels, rate] of FIXTURES) {
    const d = await decodeFile(ctx, await (await fetch(`../tests/fixtures/${file}`)).arrayBuffer());
    let wrong = 0;
    if (d.via === 'aiff reader') {
      for (let c = 0; c < channels; c++) for (let i = 0; i < FRAMES; i++) wrong += Number(d.channels[c][i] !== Math.fround(sample(i, c, Number(bits)) / 2 ** (Number(bits) - 1)));
    }
    out.push({ file, via: d.via, sampleRate: d.sampleRate, rate, frames: d.channels[0].length, channels: d.channels.length, wrong });
  }
  return out;
};

/** Each Apple Lossless test file: whether the browser's own decoder reads it, then the decoder helper, every sample. */
wak.alac = async () => {
  const out = [];
  for (const f of ALAC_FIXTURES) {
    const bytes = await (await fetch(`../tests/fixtures/${f.file}`)).arrayBuffer();
    let browser = 'read';
    await ctx.decodeAudioData(bytes.slice(0)).catch((/** @type {Error} */ err) => (browser = `refused (${err.name})`));
    const d = await decodeFile(ctx, bytes);
    const want = sourcePcm(f.plan, f.channels, f.bits);
    const scale = 2 ** (f.bits - 1);
    let wrong = 0;
    d.channels.forEach((ch, c) => ch.forEach((x, i) => (wrong += Number(x !== Math.fround(want[i * f.channels + c] / scale)))));
    out.push({ file: f.file, browser, via: d.via, sampleRate: d.sampleRate, rate: f.rate, frames: d.channels[0].length, want: want.length / f.channels, wrong });
  }
  return out;
};

/**
 * Decodes a 5-minute ALAC file twice on the page (the whole decode blocks it; the first run
 * includes compiling), then through decodeFile, which reads it in a worker, while a timer measures
 * the longest pause of the page.
 * @param {string} url
 */
wak.alacSpeed = async (url) => {
  const bytes = await (await fetch(url)).arrayBuffer();
  const pageMs = [];
  let onPage;
  for (let run = 0; run < 2; run++) {
    const t = performance.now();
    onPage = readAlac(bytes);
    pageMs.push(Math.round(performance.now() - t));
  }
  let longest = 0;
  let last = performance.now();
  let ticking = true;
  const tick = () => {
    const now = performance.now();
    longest = Math.max(longest, now - last);
    last = now;
    if (ticking) setTimeout(tick, 0);
  };
  tick();
  const t = performance.now();
  const d = await decodeFile(ctx, bytes);
  const workerMs = Math.round(performance.now() - t);
  ticking = false;
  const a = /** @type {NonNullable<typeof onPage>} */ (onPage);
  const same = d.channels.length === a.channels.length && d.channels.every((ch, c) => ch.length === a.channels[c].length && ch.every((x, i) => x === a.channels[c][i]));
  return { seconds: Math.round(a.channels[0].length / a.sampleRate), mb: Math.round(bytes.byteLength / 1e5) / 10, via: d.via, pageMs, workerMs, longestPauseMs: Math.round(longest), same };
};

/** Suspends the context and checks that the device module asks for a tap, then starts again. */
wak.suspend = async () => {
  /** @type {string[]} */
  const seen = [];
  let asked = false;
  const stop = watchSound(ctx, (s) => { seen.push(s.context); asked ||= s.needsTap; });
  await ctx.suspend();
  await sleep(150);
  const resumed = await startFromTap(ctx);
  await sleep(150);
  stop();
  return { asked, resumed, states: seen, delay: outputDelay(ctx, device) };
};

/**
 * Renders a message script in an OfflineAudioContext and compares it with the
 * native render (pkg/answers), every channel the script names (2, or 4 with the
 * headphones: then the engine's node has four channels, as a page with
 * headphones makes it), and measures clicks around each message on each pair.
 * @param {string} name
 */
wak.offline = async (name) => {
  const script = await (await fetch(`../../../tests/scripts/${name}.json`)).json();
  const answer = new Float32Array(await (await fetch(`../pkg/answers/${name}.f32`)).arrayBuffer());
  const page = /** @type {any} */ (new WebAssembly.Instance(wasm.module, {}).exports);
  const preload = (script.tracks ?? []).map((/** @type {any} */ t) => {
    const frames = Math.floor(t.sampleRate * t.seconds);
    const ptr = page.eng_material(t.sampleRate, frames);
    return { block: t.block, channels: 2, sampleRate: t.sampleRate, data: new Int16Array(page.memory.buffer, ptr, frames * 2).slice() };
  });
  // Built-in sounds for pads and drum machines, made by the engine on the page as natively, rounded to 16 bits as the page sends them.
  for (const t of script.sounds ?? []) {
    preload.push({ block: t.block, sound: t.sound, channels: 1, sampleRate: script.sampleRate, data: pcm16([kitSound(page, t.kit, script.sampleRate)]) });
  }
  const ch = script.channels ?? 2;
  const off = new OfflineAudioContext(ch, script.frames, script.sampleRate);
  const rooms = (script.rooms ?? []).map((/** @type {any} */ r) => [r.block, r.frames]);
  const e = await Engine.create(off, wasm, { limits: { ...DEFAULT_LIMITS, ...(script.limits ?? {}) }, preload, rooms, messages: script.messages, channels: ch });
  off.destination.channelInterpretation = 'discrete';
  e.node.connect(off.destination);
  const t = performance.now();
  const buffer = await off.startRendering();
  const ms = performance.now() - t;
  await sleep(100);
  const rows = Array.from({ length: ch }, (_, c) => buffer.getChannelData(c));
  // each pair of channels (1 and 2, then 3 and 4) as interleaved stereo, for the click measure
  const pairs = Array.from({ length: ch / 2 }, () => new Float32Array(2 * script.frames));
  let maxAbs = 0;
  let differ = 0;
  for (let i = 0; i < script.frames; i++) {
    for (let c = 0; c < ch; c++) {
      const v = rows[c][i];
      pairs[c >> 1][2 * i + (c & 1)] = v;
      const d = Math.abs(v - answer[ch * i + c]);
      if (d > maxAbs) maxAbs = d;
      if (d !== 0) differ++;
    }
  }
  const glide = Math.round(script.sampleRate * 0.005);
  const events = pairs.flatMap((x) => clicks(x, script.messages, glide));
  const worst = events.reduce((w, ev) => Math.max(w, ev.jump / ev.bound), 0);
  return { error: e.error, frames: script.frames, channels: ch, samples: ch * script.frames, answerSamples: answer.length, maxAbs, differ, renderMs: ms, refused: e.refused, rejected: e.rejected, clicks: { events: events.length, over: events.filter((ev) => ev.jump > ev.bound).length, worstShareOfBound: worst } };
};

/**
 * What reaches a destination of two channels from a node of four (0.1, 0.2, 0.4, 0.8) through connectRoute,
 * for each two-channel route, as set and with the destination mixing four channels down ("speakers"), as a
 * browser that ignored "discrete" would. Channels 1 and 2 must stay 0.1 and 0.2.
 */
wak.routeMix = async () => {
  const out = [];
  for (const route of /** @type {const} */ (['master', 'split'])) {
    for (const mixes of [false, true]) {
      const off = new OfflineAudioContext(2, 1024, 48000);
      const node = off.createChannelMerger(4);
      [0.1, 0.2, 0.4, 0.8].forEach((v, i) => {
        const c = off.createConstantSource();
        c.offset.value = v;
        c.connect(node, 0, i);
        c.start();
      });
      await connectRoute(/** @type {any} */ (off), node, route);
      if (mixes) off.destination.channelInterpretation = 'speakers';
      const b = await off.startRendering();
      out.push({ route, mixes, out: [b.getChannelData(0)[500], b.getChannelData(1)[500]] });
    }
  }
  return out;
};

/**
 * Built-in sound `index` made by an instance of the engine on the page (`eng_kit`), as float samples.
 * @param {any} page The instance's exports.
 * @param {number} index
 * @param {number} rate
 */
function kitSound(page, index, rate) {
  const n = page.eng_kit(index, rate);
  return new Float32Array(page.memory.buffer, page.eng_kit_ptr(), n).slice();
}

/**
 * The players on the live engine: built-in sounds load into the pads and the drum machine through the
 * host; a hit snapped to the beat begins on the first frame of that beat (the pads' reading against the
 * clock's); the drum machine steps through the bar; the synth's notes sound. It also measures the time
 * from a note sent by the page to its first sample on the audio thread, and to the speaker as the
 * browser reports its output (getOutputTimestamp, or outputLatency where that is missing).
 */
wak.players = async () => {
  await engine.stats();
  const page = /** @type {any} */ (new WebAssembly.Instance(wasm.module, {}).exports);
  const rate = ctx.sampleRate;
  const sound = (/** @type {number} */ i) => ({ sampleRate: rate, channels: [kitSound(page, i, rate)] });
  const pads = rig.add('pads', { controls: { level: 0.5, snap: 1 }, into: [[0, 'in_b']] });
  const drums = rig.add('drums', { controls: { level: 0.5, steps_1: 0x1111, steps_3: 0xffff } });
  const synth = rig.add('synth', { controls: { level: 0.3 } });
  const loads = [await engine.load(pads, sound(11), { sound: 0 })];
  for (let k = 0; k < 4; k++) loads.push(await engine.load(drums, sound(k), { sound: k }));
  rig.set(0, 'tempo', 120);
  await sleep(200);
  rig.set(pads, 'hit', 0);
  await sleep(1300); // a beat at 120 BPM is half a second
  const clockR = /** @type {any} */ (engine.reading(0));
  const started = /** @type {any} */ (engine.reading(pads)).position;
  const per = (60 * rate) / 120;
  const beat = clockR.position + (started - clockR.frame) / per; // the desk's place on that frame
  const onBeat = Math.ceil(clockR.frame + (Math.round(beat) - clockR.position) * per - 1e-6) === started;
  // The drum machine's level is the loudest reading over the bar, never one moment: the kick (sound 0, 0.4 s, on each
  // beat) and the hat (sound 2, 0.08 s, every sixteenth) both rest from 455 to 500 ms of every beat at 120 BPM, so a
  // single reading fell in that silence about one time in twelve.
  const steps = new Set();
  let drumLevel = 0;
  const off = engine.on('r', () => {
    const r = /** @type {any} */ (engine.reading(drums));
    steps.add(r.position);
    drumLevel = Math.max(drumLevel, r.rms);
  });
  await sleep(2100);
  off();
  // Notes: the time from the page's message to the note's first sample, and to the speaker.
  const delays = [];
  for (const hz of [220, 330, 440, 550, 660]) {
    const before = /** @type {any} */ (engine.reading(synth)).position;
    const t0 = performance.now();
    const c0 = ctx.currentTime;
    rig.set(synth, 'note_on', hz);
    await sleep(250);
    const s = /** @type {any} */ (engine.reading(synth)).position;
    // the note's first sample on the context's clock: engine frames count from the engine's first block (origin)
    const at = (s + (engine.origin ?? 0)) / rate;
    const out = typeof ctx.getOutputTimestamp === 'function' ? ctx.getOutputTimestamp() : null;
    const heard = out && out.performanceTime > 0 ? out.performanceTime + (at - (out.contextTime ?? 0)) * 1000 : t0 + (at - c0) * 1000 + ((ctx.baseLatency ?? 0) + (ctx.outputLatency ?? 0)) * 1000;
    delays.push({ engineMs: (at - c0) * 1000, speakerMs: heard - t0, via: out && out.performanceTime > 0 ? 'getOutputTimestamp' : 'outputLatency', moved: s !== before, origin: engine.origin });
    rig.set(synth, 'note_off', hz);
    await sleep(100);
  }
  const synthLevel = /** @type {any} */ (engine.reading(synth)).rms;
  for (const b of [pads, drums, synth]) rig.remove(b);
  await sleep(200);
  const stats = await engine.stats();
  return { loads: loads.map((l) => l.ok), started, beat, onBeat, steps: [...steps].sort((x, y) => x - y), drumLevel, synthLevel, delays, refused: engine.refused, rejected: engine.rejected, late: stats.late };
};

/** Injected stalls of the audio thread, to check that the watch sees them. */
wak.stall = async (/** @type {number} */ ms, /** @type {number} */ count) => {
  await engine.stats();
  engine.port.postMessage({ type: 'stall', ms, count, everySeconds: 0.5 });
  await sleep(500 * count + 800);
  return engine.stats();
};

/**
 * The audio thread's running work totals (Engine.work) over `ms` of plain playing, with stats() asked in the
 * middle: the calls they count against the frames the context rendered meanwhile, and the totals before and
 * after stats(), which must not start them again.
 * @param {number} ms
 */
wak.work = async (ms) => {
  const at = (/** @type {number} */ n) => new Promise((r) => { const off = engine.on('r', () => --n <= 0 && (off(), r(undefined))); });
  await at(1);
  const a = { ...engine.work, frame: ctx.currentTime * ctx.sampleRate };
  await sleep(ms / 2);
  const mid = await engine.stats();
  await at(1);
  const b = { ...engine.work };
  await sleep(ms / 2);
  await at(1);
  const c = { ...engine.work, frame: ctx.currentTime * ctx.sampleRate };
  return { a, b, c, frames: c.frame - a.frame, statsCalls: mid.calls, meanMs: (c.ms - a.ms) / Math.max(1, c.calls - a.calls) };
};

/** Counters of the audio thread over `ms` of plain playing. @param {number} ms */
wak.quiet = async (ms) => {
  await engine.stats();
  await sleep(ms);
  return engine.stats();
};

/**
 * Time for one 128-frame block at 48 kHz: the full two-deck rig on the page and on the audio thread,
 * and on the audio thread the four-deck rig with Keep key on every deck, playing (`keep4`), with
 * all four decks jumping together every 2 s (`jump4`: four stages starting at once), and jumping with
 * every deck's tempo moved on every block (`ride4`). The audio thread's clock may step by a whole
 * millisecond, so its largest block is known only to that step; the page's runs give the 99th
 * percentile and the page clock's step (`stepUs`, the least change it shows).
 * @param {number} blocks
 */
wak.bench = async (blocks) => {
  const page = /** @type {any} */ (new WebAssembly.Instance(wasm.module, {}).exports);
  page.eng_bench(48000, 0, 0);
  const t = performance.now();
  page.eng_bench(48000, blocks, 0);
  const pageMs = performance.now() - t;
  const budgetUs = (128 / 48000) * 1e6;
  /** @param {any} w */
  const per = (w) => ({ usPerBlock: (w.ms * 1000) / blocks, maxUs: w.maxMs * 1000, clock: w.clock, ms: w.ms });
  const w = await engine.bench(blocks, 48000, 0);
  const keep4 = await engine.bench(blocks, 48000, 1);
  const jump4 = await engine.bench(blocks, 48000, 2);
  const ride4 = await engine.bench(blocks, 48000, 3);
  // The page clock's step: the least change it shows over three changes.
  let stepUs = Infinity;
  for (let k = 0, a = performance.now(); k < 3; k++) {
    let b;
    do b = performance.now();
    while (b === a);
    stepUs = Math.min(stepUs, (b - a) * 1000);
    a = b;
  }
  // The four-deck rigs on the page too, block by block: the page's clock is finer than the audio thread's.
  /** @param {number} rig */
  const blockByBlock = (rig) => {
    page.eng_bench(48000, 0, rig);
    const us = [];
    for (let i = 0; i < blocks; i++) {
      const b = performance.now();
      page.eng_bench(48000, 1, rig);
      us.push((performance.now() - b) * 1000);
    }
    us.sort((a, b) => a - b);
    return { usPerBlock: us.reduce((a, b) => a + b, 0) / blocks, p99Us: us[Math.round(0.99 * (blocks - 1))], maxUs: us[blocks - 1], stepUs, clock: 'performance.now' };
  };
  return { budgetUs, page: { usPerBlock: (pageMs * 1000) / blocks, clock: 'performance.now' }, worklet: per(w), keep4: per(keep4), jump4: per(jump4), ride4: per(ride4), pageKeep4: blockByBlock(1), pageJump4: blockByBlock(2), pageRide4: blockByBlock(3) };
};

wak.info = () => ({
  crossOriginIsolated: globalThis.crossOriginIsolated,
  capabilities: capabilities(),
  handoff: engine.handoff,
  probe: wak.probe,
  sampleRate: ctx.sampleRate,
  session,
  delay: outputDelay(ctx, device),
  kinds: Object.keys(KINDS),
  blocks: engine.layout.length,
});

// --- the recording tap (webaudio:TAP-EXACT) ------------------------------------------------------
/**
 * The recording tap in real time: record.json's rig in an AudioContext at the script's rate, its master
 * rows tapped into a test worker (tests/browser/tap-worker.js) that compares every frame with the native
 * render's master rows and counts gaps and doubles. Meanwhile the page is busy for 300 ms of every second,
 * the audio thread is stalled three times for 30 ms, the worker is stalled once for 2 s (the audio thread
 * must make new buffers, `grown`, and lose nothing) and the context is suspended for 1 s. `grownEarly` is
 * what was made anew before the worker's stall (with the page busy and the audio thread stalled).
 * @param {number} [seconds] How long the tap runs, by the page's clock.
 */
wak.tap = async (seconds = 30) => {
  const script = await (await fetch('../../../tests/scripts/record.json')).json();
  const page = /** @type {any} */ (new WebAssembly.Instance(wasm.module, {}).exports);
  const preload = script.tracks.map((/** @type {any} */ t) => {
    const frames = Math.floor(t.sampleRate * t.seconds);
    const ptr = page.eng_material(t.sampleRate, frames);
    return { block: t.block, channels: 2, sampleRate: t.sampleRate, data: new Int16Array(page.memory.buffer, ptr, frames * 2).slice() };
  });
  const c = new AudioContext({ sampleRate: script.sampleRate, latencyHint: 'interactive' });
  await c.resume();
  const e = await Engine.create(c, wasm, { limits: { ...DEFAULT_LIMITS, ...(script.limits ?? {}) }, preload, messages: script.messages, channels: 2 });
  e.node.connect(c.destination);
  await e.ready;
  const worker = new Worker(new URL('../tests/browser/tap-worker.js', import.meta.url), { type: 'module' });
  /** @param {string} type @returns {Promise<any>} */
  const from = (type) => new Promise((resolve) => worker.addEventListener('message', function got({ data }) {
    if (data.type !== type) return;
    worker.removeEventListener('message', got);
    resolve(data);
  }));
  const ready = from('ready');
  await sleep(300);
  const { port, started } = e.tap();
  worker.postMessage({ type: 'start', port, answer: new URL('../pkg/answers/record.master.f32', location.href).href }, [port]);
  const { answerFrames } = await ready;
  const first = await started;
  const t0 = performance.now();
  const busy = setInterval(() => {
    const until = performance.now() + 300;
    while (performance.now() < until);
  }, 1000);
  e.port.postMessage({ type: 'stall', ms: 30, count: 3, everySeconds: 2 });
  await sleep(9000);
  const early = from('status');
  worker.postMessage({ type: 'status' });
  const grownEarly = (await early).grown;
  worker.postMessage({ type: 'stall', ms: 2000 });
  await sleep(6000);
  await c.suspend();
  await sleep(1000);
  await c.resume();
  await sleep(Math.max(0, seconds * 1000 - (performance.now() - t0)));
  clearInterval(busy);
  const ended = from('end');
  const end = await e.untap();
  const s = await ended;
  worker.terminate();
  const stats = await e.stats();
  await c.close();
  return { first: first.frame, end: end.frame, blocks: end.blocks, grown: end.grown, grownEarly, answerFrames, tapped: s.frames, buffers: s.buffers, gaps: s.gaps, doubles: s.doubles, compared: s.compared, differ: s.differ, past: s.past, workerBlocks: s.blocks, sampleRate: c.sampleRate, error: e.error, late: stats.late };
};
