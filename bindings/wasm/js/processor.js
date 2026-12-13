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
// A looper's layers get their memory the same way: a "room" message queues
// one layer per block, made after the block is rendered.
//
// It also watches its own timing: the wall clock against the frames rendered
// (currentFrame). A render that falls behind by more than 20 ms is counted as
// a late block, a likely gap in the sound. The worst block since stats() was
// last asked for is kept with its frame of the context (`maxLateFrame`) and
// what fell behind: the engine's own work (`maxLateWorkMs`) over the stretch
// since the render was last on time, against the sound of that stretch
// (`maxLateSoundMs`). Work near or over the sound says the engine was too
// slow; little work beside a late block says the thread was held up by
// something else (the system, other programs). And it counts its own work: the
// time each call of process() takes, in running totals that are never reset
// (`workMs`, `workCalls`), sent with every reading, so a page can watch the
// load over any span without the counters of stats() being started again.
// Every time is taken on the thread's own clock, whose name stats() sends
// beside its figures (`clock`): performance.now where the thread has one, else
// Date.now. Chromium's and Firefox's audio threads have only Date.now, which
// steps in whole milliseconds, so there `maxLateWorkMs` and the work totals
// step by 1 ms (a call shorter than a millisecond reads 0 or 1).
//
// Its second output carries the master in stereo (the engine's master rows),
// for a recorder on the page. The recording tap sends the master rows, block
// by block, to a port the page handed over (a worker that writes them holds
// the other end): each buffer of `frames` frames, interleaved left and right,
// goes with its engine frame and is transferred, and the worker gives it back
// for the next one. The page's own thread is not on that way, so a busy page
// cannot delay or lose a sample. When no buffer has come back in time a new
// one is made (counted in `grown`): a block is never dropped.

const HAS_PERFORMANCE = typeof performance !== 'undefined' && typeof performance.now === 'function';
const CLOCK = HAS_PERFORMANCE ? 'performance.now' : 'Date.now';
const clock = HAS_PERFORMANCE ? () => performance.now() : () => Date.now();
const LATE_MS = 20;
/** Whether this thread counts the context's frames (currentFrame): then each reading says which engine frame is which context frame. */
const HAS_CURRENT_FRAME = typeof currentFrame === 'number';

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
    // the limits as eng_init takes them (table.js's limitArgs, on the page: this thread imports nothing)
    if (!x.eng_init(sampleRate, ...o.limits)) {
      throw new Error('the engine refused its setup (sample rate or limits)');
    }
    // Room for tracks, set up before the first block: loading a track up to
    // that size later requests no memory on this thread.
    for (const [block, frames, channels] of o.reserve) {
      if (!x.eng_reserve(block, frames, channels)) throw new Error(`no room for deck ${block}`);
    }
    // Room in loopers, all their layers at once (scripts): before the first block.
    for (const [block, frames] of o.rooms ?? []) {
      for (let k = 0; k < o.layers; k++) if (!x.eng_reserve_layer(block, frames)) throw new Error(`no room in looper ${block}`);
    }
    this.views();
    this.readEvery = sampleRate / o.readingsPerSecond;
    this.readAcc = 0;
    this.msPerFrame = 1000 / sampleRate;
    this.timing = { t0: -1, f0: 0, best: 0, last: 0, from: 0, fromWork: 0 }; // from: the frame the render was last on time, fromWork: the work then
    this.resetStats();
    this.work = { ms: 0, calls: 0 }; // never reset: a page takes the difference over a span (Engine.work)
    this.rejected = 0; // messages the queue refused (unknown block or control, value out of range)
    this.loading = new Map(); // block -> { id, frames, channels, got, ok }
    this.queue = []; // chunks waiting to be stored, oldest first
    this.rooms = []; // [block, frames, layers left] of loopers whose layers wait for their room, oldest first
    this.layers = o.layers;
    for (const t of o.preload) { // before the first block (scripts), so all at once
      const frames = t.data.length / t.channels;
      let ok = this.start(t.block, t.sound, frames, t.channels, t.sampleRate);
      // A fixed step: a store that grows memory leaves this.chunk detached (length 0) until the next store.
      const step = x.eng_chunk_len();
      for (let i = 0; ok && i < t.data.length; i += step) ok = this.store(t.block, t.channels, t.data.subarray(i, i + step));
      if (!ok) throw new Error(`the track for deck ${t.block} does not load`);
    }
    this.events(o.events, false);
    /** @type {null | { port: MessagePort, frames: number, pool: ArrayBuffer[], cur: Float32Array | null, at: number, first: number, seq: number, blocks: number, grown: number }} the recording tap */
    this.tapped = null;
    this.port.onmessage = ({ data }) => this.handle(data);
    const kinds = Array.from({ length: x.eng_blocks() }, (_, b) => x.eng_kind(b));
    this.port.postMessage({ type: 'probe', ...probe(), kinds, glideFrames: x.eng_glide_frames(), rejected: this.rejected });
  }

  /** (Re)makes the views into linear memory; growing memory detaches the old ones. */
  views() {
    const x = this.x;
    const buffer = (this.buffer = x.memory.buffer);
    const out = x.eng_out_ptr();
    // the engine's four output channels, 128 samples each: main left and right, headphones left and right
    this.outs = [0, 1, 2, 3].map((c) => new Float32Array(buffer, out + 512 * c, 128));
    // the master of the block, left then right: the second output and the recording tap
    const master = x.eng_master_ptr();
    this.master = [0, 1].map((c) => new Float32Array(buffer, master + 512 * c, 128));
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

  /** Starts loading a deck's track, or (with `sound`) a sound of pads or a drum machine. */
  start(block, sound, frames, channels, rate) {
    const x = this.x;
    return (sound === undefined ? x.eng_load(block, frames, channels, rate) : x.eng_load_sound(block, sound, frames, channels, rate)) === 1;
  }

  /** Copies one chunk of interleaved 16-bit samples into the deck (or the sound) through the loading buffer. */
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

  /**
   * Starts the recording tap from the next block: the master rows go to `port` in buffers of `frames`
   * frames (a whole number of blocks), taken from `buffers` and from those the port gives back.
   * @param {MessagePort} port
   * @param {number} frames
   * @param {ArrayBuffer[]} buffers
   */
  tapOn(port, frames, buffers) {
    this.tapOff();
    const t = { port, frames, pool: buffers.filter((b) => b.byteLength === frames * 8), cur: null, at: 0, first: -1, seq: 0, blocks: 0, grown: 0 };
    port.onmessage = ({ data }) => {
      if (data?.type === 'back' && data.buffer?.byteLength === frames * 8) t.pool.push(data.buffer);
    };
    this.tapped = t;
  }

  /** Copies the block just rendered (engine frame `frame`) into the tap's buffer, and sends a full one. @param {number} frame */
  tapBlock(frame) {
    const t = this.tapped;
    if (!t) return;
    if (t.blocks === 0) this.port.postMessage({ type: 'tapped', on: true, frame });
    if (!t.cur) {
      const b = t.pool.pop();
      if (!b) t.grown++;
      t.cur = b ? new Float32Array(b) : new Float32Array(2 * t.frames);
      t.first = frame;
    }
    const [l, r] = this.master;
    const d = t.cur;
    for (let i = 0, o = 2 * t.at; i < 128; i++, o += 2) {
      d[o] = l[i];
      d[o + 1] = r[i];
    }
    t.at += 128;
    t.blocks++;
    if (t.at === t.frames) {
      t.port.postMessage({ type: 'pcm', seq: t.seq++, frame: t.first, frames: t.frames, data: d, grown: t.grown }, [d.buffer]);
      t.cur = null;
      t.at = 0;
    }
  }

  /** Ends the tap after the last block rendered: what its buffer holds goes as the last message. */
  tapOff() {
    const t = this.tapped;
    if (!t) return;
    const end = this.x.eng_frame();
    if (t.blocks === 0) this.port.postMessage({ type: 'tapped', on: true, frame: end }); // it ended before a block was tapped
    const data = t.cur ?? new Float32Array(0);
    t.port.postMessage({ type: 'end', seq: t.seq, frame: t.cur ? t.first : end, frames: t.at, data, blocks: t.blocks, grown: t.grown }, [data.buffer]);
    t.port.onmessage = null;
    this.port.postMessage({ type: 'tapped', on: false, frame: end, blocks: t.blocks, grown: t.grown });
    this.tapped = null;
  }

  /** Makes room in the next layer of the oldest looper waiting; once all its layers have it, tells the page. */
  room() {
    const r = this.rooms[0];
    const [block, frames] = r;
    const ok = this.x.eng_reserve_layer(block, frames) === 1;
    if (ok && --r[2] > 0) return;
    this.rooms.shift();
    this.port.postMessage({ type: 'room', block, frames: this.x.eng_loop_room(block) });
  }

  resetStats() {
    this.stats = { calls: 0, late: 0, maxLateMs: 0, maxLateFrame: -1, maxLateWorkMs: 0, maxLateSoundMs: 0, maxGapMs: 0, workMs: 0, workMaxMs: 0, chunks: 0 };
  }

  handle(m) {
    const x = this.x;
    switch (m.type) {
      case 'events':
        this.events(m.ev, m.relative);
        break;
      case 'load': { // a newer load of a block replaces the one still arriving
        const ok = this.start(m.block, m.sound, m.frames, m.channels, m.sampleRate);
        this.loading.set(m.block, { id: m.id, frames: m.frames, channels: m.channels, got: 0, ok });
        this.queue = this.queue.filter((c) => c.block !== m.block);
        if (!ok) this.port.postMessage({ type: 'ack', id: m.id, block: m.block, got: 0, done: true, ok: false });
        break;
      }
      case 'room': // a looper's room: one layer a block, after the render (it requests memory)
        this.rooms.push([m.block, m.frames, this.layers]);
        break;
      case 'chunk':
        if (this.loading.get(m.block)?.id === m.id && this.loading.get(m.block).ok) this.queue.push(m);
        break;
      case 'stats':
        this.port.postMessage({ type: 'stats', clock: CLOCK, rejected: this.rejected, refused: x.eng_refused(), ...this.stats, workMeanMs: this.stats.workMs / Math.max(1, this.stats.calls) });
        this.resetStats();
        break;
      case 'tap': // the recording tap: on from the next block, or off after the last one rendered
        if (m.on) this.tapOn(m.port, m.frames, m.buffers);
        else this.tapOff();
        break;
      case 'stall': // a known fault, to check that the watch sees it
        this.stall = { ms: m.ms, left: m.count, every: Math.round(m.everySeconds * sampleRate), next: currentFrame + Math.round(m.everySeconds * sampleRate) };
        break;
      case 'bench': { // blocks this thread on purpose: run it last
        const rate = m.sampleRate ?? sampleRate;
        const rig = m.rig ?? 0;
        x.eng_bench(rate, 0, rig);
        // One block at a time, so that the largest block is known too (to the clock's resolution).
        let maxMs = 0;
        let sum = 0;
        const t = clock();
        for (let i = 0; i < m.blocks; i++) {
          const b = clock();
          sum += x.eng_bench(rate, 1, rig);
          maxMs = Math.max(maxMs, clock() - b);
        }
        this.port.postMessage({ type: 'bench', blocks: m.blocks, rig, sampleRate: rate, ms: clock() - t, maxMs, sum, clock: CLOCK });
        break;
      }
    }
  }

  /**
   * Counts blocks rendered more than LATE_MS behind the best lag so far, and keeps the worst with its frame and the
   * engine's own work over the stretch since the render was last on time (the best lag), against that stretch's sound.
   */
  watch(t) {
    const w = this.timing;
    const s = this.stats;
    if (w.t0 < 0) {
      w.t0 = t;
      w.f0 = currentFrame;
      this.onTime();
    } else {
      const lag = t - w.t0 - (currentFrame - w.f0) * this.msPerFrame;
      const allowed = w.best + 128 * this.msPerFrame * 1e-4; // allow 100 ppm between the two clocks
      if (lag <= allowed) {
        w.best = lag;
        this.onTime();
      } else w.best = allowed;
      const late = lag - w.best;
      if (late > s.maxLateMs) {
        s.maxLateMs = late;
        s.maxLateFrame = currentFrame;
        s.maxLateWorkMs = this.work.ms - w.fromWork;
        s.maxLateSoundMs = (currentFrame - w.from) * this.msPerFrame;
      }
      if (late > LATE_MS) {
        s.late++;
        w.best = lag;
        this.onTime();
      }
      if (t - w.last > s.maxGapMs) s.maxGapMs = t - w.last;
    }
    w.last = t;
    s.calls++;
  }

  /** The render is on time here: a late block's stretch is measured from this frame and this much work. */
  onTime() {
    this.timing.from = currentFrame;
    this.timing.fromWork = this.work.ms;
  }

  process(_inputs, outputs) {
    const t = clock();
    this.watch(t);
    const x = this.x;
    this.fresh();
    x.eng_render(128);
    const out = outputs[0];
    for (let c = 0; c < out.length && c < 4; c++) out[c].set(this.outs[c]);
    const master = outputs[1]; // the master in stereo (host.js, MASTER_OUTPUT)
    for (let c = 0; master && c < master.length && c < 2; c++) master[c].set(this.master[c]);
    if (this.tapped) this.tapBlock(x.eng_frame() - 128);
    this.readAcc += 128;
    if (this.readAcc >= this.readEvery) {
      this.readAcc -= this.readEvery;
      x.eng_readings();
      // origin: the context's frame of engine frame 0 (this block began on currentFrame; the engine has moved on 128)
      const origin = HAS_CURRENT_FRAME ? currentFrame + 128 - x.eng_frame() : null;
      this.port.postMessage({ type: 'r', v: this.readings.slice(), refused: x.eng_refused(), rejected: this.rejected, origin, workMs: this.work.ms, workCalls: this.work.calls });
    }
    if (this.queue.length) {
      this.take();
      this.stats.chunks++;
    }
    if (this.rooms.length) this.room();
    const st = this.stall;
    if (st && currentFrame >= st.next) {
      const until = clock() + st.ms;
      while (clock() < until);
      st.next += st.every;
      if (--st.left === 0) this.stall = null;
    }
    const work = clock() - t;
    this.work.ms += work;
    this.work.calls++;
    this.stats.workMs += work;
    if (work > this.stats.workMaxMs) this.stats.workMaxMs = work;
    return true;
  }
}

registerProcessor('web-audio-kit', EngineProcessor);
