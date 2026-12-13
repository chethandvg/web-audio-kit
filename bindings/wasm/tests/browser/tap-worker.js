// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// The far end of the recording tap, for the browser test (demo.js, wak.tap): a module worker that takes
// the tap's port, checks that each buffer starts where the one before ended (a gap or a double is
// counted), compares every tapped sample, bit for bit, with the native render of the same script's master
// rows (pkg/answers/record.master.f32), and gives each buffer back. `stall` blocks it on purpose, so the
// audio thread runs out of buffers and must make new ones (`grown`) without losing a block.

const s = { frames: 0, buffers: 0, gaps: 0, doubles: 0, differ: 0, compared: 0, past: 0, next: -1, first: -1, grown: 0, blocks: 0, ended: false };
/** @type {Uint32Array} the answer's bits */
let answer = new Uint32Array(0);

/**
 * One message of the tap: its place, its samples against the answer's, then the buffer back.
 * @param {MessagePort} port
 * @param {{ type: string, frame: number, frames: number, data: Float32Array, grown: number, blocks?: number }} m
 */
function take(port, m) {
  if (m.frames > 0) {
    if (s.next >= 0 && m.frame !== s.next) {
      if (m.frame > s.next) s.gaps += 1;
      else s.doubles += 1;
    }
    if (s.first < 0) s.first = m.frame;
    const bits = new Uint32Array(m.data.buffer, m.data.byteOffset, 2 * m.frames);
    for (let i = 0, a = 2 * m.frame; i < bits.length; i += 1, a += 1) {
      if (a >= answer.length) s.past += 1;
      else {
        s.compared += 1;
        if (bits[i] !== answer[a]) s.differ += 1;
      }
    }
    s.frames += m.frames;
    s.next = m.frame + m.frames;
    s.buffers += 1;
  }
  s.grown = m.grown;
  if (m.type === 'pcm') port.postMessage({ type: 'back', buffer: m.data.buffer }, [m.data.buffer]);
  else {
    s.ended = true;
    s.blocks = m.blocks ?? 0;
    port.close();
    postMessage({ type: 'end', ...s });
  }
}

onmessage = async ({ data }) => {
  if (data.type === 'start') {
    answer = new Uint32Array(await (await fetch(data.answer)).arrayBuffer());
    const port = /** @type {MessagePort} */ (data.port);
    port.onmessage = ({ data: m }) => take(port, m);
    postMessage({ type: 'ready', answerFrames: answer.length / 2 });
  } else if (data.type === 'stall') {
    const until = performance.now() + data.ms;
    while (performance.now() < until);
    postMessage({ type: 'stalled' });
  } else if (data.type === 'status') postMessage({ type: 'status', ...s });
};
