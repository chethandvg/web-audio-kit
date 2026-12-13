// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// Runs the engine test page in each browser engine Playwright has, checks the
// results and writes pkg/results/browser.json.
// Usage: node tests/browser/run.mjs [chromium] [firefox] [webkit]   (default: chromium firefox)
// Playwright's WebKit for Windows has no AudioContext (M0 Trial B found the
// same), so a WebKit run here only records that, as a note, not a result.
// Needs `node tools/build.mjs --answers` first (the engine, the native answers
// and the test track). Serves the repository on port 8871 (WAK_TEST_PORT names another) and stops it at the end.
// Playwright's headless Chromium mutes the sound, and the page sets the output
// block off (?mute), so nothing is heard.
// For the speed of our Apple Lossless reader it makes pkg/media/long-alac.m4a,
// the test track ten times over (5 minutes, 44.1 kHz, 16-bit stereo), with ffmpeg;
// without ffmpeg that step is left out and says so.
import { chromium, firefox, webkit } from 'playwright';
import { execFileSync } from 'node:child_process';
import { existsSync, mkdirSync, writeFileSync } from 'node:fs';
import { fileURLToPath } from 'node:url';
import { serve } from '../../tools/serve.mjs';

const PORT = Number(process.env.WAK_TEST_PORT ?? 8871);
const at = (p) => fileURLToPath(new URL(`../../${p}`, import.meta.url));
const LONG_ALAC = 'pkg/media/long-alac.m4a';
if (!existsSync(at(LONG_ALAC))) {
  try {
    execFileSync('ffmpeg', ['-v', 'error', '-y', '-stream_loop', '9', '-i', at('pkg/media/test-track.wav'), '-ar', '44100', '-ac', '2', '-sample_fmt', 's16p', '-c:a', 'alac', at(LONG_ALAC)]);
  } catch (err) {
    console.log(`NOTE  no ${LONG_ALAC} (ffmpeg: ${String(err.message).split('\n')[0]}); the ALAC speed step is left out`);
  }
}
const ENGINES = { chromium: [chromium, { channel: 'chromium' }], firefox: [firefox, {}], webkit: [webkit, {}] };
const asked = process.argv.slice(2).filter((n) => n in ENGINES);
const wanted = asked.length ? asked : ['chromium', 'firefox'];
const results = { when: new Date().toISOString(), checks: [], notes: [], engines: {} };

function check(name, pass, detail) {
  results.checks.push({ name, pass: Boolean(pass), detail });
  console.log(`${pass ? 'PASS' : 'FAIL'}  ${name}${detail === undefined ? '' : `  ${JSON.stringify(detail)}`}`);
}

const server = await serve(PORT);
const base = `http://127.0.0.1:${PORT}/bindings/wasm/`;
const head = await fetch(`${base}demo/`);
check('the server sends no isolation headers', !head.headers.has('cross-origin-opener-policy') && !head.headers.has('cross-origin-embedder-policy'));

try {
  for (const [name, [type, launchOptions]] of Object.entries(ENGINES)) {
    if (!wanted.includes(name)) continue;
    const r = (results.engines[name] = { steps: {}, errors: [] });
    let browser;
    try {
      browser = await type.launch(launchOptions);
    } catch (err) {
      check(`${name}: launches`, false, String(err.message).split('\n')[0]);
      continue;
    }
    r.version = browser.version();
    console.log(`\n${name} ${r.version}`);
    const page = await browser.newPage();
    page.on('pageerror', (e) => r.errors.push(String(e)));
    page.on('console', (m) => { if (m.type() === 'error') r.errors.push(m.text()); });
    const step = async (key, expression, timeout = 120000) => {
      const t0 = Date.now();
      let timer;
      try {
        r.steps[key] = await Promise.race([page.evaluate(expression), new Promise((_, reject) => (timer = setTimeout(() => reject(new Error(`timed out after ${timeout} ms`)), timeout)))]);
      } catch (err) {
        r.steps[key] = { error: String(err.message).split('\n')[0] };
      } finally {
        clearTimeout(timer); // a waiting timer would keep the run open after its last check
      }
      console.log(`  ${key} (${((Date.now() - t0) / 1000).toFixed(1)} s)`);
      return r.steps[key];
    };
    try {
      await page.goto(`${base}demo/?mute`);
      await page.click('#start');
      await page.waitForFunction(() => window.wak?.ready || window.wak?.failed, null, { timeout: 30000 });
      const info = await step('info', 'wak.failed ? { error: wak.failed } : wak.info()');
      if (!info.error) {
        await step('toneBands', 'wak.toneBands([100, 1000, 8000])');
        await step('readings', 'wak.readingsRate(3000)');
        await step('quiet', 'wak.quiet(4000)');
        await step('live', 'wak.live()');
        await step('deck', 'wak.deck("../pkg/media/test-track.wav")');
        await step('longLoad', 'wak.longLoad("../pkg/media/test-track.wav")');
        await step('aiff', 'wak.aiff()');
        await step('alac', 'wak.alac()');
        if (existsSync(at(LONG_ALAC))) await step('alacSpeed', `wak.alacSpeed("../${LONG_ALAC}")`, 300000);
        await step('suspend', 'wak.suspend()');
        await step('offlineRig', 'wak.offline("two-deck")', 300000);
        await step('offlineClicks', 'wak.offline("no-click")', 300000);
        await step('offlineLoop', 'wak.offline("loop-cue")', 300000);
        await step('offlineBeats', 'wak.offline("beats")', 300000);
        await step('players', 'wak.players()');
        await step('offlineCue', 'wak.offline("cue")', 300000);
        await step('routeMix', 'wak.routeMix()');
        await step('offlineFx', 'wak.offline("fx")', 300000);
        await deskSteps(name, step);
        await step('tap', 'wak.tap(30)', 120000);
        await step('offlineLooper', 'wak.offline("looper")', 300000);
        await step('stall', 'wak.stall(40, 3)');
        await step('bench', 'wak.bench(3000)', 300000);
      }
    } catch (err) {
      r.errors.push(String(err.message).split('\n')[0]);
    }
    await browser.close();
    judge(name, r);
  }
} finally {
  server.close();
}

function judge(name, r) {
  const s = r.steps;
  const ok = (v) => v && !v.error;
  if (name === 'webkit' && /AudioContext/.test(s.info?.error ?? '')) {
    results.notes.push(`webkit ${r.version}: ${s.info.error}; not testable on Windows`);
    console.log(`NOTE  webkit: ${s.info.error} (not testable on Windows; not counted)`);
    return;
  }
  check(`${name}: starts`, ok(s.info), s.info?.error);
  if (!ok(s.info)) return;
  check(`${name}: not cross-origin isolated, no shared memory used`, s.info.crossOriginIsolated === false, { crossOriginIsolated: s.info.crossOriginIsolated, sharedArrayBuffer: s.info.capabilities.sharedArrayBuffer });
  check(`${name}: compiled module handed to the audio thread; no TextDecoder there`, s.info.handoff === 'module' && s.info.probe.textDecoder === 'undefined', { handoff: s.info.handoff, textDecoder: s.info.probe.textDecoder });
  check(`${name}: tone readings name the right band`, ok(s.toneBands) && s.toneBands.every((b, i) => b.loudest === ['low', 'mid', 'high'][i]), s.toneBands);
  check(`${name}: readings arrive about 60 times a second`, ok(s.readings) && Math.abs(s.readings.perSecond - 60) < 5, s.readings?.perSecond);
  check(`${name}: no late block while playing`, ok(s.quiet) && s.quiet.late === 0, s.quiet && { late: s.quiet.late, maxLateMs: s.quiet.maxLateMs, maxGapMs: s.quiet.maxGapMs, workMaxMs: s.quiet.workMaxMs });
  check(`${name}: blocks added, removed and switched off live, nothing refused`, ok(s.live) && s.live.refused === 0 && s.live.rejected === 0 && s.live.splitLevel > 0 && s.live.limiterLevel > 0 && s.live.stats.late === 0 && s.live.present === 6, s.live && { refused: s.live.refused, rejected: s.live.rejected, splitLevel: s.live.splitLevel, limiterLevel: s.live.limiterLevel, late: s.live.stats.late, present: s.live.present });
  check(`${name}: a filter added live passes the tone in the middle and takes it down as a low-pass at 80 Hz`, ok(s.live) && s.live.filterOpen > 0.1 && s.live.filterShut < 0.1 * s.live.filterOpen, s.live && { filterOpen: s.live.filterOpen, filterShut: s.live.filterShut });
  check(`${name}: a removal and an add on the same blocks sent at once land in that order`, ok(s.live) && s.live.swapLevel < 1e-6, s.live && { swapLevel: s.live.swapLevel });
  check(`${name}: a decoded track loads in paced chunks while the tone plays`, ok(s.deck) && s.deck.ack.ok && s.deck.via === 'browser' && s.deck.loadStats.late === 0, s.deck && { ack: s.deck.ack, decodeMs: Math.round(s.deck.decodeMs), late: s.deck.loadStats.late, maxGapMs: s.deck.loadStats.maxGapMs });
  check(`${name}: the deck moves at its rate, forwards and backwards`, ok(s.deck) && s.deck.speeds.every((x) => Math.abs(x.measured - x.rate) < 1e-9), s.deck?.speeds);
  check(`${name}: a 5-minute track loads while playing, page busy, no late block`, ok(s.longLoad) && s.longLoad.ack.ok && s.longLoad.stats.late === 0, s.longLoad && { seconds: s.longLoad.seconds, ms: Math.round(s.longLoad.ack.ms), chunks: s.longLoad.ack.chunks, late: s.longLoad.stats.late, maxGapMs: s.longLoad.stats.maxGapMs });
  check(`${name}: AIFF read by our reader where the browser cannot, every sample exact`, ok(s.aiff) && s.aiff.every((a) => a.frames === 1500 && a.wrong === 0 && (a.via === 'browser' || a.sampleRate === a.rate)), s.aiff);
  check(`${name}: the browser's decoder refuses every ALAC file; our reader reads it, every sample exact`, ok(s.alac) && s.alac.every((a) => a.browser.startsWith('refused') && a.via === 'alac reader' && a.frames === a.want && a.wrong === 0 && a.sampleRate === a.rate), s.alac);
  if (s.alacSpeed) {
    const a = s.alacSpeed;
    // On the page the whole decode blocks it; through decodeFile it runs in a worker and the page keeps running.
    check(`${name}: a 5-minute ALAC track decodes in a worker, the page never blocked 300 ms`, ok(a) && a.via === 'alac reader' && a.same && a.longestPauseMs < 300, a);
  }
  check(`${name}: a suspended context asks for a tap and starts again`, ok(s.suspend) && s.suspend.asked && s.suspend.resumed, s.suspend);
  for (const [key, script, channels] of [['offlineRig', 'two-deck', 2], ['offlineClicks', 'no-click', 2], ['offlineLoop', 'loop-cue', 2], ['offlineBeats', 'beats', 2], ['offlineCue', 'cue', 4], ['offlineFx', 'fx', 2]]) {
    const o = s[key];
    check(`${name}: ${script} script in OfflineAudioContext equals the native render within 1e-6 on all ${channels} channels`, ok(o) && o.channels === channels && o.answerSamples === o.samples && o.maxAbs <= 1e-6 && o.refused === 0, o && { channels: o.channels, maxAbs: o.maxAbs, differ: o.differ, samples: o.samples, refused: o.refused });
    check(`${name}: ${script} script: no click at any message`, ok(o) && o.clicks.over === 0, o?.clicks);
  }
  const p = s.players;
  check(`${name}: built-in sounds load into the pads and the drum machine through the host`, ok(p) && p.loads.every(Boolean) && p.refused === 0 && p.rejected === 0, p && { loads: p.loads, refused: p.refused, rejected: p.rejected });
  check(`${name}: a pad hit snapped to the beat begins on the first frame of that beat, on the audio thread`, ok(p) && p.onBeat && p.started > 0, p && { started: p.started, beat: p.beat });
  check(`${name}: the drum machine steps through the bar and sounds, the synth sounds`, ok(p) && p.steps.length >= 12 && p.drumLevel > 0 && p.delays.every((d) => d.moved), p && { steps: p.steps, drumLevel: p.drumLevel, synthLevel: p.synthLevel });
  // The readings say which context frame is engine frame 0, so a note's first sample has a time on the context's
  // clock. The page's clock (currentTime) moves a block (128 frames) at a time, so a time is known to a block:
  // the note begins no earlier than the block the page was at when it sent it, and is heard no earlier than that.
  const block = 3; // ms: a block of 128 frames lasts 2.67 ms at 48 kHz, 2.9 ms at 44.1 kHz
  check(`${name}: the readings name the context's frame of engine frame 0; a note begins within 50 ms of being sent and is heard no earlier (to a block)`, ok(p) && p.delays.every((d) => Number.isInteger(d.origin) && d.origin >= 0 && d.engineMs >= 0 && d.engineMs < 50 && d.speakerMs >= d.engineMs - block), p && p.delays);
  if (ok(p)) console.log(`      note to first sample ${p.delays.map((d) => d.engineMs.toFixed(1)).join(', ')} ms; to the speaker as reported (${p.delays[0].via}) ${p.delays.map((d) => d.speakerMs.toFixed(1)).join(', ')} ms`);
  check(`${name}: a two-channel route takes channels 1 and 2 only, also where a destination would mix four into two`, ok(s.routeMix) && s.routeMix.every((x) => Math.abs(x.out[0] - 0.1) < 1e-6 && Math.abs(x.out[1] - 0.2) < 1e-6), s.routeMix);
  // The effects (echo, reverb, flanger) use only + - * /, floor, sqrt and mixing-core's own exp2: the same bits on both sides.
  check(`${name}: fx script (an effects unit engaged, switched between echo, reverb and flanger, the desk's tempo changed) equals the native render bit for bit`, ok(s.offlineFx) && s.offlineFx.differ === 0 && s.offlineFx.answerSamples === s.offlineFx.samples, s.offlineFx && { differ: s.offlineFx.differ, maxAbs: s.offlineFx.maxAbs });
  // (an injected stall is the engine's own work: the worst late block's stretch holds it, and so the work tells it apart
  // from a thread the system held up, whose stretch holds little work)
  check(`${name}: the watch sees 3 injected 40 ms stalls, and names the worst late block's frame and the engine's own work over the stretch it fell behind in (the stall's 40 ms, to the clock's 1 ms)`, ok(s.stall) && s.stall.late >= 3 && s.stall.maxLateFrame > 0 && s.stall.maxLateWorkMs >= 39, s.stall && { late: s.stall.late, maxLateMs: s.stall.maxLateMs, maxLateFrame: s.stall.maxLateFrame, maxLateWorkMs: s.stall.maxLateWorkMs, maxLateSoundMs: s.stall.maxLateSoundMs });
  // the clock's name comes with the figures: with Date.now (whole milliseconds) the work over the stretch is a whole number
  check(`${name}: stats() names the audio thread's clock beside its figures; on Date.now the late block's work steps in whole milliseconds`, ok(s.stall) && ['performance.now', 'Date.now'].includes(s.stall.clock) && (s.stall.clock !== 'Date.now' || Number.isInteger(s.stall.maxLateWorkMs)), s.stall && { clock: s.stall.clock, maxLateWorkMs: s.stall.maxLateWorkMs });
  check(`${name}: one full two-deck block with an effects unit running its reverb fits the 2.67 ms budget on the audio thread`, ok(s.bench) && s.bench.worklet.usPerBlock < s.bench.budgetUs, s.bench);
  // Four decks with Keep key, playing, all jumping every 2 s, and jumping with the tempo moved every block:
  // on the audio thread the mean block takes under a quarter of the budget. Its clock may step by 1 ms,
  // so its largest block cannot be shown under the budget. The page's own instance times each block: where
  // its clock is finer than 0.5 ms (Chromium: 0.1 ms) the 99th percentile plus the clock's step must stay
  // under the budget; a coarser clock (Firefox: 1 ms, so a reading of 2 ms may be up to 3) is reported only.
  // The largest blocks are reported, each known only to its clock's step.
  const rigs4 = ['keep4', 'jump4', 'ride4'];
  const page4 = ['pageKeep4', 'pageJump4', 'pageRide4'];
  const tail = (k) => s.bench[k].stepUs >= 500 || s.bench[k].p99Us + s.bench[k].stepUs < s.bench.budgetUs;
  check(`${name}: four key-kept decks (playing, jumping, jumping with the tempo moved every block): the mean block under a quarter of the budget on the audio thread; where the page's clock is finer than 0.5 ms, the 99th percentile plus its step under the budget`, ok(s.bench) && rigs4.every((k) => s.bench[k].usPerBlock < s.bench.budgetUs / 4) && page4.every(tail), s.bench && Object.fromEntries([...rigs4, ...page4].map((k) => [k, s.bench[k]])));
  tapChecks(name, s);
  looperChecks(name, s);
  check(`${name}: no page errors`, r.errors.length === 0, r.errors.slice(0, 5));
}

// --- the desk lane (wave 5): the audio thread's running work totals, for a page that watches its load ---------
/**
 * Engine.work over 3 s of playing, with stats() asked in the middle: the calls rise by the blocks the context
 * rendered (its frames / 128, within 25: a reading comes every 6 to 7 blocks, and the two clocks are read at
 * different moments), the milliseconds rise, and stats() starts neither of them again.
 */
async function deskSteps(name, step) {
  const w = await step('work', 'wak.work(3000)');
  const ok = w && !w.error;
  const calls = ok ? w.c.calls - w.a.calls : 0;
  check(`${name}: the work totals rise by the blocks rendered (frames / 128), the milliseconds with them, and stats() does not start them again`, ok && Math.abs(calls - w.frames / 128) <= 25 && w.c.ms > w.a.ms && w.b.calls >= w.a.calls && w.c.calls > w.b.calls && w.statsCalls > 0, ok ? { calls, blocks: +(w.frames / 128).toFixed(1), ms: +(w.c.ms - w.a.ms).toFixed(2), meanUs: +(w.meanMs * 1000).toFixed(1), statsCalls: w.statsCalls } : w);
}

// --- the recording tap (webaudio:TAP-EXACT) ------------------------------------------------------
/** The tap's real-time run (demo.js, wak.tap): every frame between tap and untap arrives once, equal to the native render. */
function tapChecks(name, s) {
  const t = s.tap;
  const ok = t && !t.error;
  check(`${name}: the recording tap: every frame from tap to untap arrives once, in order, no gap and no double, with the page busy, the audio thread and the writer stalled and the context suspended`, ok && t.tapped === t.end - t.first && t.tapped === 128 * t.blocks && t.gaps === 0 && t.doubles === 0 && t.tapped > 25 * t.sampleRate, t);
  check(`${name}: the recording tap: every tapped sample equals the native render's master rows bit for bit`, ok && t.differ === 0 && t.compared === 2 * t.tapped && t.past === 0, ok && { compared: t.compared, differ: t.differ, past: t.past });
  check(`${name}: the recording tap: no buffer made anew while the writer keeps up (page busy, audio thread stalled); new ones while it stalls 2 s, and nothing lost`, ok && t.grownEarly === 0 && t.grown >= 1, ok && { grownEarly: t.grownEarly, grown: t.grown, buffers: t.buffers });
}

// --- the looper ----------------------------------------------------------------------------------
/**
 * The looper's script (recorded from the next bar, an overdub, Play, level, undo, the desk's tempo moved, off
 * and on, clear, removed) in OfflineAudioContext: bit for bit the native render, nothing refused, no click.
 * @param {string} name
 * @param {Record<string, any>} s The steps' results.
 */
function looperChecks(name, s) {
  const o = s.offlineLooper;
  const ok = o && !o.error;
  check(`${name}: looper script (a loop recorded on the bar, an overdub, undo, clear, the desk's tempo moved) equals the native render bit for bit, nothing refused`, ok && o.differ === 0 && o.answerSamples === o.samples && o.refused === 0 && o.rejected === 0, o && { differ: o.differ, maxAbs: o.maxAbs, refused: o.refused, rejected: o.rejected });
  check(`${name}: looper script: no click at any message`, ok && o.clicks.over === 0, o?.clicks);
}

mkdirSync(at('pkg/results'), { recursive: true });
writeFileSync(at('pkg/results/browser.json'), JSON.stringify(results, null, 2));
const failed = results.checks.filter((c) => !c.pass).length;
console.log(`\n${results.checks.length - failed} passed, ${failed} failed. Written to pkg/results/browser.json`);
process.exitCode = failed ? 1 : 0;
