# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

## [0.1.0] - 2026-12-10

### Added

- The engine (Rust, built as plain WebAssembly with no imports): one audio-thread processor whose blocks (output, deck, tone, gain, three-band split, crossfader, limiter) are added, removed, switched off and wired by messages while it plays, with a 5 ms glide on every switch. All sound maths comes from mixing-core.
- One message format, "set this control of this block to this value, at this frame", with JSON Schemas for a message and a script, generated from the engine's table.
- The host in plain JavaScript modules with typed comments: loading the module on the page, the paced track loading, the Rig (add, insert, remove, switch, without a click), readings about 60 times a second. A batch sent with relative frames lands no earlier than the messages still queued for the blocks it names (the engine's `wait`), so Rig operations sent at once take effect in the order they were sent, and the engine ends as the Rig's copy says.
- The `start` control: a block added where its readers heard one of its inputs, or nothing, starts from exactly that instead of from both. So a crossfader or a two-way gain added between two playing sources makes no click where its readers heard one of them, or nothing. Where one reader that sums its inputs is given with both ports, it takes the block once: the Rig points one port at the block (which starts from what the two ports heard together, both inputs or one) and clears the other. A crossfader weighs its inputs and cannot be given both ports: the Rig refuses. A reader that heard another block, or readers that heard different things, change at once. The Rig sends `start` itself, and removes a block with two inputs into readers that take both.
- The file decoder helper, with our own AIFF reader where the browser cannot read AIFF.
- The sound part of the device module: start on a tap, the playback session, start again after an interruption, the output delay and an offset, and one settings table (`SETTINGS`), which also holds the range of the offset and the memory that picks a row. The host takes its defaults (limits, readings per second, loading chunk and window) from it.
- Tests: Rust unit and property tests, the no-click test (measured from 64 frames before each message, natively, in the browser and for the Rig's batches in Node, with a hard cut, an add without `start` and a block read on both ports of one reader, which it must flag; and Rig operations sent at once on the same blocks), the script test natively and in Chromium and Firefox, timing of the full two-deck rig.
