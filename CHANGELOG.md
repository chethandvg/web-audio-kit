# Changelog

All notable changes are listed here. The format follows [Keep a Changelog](https://keepachangelog.com/en/1.1.0/), and versions follow [Semantic Versioning](https://semver.org/spec/v2.0.0.html).

## [Unreleased]

### Added

- Our own Apple Lossless (ALAC) reader, a port to JavaScript of Apple's open-source ALAC decoder (Apache-2.0; Apple's notice is in NOTICE and in `js/alac.js`), with a small MP4 reader (`js/mp4.js`): mono and stereo, 16, 20, 24 and 32 bits, the moov before or after the sound, any number of stsc entries, stco or co64. `decodeFile` uses it when the browser cannot read an MP4 whose sound is ALAC (measured with Soundcheck on 10 Dec 2026: the owner's Android phone and the laptop's browsers refuse it), in a module Worker, so that the page is not blocked while a long file decodes. It refuses fragmented MP4, more than two channels and broken files with a reason in plain words ("the file is damaged 1:23 into its sound"). Packets of up to 16 384 sample frames are read, Apple's own limit.
- `samplesOf(frames, channels)` in `device.js`: the samples a deck keeps of a track (frames times channels, at most two, at the track's own rate), against which `engineLimits`' `trackSamples` is counted.
- `decodeFile(ctx, bytes, { maxSamples, transfer })`: our readers (ALAC and AIFF) refuse a sound of more samples than `maxSamples`, counted by `samplesOf` (an Error named TooLongError, with the sound's `frames`, `rate` and `channels`), before they ask for its memory; `transfer` moves the bytes to the ALAC worker instead of copying them. Errors from the worker keep their name and fields (RangeError when the memory is not there).
- `mp4Header(blob)` and `soundHeader(bytes)`: an MP4 file's sound length (from its media header), rate and channels, reading only the box headers and the moov box.
- `soundFormat` and `formatOf`: name what is inside a music file, in plain words for messages: the sound of an MP4 file (AAC, MP3, Apple Lossless, FLAC, Opus, Dolby Digital, Dolby Digital Plus, Dolby AC-4, uncompressed PCM, A-law and µ-law telephone sound, AMR, others by their four-letter code), WAV (with its format when it is not PCM), AIFF, AIFF-C, FLAC, Ogg Opus, Ogg Vorbis, MP3 (MP1 and MP2 only when a second frame header confirms it), AAC in ADTS, WebM, Matroska, CAF. `soundFormat` also gives a media type, to ask the browser whether it plays that format, and none where a type would name only the container (WebM, Matroska, CAF, Ogg or WAV whose sound is not found, AIFF-C of another compression).
- When our own reader tries a file and cannot read it, `decodeFile`'s Error carries `reader` and says why in plain words. The settings table's `ownReaders` lists `alac`.
- Tests: Apple Lossless files made by ffmpeg 8.0.1 and by a small test writer (for 20 and 32 bits), each checked sample by sample against its source and ffmpeg's decode; broken copies, whose messages are checked for jargon; hostile files (hours of sound in a few MB, a sample table that claims 2^32 - 1 packets, a million empty boxes); the worker's messages; the names of 30 kinds of file and of text that only starts like MPEG audio; in Chromium and Firefox, the browser's decoder against our reader, and the speed of a 5-minute file.

### Fixed

- `readAiff` no longer fails with a RangeError on a file whose sound chunk starts past its end or whose COMM chunk is cut off. Its messages are in plain words, and it takes `maxSamples` too.

## [0.1.0] - 2026-12-10

### Added

- The engine (Rust, built as plain WebAssembly with no imports): one audio-thread processor whose blocks (output, deck, tone, gain, three-band split, crossfader, limiter) are added, removed, switched off and wired by messages while it plays, with a 5 ms glide on every switch. All sound maths comes from mixing-core.
- One message format, "set this control of this block to this value, at this frame", with JSON Schemas for a message and a script, generated from the engine's table.
- The host in plain JavaScript modules with typed comments: loading the module on the page, the paced track loading, the Rig (add, insert, remove, switch, without a click), readings about 60 times a second. A batch sent with relative frames lands no earlier than the messages still queued for the blocks it names (the engine's `wait`), so Rig operations sent at once take effect in the order they were sent, and the engine ends as the Rig's copy says.
- The `start` control: a block added where its readers heard one of its inputs, or nothing, starts from exactly that instead of from both. So a crossfader or a two-way gain added between two playing sources makes no click where its readers heard one of them, or nothing. Where one reader that sums its inputs is given with both ports, it takes the block once: the Rig points one port at the block (which starts from what the two ports heard together, both inputs or one) and clears the other. A crossfader weighs its inputs and cannot be given both ports: the Rig refuses. A reader that heard another block, or readers that heard different things, change at once. The Rig sends `start` itself, and removes a block with two inputs into readers that take both.
- The file decoder helper, with our own AIFF reader where the browser cannot read AIFF.
- The sound part of the device module: start on a tap, the playback session, start again after an interruption, the output delay and an offset, and one settings table (`SETTINGS`), which also holds the range of the offset and the memory that picks a row. The host takes its defaults (limits, readings per second, loading chunk and window) from it.
- Tests: Rust unit and property tests, the no-click test (measured from 64 frames before each message, natively, in the browser and for the Rig's batches in Node, with a hard cut, an add without `start` and a block read on both ports of one reader, which it must flag; and Rig operations sent at once on the same blocks), the script test natively and in Chromium and Firefox, timing of the full two-deck rig.
