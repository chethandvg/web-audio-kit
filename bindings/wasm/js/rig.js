// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The page's copy of the rig: which blocks are present, how they are wired and
// the value of every control. It turns "add", "insert", "remove" and "switch"
// into batches of messages in the order that makes no click:
// - a block is added off, starting from exactly what its readers heard (one
//   of its inputs, both, or silence), wired in, and fades in;
// - a block is switched off (it then passes its inputs, or silence for a
//   source and a looper), and one glide later its readers take those instead
//   and it is removed.
// Each batch is sent with frames relative to its arrival, so its own timing
// holds whatever the delay between page and audio thread (or, given `at`, for
// an engine frame the page has chosen: commit). The host lands a
// batch no earlier than the messages still queued for the blocks it names, so
// operations sent at once take effect in the order they were sent (a removal's
// rewiring one glide later comes before what follows it), and the engine ends
// as this copy says.

import { CONTROLS, KINDS } from './table.js';

/** A reader's other port. */
const OTHER = Object.freeze({ in_a: 'in_b', in_b: 'in_a' });

/**
 * What the Rig needs from an engine (Engine in host.js has it).
 * @typedef {object} EngineLike
 * @property {string[]} layout The kind of every block, by id.
 * @property {number} glideFrames The glide time in frames.
 * @property {(messages: import('./host.js').Message[], options?: { relative?: boolean }) => void} send
 */

/**
 * @typedef {object} BlockState
 * @property {string} kind
 * @property {boolean} present
 * @property {Record<string, number>} controls The values the page has set.
 */

export class Rig {
  /** @param {EngineLike} engine After `await engine.ready`. */
  constructor(engine) {
    this.engine = engine;
    /** @type {BlockState[]} */
    this.blocks = engine.layout.map((kind, id) => ({ kind, present: id === 0, controls: {} }));
  }

  /**
   * The value of a control of a block, or its default.
   * @param {number} id
   * @param {string} control
   */
  value(id, control) {
    return this.blocks[id].controls[control] ?? CONTROLS[control].default;
  }

  /** @param {number} id @returns {[number, number]} The blocks feeding inputs a and b (-1 for none). */
  inputs(id) {
    return [this.value(id, 'in_a'), this.value(id, 'in_b')];
  }

  /**
   * The present blocks reading `id`, with the port each reads it on.
   * @param {number} id
   * @returns {[number, 'in_a' | 'in_b'][]}
   */
  readers(id) {
    /** @type {[number, 'in_a' | 'in_b'][]} */
    const out = [];
    this.blocks.forEach((b, r) => {
      if (!b.present) return;
      for (const port of /** @type {const} */ (['in_a', 'in_b'])) if (this.value(r, port) === id) out.push([r, port]);
    });
    return out;
  }

  /**
   * The first free block of `kind`.
   * @param {string} kind
   */
  free(kind) {
    const id = this.blocks.findIndex((b) => b.kind === kind && !b.present);
    if (id < 0) throw new Error(`no free ${kind}: the device limits hold no more`);
    return id;
  }

  /**
   * Sends a batch and records it.
   * @param {import('./host.js').Message[]} batch Frames relative to the batch's arrival, or with `at` to that frame.
   * @param {{ at?: number }} [options] `at`: the batch lands on this engine frame (each message on `at` plus its
   *   own frame), for a change that must come with an event the page has put on an exact frame (a deck's loop
   *   left with a jump that lands there). A relative batch sent later for the same blocks still lands after it.
   */
  commit(batch, { at } = {}) {
    for (const m of batch) {
      const b = this.blocks[m.block];
      if (m.control === 'present') {
        b.present = m.value === 1;
        b.controls = {};
      } else if (m.control !== 'start') b.controls[m.control] = m.value; // `start` holds only while it fades in
    }
    if (at === undefined) this.engine.send(batch, { relative: true });
    else this.engine.send(batch.map((m) => ({ ...m, frame: at + (m.frame ?? 0) })));
    return batch;
  }

  /**
   * How a new block `id` fed by `a` and `b` takes over the ports in `into`:
   * the messages that point them at it, and the `start` that gives its
   * readers exactly what they heard there (-1 when its dry input, a plus b,
   * already does).
   * - A reader given with both its ports hears the block once: its first port
   *   given takes the block and the other is cleared. What it heard is what
   *   its two ports heard together (`a` on one and `b` on the other: a plus b;
   *   `a` on one and nothing on the other: a). Only a reader that sums its
   *   inputs can be given both ports. A crossfader weighs its two inputs, so
   *   no block on one of them gives what it heard: the Rig refuses.
   * - A reader that heard a block other than `a` and `b` changes cable at once,
   *   as with `connect`, and does not count for `start`.
   * - The block starts from what the readers heard: one of its inputs, both,
   *   or nothing. When they heard different things it starts from both, and a
   *   reader that heard less changes at once.
   * @param {number} id
   * @param {[number, 'in_a' | 'in_b'][]} into
   * @param {number} a
   * @param {number} b
   */
  #takeOver(id, into, a, b) {
    const wired = (a >= 0 ? 1 : 0) | (b >= 0 ? 2 : 0);
    const key = (/** @type {number[]} */ list) => list.filter((s) => s >= 0).sort((x, y) => x - y).join();
    /** What a reader heard on its ports, as a `start`: 0 nothing, 1 a, 2 b, 3 a plus b, -1 anything else. */
    const startFor = (/** @type {number[]} */ sources) =>
      [0, 1, 2, 3].find((s) => (s & wired) === s && key([s & 1 ? a : -1, s & 2 ? b : -1]) === key(sources)) ?? -1;
    /** @type {import('./host.js').Message[]} */
    const cables = [];
    const heard = new Set();
    for (const [r, port] of into) {
      if (cables.some((m) => m.block === r && m.control === port)) continue; // given twice, or the cleared half of a pair
      const other = OTHER[port];
      const both = into.some(([q, p]) => q === r && p === other);
      if (both && !KINDS[this.blocks[r].kind].sums) {
        throw new Error(`block ${r} weighs its two inputs and cannot take block ${id} on both ports: give one port`);
      }
      cables.push({ frame: 0, block: r, control: port, value: id });
      if (both) cables.push({ frame: 0, block: r, control: other, value: -1 });
      const mask = startFor(both ? [this.value(r, port), this.value(r, other)] : [this.value(r, port)]);
      if (mask >= 0) heard.add(mask);
    }
    const start = heard.size === 1 ? [...heard][0] : wired;
    return { cables, start: (start & wired) === wired ? -1 : start };
  }

  /**
   * Adds a block of `kind`: it fades in. `a` and `b` feed its inputs (a source
   * has none); each [reader, port] in `into` is pointed at it in the same
   * frame. It starts from exactly what those readers heard there, so they hear
   * no jump, when they heard one of its inputs, or nothing, or (one reader that
   * sums its inputs, given with both ports) `a` on one port and `b` or nothing
   * on the other: then that reader takes it on one port and the other is
   * cleared. A crossfader cannot be given both ports. A reader that heard
   * another block, or readers that heard different things, change at once, as
   * with `connect` (see #takeOver).
   * @param {string} kind
   * @param {{ a?: number, b?: number, into?: [number, 'in_a' | 'in_b'][], controls?: Record<string, number> }} [options]
   * @returns {number} The new block's id.
   */
  add(kind, { a = -1, b = -1, into = [], controls = {} } = {}) {
    if (!(kind in KINDS) || kind === 'output') throw new Error(`cannot add a ${kind}`);
    const id = this.free(kind);
    const [ia, ib] = KINDS[kind].source ? [-1, -1] : [a, b];
    /** @type {import('./host.js').Message[]} */
    const batch = [{ frame: 0, block: id, control: 'present', value: 1 }];
    if (ia >= 0) batch.push({ frame: 0, block: id, control: 'in_a', value: ia });
    if (ib >= 0) batch.push({ frame: 0, block: id, control: 'in_b', value: ib });
    const { cables, start } = this.#takeOver(id, into, ia, ib);
    // a block silent when off (a source, a looper) starts from silence: only one that passes its inputs takes `start`
    if (start >= 0 && KINDS[kind].offIsDry) batch.push({ frame: 0, block: id, control: 'start', value: start });
    for (const [control, value] of Object.entries(controls)) batch.push({ frame: 0, block: id, control, value });
    this.commit([...batch, ...cables]);
    return id;
  }

  /**
   * Adds a block right after `after`: it reads `after`, and every block that
   * read `after` now reads it.
   * @param {string} kind
   * @param {number} after
   * @param {Record<string, number>} [controls]
   */
  insert(kind, after, controls = {}) {
    return this.add(kind, { a: after, into: this.readers(after), controls });
  }

  /**
   * Removes a block without a click: off now, so that it passes its inputs
   * (silence for a source and a looper, which play only their own sound); one
   * glide later its readers take those instead and it is removed. A block that
   * passes two inputs needs readers that can take both: their other input
   * free, and a kind that sums its inputs.
   * @param {number} id
   */
  remove(id) {
    const block = this.blocks[id];
    if (id === 0 || !block?.present) throw new Error(`block ${id} cannot be removed`);
    const passes = KINDS[block.kind].offIsDry ? this.inputs(id).filter((s) => s >= 0) : [];
    const g = this.engine.glideFrames;
    /** @type {import('./host.js').Message[]} */
    const batch = [{ frame: 0, block: id, control: 'on', value: 0 }];
    for (const [r, port] of this.readers(id)) {
      const other = OTHER[port];
      if (passes.length === 2 && (this.value(r, other) >= 0 || !KINDS[this.blocks[r].kind].sums)) {
        throw new Error(`block ${id} passes two inputs when off and block ${r} can take only one: free its ${other} first`);
      }
      batch.push({ frame: g, block: r, control: port, value: passes[0] ?? -1 });
      if (passes.length === 2) batch.push({ frame: g, block: r, control: other, value: passes[1] });
    }
    batch.push({ frame: g, block: id, control: 'present', value: 0 });
    return this.commit(batch);
  }

  /**
   * Switches a block on or off (it glides).
   * @param {number} id
   * @param {boolean} on
   */
  switch(id, on) {
    return this.set(id, 'on', on ? 1 : 0);
  }

  /**
   * Sets a control now.
   * @param {number} id
   * @param {string} control
   * @param {number} value
   */
  set(id, control, value) {
    return this.commit([{ frame: 0, block: id, control, value }]);
  }

  /**
   * Feeds input `port` of block `id` from `source` (-1: nothing). A cable
   * changes at once, as a real one does: switch the block off first for no click.
   * @param {number} id
   * @param {'in_a' | 'in_b'} port
   * @param {number} source
   */
  connect(id, port, source) {
    return this.set(id, port, source);
  }
}
