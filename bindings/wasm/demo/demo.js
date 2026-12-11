// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The engine test page: a tone and a deck through a crossfader to the output,
// with a split and a limiter that can be added, removed and switched off while
// it plays. `window.wak` holds the hooks the browser tests call (tests/browser/run.mjs).
import { DEFAULT_LIMITS, Engine, KINDS, Rig, capabilities, compileEngine, decodeFile, engineLimits, outputDelay, readAlac, setOutputOffset, settings, startFromTap, watchSound, askPlayback } from '../js/index.js';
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
 * native render (pkg/answers), and measures clicks around each message.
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
  const off = new OfflineAudioContext(2, script.frames, script.sampleRate);
  const e = await Engine.create(off, wasm, { limits: { ...DEFAULT_LIMITS, ...(script.limits ?? {}) }, preload, messages: script.messages });
  e.node.connect(off.destination);
  const t = performance.now();
  const buffer = await off.startRendering();
  const ms = performance.now() - t;
  await sleep(100);
  const [l, r] = [buffer.getChannelData(0), buffer.getChannelData(1)];
  const got = new Float32Array(2 * script.frames);
  let maxAbs = 0;
  let differ = 0;
  for (let i = 0; i < script.frames; i++) {
    got[2 * i] = l[i];
    got[2 * i + 1] = r[i];
    for (const c of [0, 1]) {
      const d = Math.abs(got[2 * i + c] - answer[2 * i + c]);
      if (d > maxAbs) maxAbs = d;
      if (d !== 0) differ++;
    }
  }
  const events = clicks(got, script.messages, Math.round(script.sampleRate * 0.005));
  const worst = events.reduce((w, ev) => Math.max(w, ev.jump / ev.bound), 0);
  return { error: e.error, frames: script.frames, samples: 2 * script.frames, answerSamples: answer.length, maxAbs, differ, renderMs: ms, refused: e.refused, rejected: e.rejected, clicks: { events: events.length, over: events.filter((ev) => ev.jump > ev.bound).length, worstShareOfBound: worst } };
};

/** Injected stalls of the audio thread, to check that the watch sees them. */
wak.stall = async (/** @type {number} */ ms, /** @type {number} */ count) => {
  await engine.stats();
  engine.port.postMessage({ type: 'stall', ms, count, everySeconds: 0.5 });
  await sleep(500 * count + 800);
  return engine.stats();
};

/** Counters of the audio thread over `ms` of plain playing. @param {number} ms */
wak.quiet = async (ms) => {
  await engine.stats();
  await sleep(ms);
  return engine.stats();
};

/** Time for one 128-frame block of the full two-deck rig at 48 kHz, on the page and on the audio thread. @param {number} blocks */
wak.bench = async (blocks) => {
  const page = /** @type {any} */ (new WebAssembly.Instance(wasm.module, {}).exports);
  page.eng_bench(48000, 0);
  const t = performance.now();
  page.eng_bench(48000, blocks);
  const pageMs = performance.now() - t;
  const w = await engine.bench(blocks, 48000);
  const budgetUs = (128 / 48000) * 1e6;
  return { budgetUs, page: { usPerBlock: (pageMs * 1000) / blocks, clock: 'performance.now' }, worklet: { usPerBlock: (w.ms * 1000) / blocks, clock: w.clock, ms: w.ms } };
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
