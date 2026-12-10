# Web Audio kit: the browser host

The browser half of [web-audio-kit](https://github.com/chethandvg/web-audio-kit): the engine built as plain WebAssembly (`pkg/web-audio-kit.wasm`, no imports) and the plain JavaScript modules that host it on the browser's audio thread. No build step: the modules carry their types in comments.

```bash
npm install @chethandvg/web-audio-kit
```

| Module | What it does |
|---|---|
| `js/host.js` | `compileEngine` (on the page), `Engine.create` (hands the module to the audio thread), `send` and `set` (messages), `load` (a decoded track in paced 16-bit chunks), `reading` (the latest readings), `stats`, `bench` |
| `js/rig.js` | `Rig`: the page's copy of the rig; `add`, `insert`, `remove`, `switch`, `set`, `connect`, in the order that makes no click |
| `js/decode.js` | `decodeFile`: the browser's decoder first, our own AIFF reader if it cannot read an AIFF file; `readAiff`, `isAiff` |
| `js/device.js` | the sound part of the device module: `SETTINGS` (the one settings table), `settings`, `engineLimits`, `startFromTap`, `askPlayback`, `watchSound`, `outputDelay`, `setOutputOffset`, `capabilities` |
| `js/processor.js` | the AudioWorkletProcessor (loaded by `Engine.create`) |
| `js/table.js` | the kinds of block and the controls, generated from the Rust crate |
| `schema/` | JSON Schemas of a message and of a script |

See the repository's README for the message format and an example. The engine's module and the processor are found next to `js/host.js` (`ENGINE_URL`, `PROCESSOR_URL`); a bundler must copy `pkg/web-audio-kit.wasm` and `js/processor.js` as files.

## Building and testing from source

In `bindings/wasm` of a clone:

```bash
npm install
node tools/build.mjs --answers   # pkg/web-audio-kit.wasm, the native answers and the test track
npm test                         # Node tests (the module, the tables, the AIFF reader, the Rig, the device module)
npm run typecheck                # tsc on the typed comments
npm run test:browser             # Playwright in Chromium and Firefox; serves on port 8871
```

Building needs Rust with the `wasm32-unknown-unknown` target. No wasm-bindgen: the audio thread has no TextDecoder, which wasm-bindgen's glue for text needs.

## Licence

Apache-2.0 ([LICENSE](LICENSE)). Copyright notices are in [NOTICE](NOTICE).
