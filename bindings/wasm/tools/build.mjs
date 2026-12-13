// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// Builds the engine as plain WebAssembly (no wasm-bindgen) into pkg/web-audio-kit.wasm.
// With --answers it also renders every script in ../../tests/scripts natively
// into pkg/answers/ (and record.json's master rows, what the recording tap reads, into
// pkg/answers/record.master.f32) and writes the test track pkg/media/test-track.wav, for the browser runs.
import { execFileSync } from 'node:child_process';
import { copyFileSync, mkdirSync, readdirSync } from 'node:fs';
import { fileURLToPath } from 'node:url';

const here = (p) => fileURLToPath(new URL(`../${p}`, import.meta.url));
const run = (cmd, args, cwd) => execFileSync(cmd, args, { cwd, stdio: 'inherit', env: { CARGO_BUILD_JOBS: '4', ...process.env } });

run('cargo', ['build', '--release', '--target', 'wasm32-unknown-unknown'], here(''));
mkdirSync(here('pkg'), { recursive: true });
copyFileSync(here('target/wasm32-unknown-unknown/release/web_audio_kit_wasm.wasm'), here('pkg/web-audio-kit.wasm'));
console.log('built pkg/web-audio-kit.wasm');
if (process.argv.includes('--answers')) {
  const root = here('../..');
  for (const name of readdirSync(here('../../tests/scripts')).filter((f) => f.endsWith('.json'))) {
    run('cargo', ['run', '-q', '--release', '--example', 'render', '--', `tests/scripts/${name}`, `bindings/wasm/pkg/answers/${name.replace('.json', '.f32')}`], root);
  }
  run('cargo', ['run', '-q', '--release', '--example', 'render', '--', 'tests/scripts/record.json', 'bindings/wasm/pkg/answers/record.master.f32', 'master'], root);
  run('cargo', ['run', '-q', '--release', '--example', 'media', '--', 'bindings/wasm/pkg/media/test-track.wav', '30', '44100'], root);
}
