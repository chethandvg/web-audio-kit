// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// Audio-thread half of the engine host. Runs the engine compiled to plain
// WebAssembly: numbers in and out, arrays in linear memory, no generated glue
// code (so no TextDecoder is needed here, which this thread does not have).
// Messages and readings go over the port; no memory is shared with the page,
// so a static host with no special headers (GitHub Pages) is enough.
//
// A track arrives as 16-bit chunks, already converted on the page. The port
// handler only queues a chunk; process() stores at most one per block, after
// the block is rendered, so loading never holds up the sound (M0 Trial B).
//
// It also watches its own timing: the wall clock against the frames rendered
// (currentFrame). A render that falls behind by more than 20 ms is counted as
// a late block, a likely gap in the sound.

const HAS_PERFORMANCE = typeof performance !== 'undefined' && typeof performance.now === 'function';
const CLOCK = HAS_PERFORMANCE ? 'performance.now' : 'Date.now';
const clock = HAS_PERFORMANCE ? () => performance.now() : () => Date.now();
const LATE_MS = 20;

/** What this thread offers: measured, never assumed from the browser's name. */
function probe() {
  const kind = (name) => typeof globalThis[name];
  return {
    clock: CLOCK,
    textDecoder: kind('TextDecoder'),
    sharedArrayBuffer: kind('SharedArrayBuffer'),
    currentFrame: kind('currentFrame'),
    sampleRate,
  };
}

class EngineProcessor extends AudioWorkletProcessor {
  constructor({ processorOptions: o }) {
    super();
    const module = o.module ?? new WebAssembly.Module(o.bytes);
    const x = (this.x = new WebAssembly.Instance(module, {}).exports);
    const l = o.limits;
    if (!x.eng_init(sampleRate, l.decks, l.tones, l.gains, l.splits, l.crossfaders, l.limiters, l.filters, l.trackSamples)) {
      throw new Error('the engine refused its setup (sample rate or limits)');
    }
    // Room for tracks, set up before the first block: loading a track up to
    // that size later requests no memory on this thread.
    for (const [block, frames, channels] of o.reserve) {
      if (!x.eng_reserve(block, frames, channels)) throw new Error(`no room for deck ${block}`);
    }
    this.views();
    this.readEvery = sampleRate / o.readingsPerSecond;
    this.readAcc = 0;
    this.msPerFrame = 1000 / sampleRate;
    this.timing = { t0: -1, f0: 0, best: 0, last: 0 };
    this.resetStats();
    this.rejected = 0; // messages the queue refused (unknown block or control, value out of range)
    this.loading = new Map(); // block -> { id, frames, channels, got, ok }
    this.queue = []; // chunks waiting to be stored, oldest first
    for (const t of o.preload) { // before the first block (scripts), so all at once
      const frames = t.data.length / t.channels;
      let ok = x.eng_load(t.block, frames, t.channels, t.sampleRate) === 1;
      // A fixed step: a store that grows memory leaves this.chunk detached (length 0) until the next store.
      const step = x.eng_chunk_len();
      for (let i = 0; ok && i < t.data.length; i += step) ok = this.store(t.block, t.channels, t.data.subarray(i, i + step));
      if (!ok) throw new Error(`the track for deck ${t.block} does not load`);
    }
    this.events(o.events, false);
    this.port.onmessage = ({ data }) => this.handle(data);
    const kinds = Array.from({ length: x.eng_blocks() }, (_, b) => x.eng_kind(b));
    this.port.postMessage({ type: 'probe', ...probe(), kinds, glideFrames: x.eng_glide_frames(), rejected: this.rejected });
  }

  /** (Re)makes the views into linear memory; growing memory detaches the old ones. */
  views() {
    const x = this.x;
    const buffer = (this.buffer = x.memory.buffer);
    const out = x.eng_out_ptr();
    this.outL = new Float32Array(buffer, out, 128);
    this.outR = new Float32Array(buffer, out + 512, 128);
    this.chunk = new Int16Array(buffer, x.eng_chunk_ptr(), x.eng_chunk_len());
    this.readings = new Float64Array(buffer, x.eng_readings(), x.eng_readings_len());
  }

  fresh() {
    if (this.x.memory.buffer !== this.buffer) this.views();
  }

  /**
   * Queues [frame, block, control id, value] messages. `relative`: frames
   * count from the next block, or from the last message still queued that
   * names a block the batch names (eng_wait), if that is later. So the batch
   * lands whole, after what earlier batches still have queued for its blocks:
   * batches take effect in the order they were sent.
   */
  events(list, relative) {
    const x = this.x;
    let base = 0;
    if (relative) {
      base = x.eng_frame();
      for (const [, block, control, value] of list) base = Math.max(base, x.eng_wait(block, control, value));
    }
    for (const [frame, block, control, value] of list) this.rejected += 1 - x.eng_event(base + frame, block, control, value);
  }

  /** Copies one chunk of interleaved 16-bit samples into the deck through the loading buffer. */
  store(block, channels, part) {
    this.fresh();
    this.chunk.set(part);
    return this.x.eng_append(block, part.length / channels) === 1;
  }

  /** Stores the oldest waiting chunk and tells the page, which then sends the next one. */
  take() {
    const m = this.queue.shift();
    const l = this.loading.get(m.block);
    l.ok = l.ok && this.store(m.block, l.channels, m.data);
    l.got += m.data.length / l.channels;
    this.port.postMessage({ type: 'ack', id: l.id, block: m.block, got: l.got, done: l.got >= l.frames, ok: l.ok });
  }

  resetStats() {
    this.stats = { calls: 0, late: 0, maxLateMs: 0, maxGapMs: 0, workMs: 0, workMaxMs: 0, chunks: 0 };
  }

  handle(m) {
    const x = this.x;
    switch (m.type) {
      case 'events':
        this.events(m.ev, m.relative);
        break;
      case 'load': { // a newer load of a deck replaces the one still arriving
        const ok = x.eng_load(m.block, m.frames, m.channels, m.sampleRate) === 1;
        this.loading.set(m.block, { id: m.id, frames: m.frames, channels: m.channels, got: 0, ok });
        this.queue = this.queue.filter((c) => c.block !== m.block);
        if (!ok) this.port.postMessage({ type: 'ack', id: m.id, block: m.block, got: 0, done: true, ok: false });
        break;
      }
      case 'chunk':
        if (this.loading.get(m.block)?.id === m.id && this.loading.get(m.block).ok) this.queue.push(m);
        break;
      case 'stats':
        this.port.postMessage({ type: 'stats', clock: CLOCK, rejected: this.rejected, refused: x.eng_refused(), ...this.stats, workMeanMs: this.stats.workMs / Math.max(1, this.stats.calls) });
        this.resetStats();
        break;
      case 'stall': // a known fault, to check that the watch sees it
        this.stall = { ms: m.ms, left: m.count, every: Math.round(m.everySeconds * sampleRate), next: currentFrame + Math.round(m.everySeconds * sampleRate) };
        break;
      case 'bench': { // blocks this thread on purpose: run it last
        const rate = m.sampleRate ?? sampleRate;
        x.eng_bench(rate, 0);
        const t = clock();
        const sum = x.eng_bench(rate, m.blocks);
        this.port.postMessage({ type: 'bench', blocks: m.blocks, sampleRate: rate, ms: clock() - t, sum, clock: CLOCK });
        break;
      }
    }
  }

  /** Counts blocks rendered more than LATE_MS behind the best lag so far. */
  watch(t) {
    const w = this.timing;
    const s = this.stats;
    if (w.t0 < 0) {
      w.t0 = t;
      w.f0 = currentFrame;
    } else {
      const lag = t - w.t0 - (currentFrame - w.f0) * this.msPerFrame;
      w.best = Math.min(w.best + 128 * this.msPerFrame * 1e-4, lag); // allow 100 ppm between the two clocks
      const late = lag - w.best;
      if (late > s.maxLateMs) s.maxLateMs = late;
      if (late > LATE_MS) {
        s.late++;
        w.best = lag;
      }
      if (t - w.last > s.maxGapMs) s.maxGapMs = t - w.last;
    }
    w.last = t;
    s.calls++;
  }

  process(_inputs, outputs) {
    const t = clock();
    this.watch(t);
    const x = this.x;
    this.fresh();
    x.eng_render(128);
    const out = outputs[0];
    out[0].set(this.outL);
    if (out.length > 1) out[1].set(this.outR);
    this.readAcc += 128;
    if (this.readAcc >= this.readEvery) {
      this.readAcc -= this.readEvery;
      x.eng_readings();
      this.port.postMessage({ type: 'r', v: this.readings.slice(), refused: x.eng_refused(), rejected: this.rejected });
    }
    if (this.queue.length) {
      this.take();
      this.stats.chunks++;
    }
    const st = this.stall;
    if (st && currentFrame >= st.next) {
      const until = clock() + st.ms;
      while (clock() < until);
      st.next += st.every;
      if (--st.left === 0) this.stall = null;
    }
    const work = clock() - t;
    this.stats.workMs += work;
    if (work > this.stats.workMaxMs) this.stats.workMaxMs = work;
    return true;
  }
}

registerProcessor('web-audio-kit', EngineProcessor);
