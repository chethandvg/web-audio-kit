# Web Audio kit

**The engine host for sound in the browser: one audio-thread processor in WebAssembly whose blocks can be added, removed and switched off while it plays, driven by one message format.**

[![CI](https://github.com/chethandvg/web-audio-kit/actions/workflows/ci.yml/badge.svg)](https://github.com/chethandvg/web-audio-kit/actions/workflows/ci.yml)
[![Licence](https://img.shields.io/badge/licence-Apache--2.0-blue)](LICENSE)
[![crates.io](https://img.shields.io/crates/v/web-audio-kit)](https://crates.io/crates/web-audio-kit)
[![npm](https://img.shields.io/npm/v/@chethandvg/web-audio-kit)](https://www.npmjs.com/package/@chethandvg/web-audio-kit)

Part of **[Frequencies of Life](https://chethandvg.github.io/frequencies-of-life/)**, open code for the rhythms of life in which every claim says how it is known: proved, verified, tested, referenced or assumed.

## What is in it

| Part | What it does |
|---|---|
| **The engine** (Rust, `src/`) | Blocks in a fixed pool, wired into a graph by messages and rendered in the order of that graph, 128 frames at a time. Built as plain WebAssembly with no imports (`bindings/wasm/src`): numbers and arrays in linear memory, no wasm-bindgen glue on the audio thread, no shared memory, so a static host with no special headers (GitHub Pages) is enough. |
| **Blocks** | `output` (block 0: input a plus input b), `deck` (a held 16-bit track at a rate, forwards or backwards), `tone`, `gain`, `split` (the three-band split with a gain and a kill per band), `crossfader` (smooth or sharp), `limiter` and `filter` (the DJ filter: one control from low-pass through neutral to high-pass, and Edge). All their sound maths comes from [mixing-core](https://github.com/chethandvg/mixing-core): `ThreeBandEq`, `Crossfader`, `Limiter`, `DjFilter`, and the deck's `Player` and `Playhead` (exact position accounting). |
| **One message format** | "Set this control of this block to this value, at this frame." Adding, removing, switching off and wiring are controls too. JSON Schemas: [`message.schema.json`](bindings/wasm/schema/message.schema.json), [`script.schema.json`](bindings/wasm/schema/script.schema.json). |
| **Readings** | About 60 times a second, per block: the RMS level of the low, mid and high band of its output, a deck's place in its track, the peak (the largest absolute sample; above 1 is over full scale) the RMS level of the whole output (where two bands overlap, the bands' powers add to less than the whole: at a crossover about 3 dB less), and the RMS level of its left and of its right channel (a master's two meters). The host keeps each block's largest peak until the page asks for it (`engine.peak(block)`), so a short clip between two frames of the page is not lost; asked again before a new reading, it gives the same. `engine.mean(block)` gives each band's level over the same readings, so a page that draws slower than readings come still sees every beat. |
| **The host** (`bindings/wasm/js/`) | Plain JavaScript modules with typed comments, no build step: loads the module on the page and hands it to the audio thread, sends messages, loads tracks in paced 16-bit chunks, and the Rig, which adds, inserts and removes blocks in the order that makes no click. |
| **The file decoder helper** | The browser's `decodeAudioData` first; if it cannot read the file, our own readers: for AIFF a small one (uncompressed PCM, big- or little-endian; tested at 16 and 24 bits, while 8 and 32 bits are read but not tested); for MP4 (.m4a, .mp4, .mov) whose sound is Apple Lossless (ALAC) a port of Apple's own ALAC decoder (mono and stereo, 16, 20, 24 and 32 bits), which runs in a module Worker so that a long file does not block the page. Our readers refuse a sound of more samples than `maxSamples` (counted as a deck keeps them) before they ask for its memory; `mp4Header` tells an MP4 file's length, rate and channels from its header alone. `soundFormat` names what is inside a file for messages ("Dolby Digital Plus (E-AC-3)", "Ogg Vorbis", "WAV (µ-law)", "A-law telephone sound") and gives a media type to ask the browser whether it plays that format (none where a type would name only the container, as for Matroska); `formatOf` gives the name alone. |
| **The device module's sound part** | Starting sound on a tap, the "playback" audio session where `navigator.audioSession` exists, noticing a suspended or interrupted context and offering a start-again, the output delay (`baseLatency`, `outputLatency`) plus an offset, and one settings table of device limits (`SETTINGS`: blocks of each kind, memory per track, loading chunk and window, the offset and its range, readings per second, our own readers, and the memory that picks a row). The host takes its defaults from it. |

## Claims and evidence

<!-- claims-table:start -->
| Claim | Level | Statement | Evidence |
|---|---|---|---|
| `webaudio:REALTIME` | T | Rendering, messages and readings request no memory: an allocation counter saw 0 allocations over 3000 blocks of 128 frames of the full two-deck rig at 48 kHz, with deck rate changes, crossfader moves, seeks, a limiter switched off and on, a tone and a split added, wired in, switched off, wired round and removed again and again, and a filter added after a deck, swept to a low-pass and across its middle to a high-pass, switched off and removed again and again, and readings taken every sixth block. Loading a track into room set up beforehand requests no memory (two loads of 57 421 stereo frames); without room, each chunk of at most 32 768 samples requests at most one piece of 64 KB. | [`tests/realtime.rs`](tests/realtime.rs) |
| `webaudio:NO-CLICK` | T | Adding, removing and switching off blocks while a tone plays makes no click: around every message of the no-click script (a 440 Hz tone at level 0.5 through a gain, at 48 kHz, each change 30 frames after a multiple of 12 000 so that the tones are not at a zero crossing: a split added, a band killed, the split switched off and on, a limiter added and removed, the split removed, the tone switched off and on, the gain changed and switched off, a crossfader added and moved; then, with a second tone of 1 kHz sounding, a crossfader and a two-way gain each added on both tones where the output heard only the first, the crossfader moved and removed with the output taking both its inputs; the tone removed; then the tone brought back, the two-way gain removed with the output taking both its inputs, one on each port, and a crossfader added between those two where the output summed them, read on one port of the output with the other cleared in the same frame, and removed again; last, with both tones sounding, a filter added between the tone and the gain, where it passes the sound unchanged, moved to a low-pass, given some Edge, switched off, moved while off across the middle to a high-pass, switched on and removed), the largest jump between neighbouring samples, measured from 64 frames before the message, is at most the sound's own largest step plus 2·peak/240, the most a straight 5 ms crossfade can add (measured: at most 1.029 times the sound's own step); over 72 events at random times with random tones from 80 Hz to 4 kHz and levels from 0.1 to 1, at most 1.259 times. The same measure finds a hard cut 8.6 times the tone's step, the script's two-input blocks added without start, so that they begin from both inputs, 7.0 and 3.2 times its bound, and the crossfader read on both ports of the output, which sounds both tones twice at once, 4.5 times. A block added where its readers heard one of its inputs, both (one reader that sums its inputs, one on each port), or nothing, starts from exactly that. A block with a delay line (the limiter) holds off for its look-ahead before it fades in, so that the delayed sound does not start with a jump. | [`tests/no_click.rs`](tests/no_click.rs), [`tests/scripts/no-click.json`](tests/scripts/no-click.json), [`bindings/wasm/tests/rig.test.mjs`](bindings/wasm/tests/rig.test.mjs) |
| `webaudio:BLOCK-SIZE` | T | Messages land on their exact frame and the sound does not depend on the block size: rendered in blocks of 128 frames and in random blocks of 1 to 128 frames, 60 runs of 300 random messages each (2 880 000 samples, every kind of block, the filter and the deck's shift included) differed in 12 samples by at most 3.0e-8, the two-deck script in 26 samples by at most 3.0e-8 and the no-click script in none. Every difference is a deck's: it counts its read positions from the start of each piece it renders, so a different cut can change the last bit of a sample. With the messages to decks left out, the 60 runs were the same bit for bit. | [`tests/properties.rs`](tests/properties.rs), [`tests/script.rs`](tests/script.rs) |
| `webaudio:ROBUST` | T | Random messages never break the engine: in 60 runs of 300 random messages to every kind of block, the deck's shift included (18 000 queued, of which 9 111 were refused when applied: adding a block that is there, removing one that is on or read, a loop in the wiring, a start after the frame its block was added in), every output sample was finite and within ±1, and the render order always put each present block after the blocks it reads. Messages with an unknown block or control, a control the block's kind does not have, or a value out of range are refused by the queue. | [`tests/properties.rs`](tests/properties.rs) |
| `webaudio:SHIFT` | T | A shift moves a deck's place by its amount, counted from where the deck is at the jump, so the move does not depend on when the message lands: on a deck playing a 44.1 kHz track at rate 1.03 in a 48 kHz engine, a shift of 12 345.678 track frames landing at frame 1 000, 3 333 or 100 000 left the place, at frame 240 000, 12 345.678 frames from where it is without the shift (within 1.5e-11 frames). A stopped deck moves at once, and a move past the start stops there; while a playing deck fades out for a jump, a seek then a shift lands at the seek's place plus the shift, and a shift then a seek at the seek's place. | [`tests/script.rs`](tests/script.rs) |
| `webaudio:DECK-POSITION` | T | A deck keeps mixing-core's exact place: after 40 random runs of up to seven rates from −4 to 4, for up to 20 000 frames each, rendered in random block sizes, the deck's position equals mixing_core::position_after for the same rates and frames bit for bit. | [`tests/properties.rs`](tests/properties.rs) |
| `webaudio:DECK-SOUND` | T | A deck plays what mixing-core plays: for a stereo and a mono track (the mono one on both channels), with linear and with cubic interpolation, from random positions at random rates from −3 to 3, the output after the deck's 5 ms fade-in equals mixing_core::play on the same 16-bit track held in one array, within 1e-6 (largest difference measured 3.0e-8, one step of a 32-bit float near 0.25), although the deck keeps its track in 64 KB pieces. | [`tests/properties.rs`](tests/properties.rs) |
| `webaudio:SCRIPT-BROWSER` | T | A script (a setup plus a list of messages) renders the same natively and in the browser: the two-deck script (384 000 frames: two decks, one at 44.1 kHz, through splits, channel faders, the crossfader, a master gain and the limiter, with 19 changes) and the no-click script (408 000 frames, a filter among its blocks) rendered in an OfflineAudioContext equal the native render within 1e-6; measured on 10 Dec 2026: equal bit for bit in Chromium 159 and Firefox 159, nothing refused. | [`bindings/wasm/tests/browser/run.mjs`](bindings/wasm/tests/browser/run.mjs), [`tests/scripts/two-deck.json`](tests/scripts/two-deck.json), [`tests/scripts/no-click.json`](tests/scripts/no-click.json), [`examples/render.rs`](examples/render.rs) |
| `webaudio:READINGS` | T | Readings name the right band and the deck's place: a tone of level 0.5 at 80 Hz, 1 kHz and 9 kHz reads loudest in the low, mid and high band, more than 10 times any other band, within 0.03 of its RMS of 0.354; a deck's reading is its exact position; each block's peak reading is the largest absolute sample of its output since the reading before (a tone of level 0.8 read 0.8 and a gain of 2 after it 1.6, over full scale, while the output's own samples were held at 1), and the host keeps each block's largest peak over the readings until it is asked for, and gives each band's level over the same readings as the root of the mean of their powers (four readings with one beat of 0.4 among them gave 0.2, where the latest reading alone gave 0); each block's level reading equals the RMS of its whole output within 1e-6 (tones of 0.5 at 250 Hz, 1 kHz and 2.5 kHz), where at the crossovers (250 Hz and 2.5 kHz) the three bands' powers add to 3.01 dB less; and each block's left and right readings equal the RMS of its left and right channel within 1e-4 (a stereo track with a 443 Hz tone at 0.6 on the left and a 1 kHz tone at 0.15 on the right read 0.424251 and 0.106064 at the deck and at a gain after it, as the output's channels). In Chromium 159 and Firefox 159 the readings arrived 59.9 to 60.2 times a second (seven runs on 10 Dec 2026), and a deck at rates 1.08, −1 and 0.92 moved by that rate per frame, within 1e-9, from two readings 1 s apart. | [`tests/script.rs`](tests/script.rs), [`tests/strip.rs`](tests/strip.rs), [`bindings/wasm/tests/engine.test.mjs`](bindings/wasm/tests/engine.test.mjs), [`bindings/wasm/tests/browser/run.mjs`](bindings/wasm/tests/browser/run.mjs) |
| `webaudio:QUANTIZE` | T | The page converts a track to 16 bits exactly as the engine does: for 340 016 values (every half step from just below −1 to just above 1, special values and 200 000 pseudo-random floats) the page's quantize equals the engine's eng_quantize. | [`bindings/wasm/tests/engine.test.mjs`](bindings/wasm/tests/engine.test.mjs) |
| `webaudio:AIFF-READ` | T | Our AIFF reader returns every sample exactly from files that ffmpeg 8.0.1 wrote: 16-bit big-endian stereo AIFF at 44.1 kHz, 24-bit big-endian mono AIFF at 48 kHz and 16-bit little-endian ('sowt') AIFF-C at 22.05 kHz, 1500 frames each; it refuses compressed AIFF-C. In Chromium 159 and Firefox 159 the browser's decoder refused all three, so the decoder helper read them with our reader, every sample exact. | [`bindings/wasm/tests/aiff.test.mjs`](bindings/wasm/tests/aiff.test.mjs), [`bindings/wasm/tests/browser/run.mjs`](bindings/wasm/tests/browser/run.mjs) |
| `webaudio:ALAC-READ` | T | Our Apple Lossless (ALAC) reader, a port of Apple's ALAC decoder, returns every sample exactly: eight .m4a files decode to their source samples and to ffmpeg 8.0.1's own decode, bit for bit, as whole numbers and as floats. ffmpeg wrote 16-bit stereo at 44.1 kHz (its moov at the end, its sound track after a video track, with two stsc entries; and with +faststart), 16-bit mono at 22.05 kHz and 24-bit stereo at 48 kHz; our test writer wrote 20- and 32-bit mono and stereo, which ffmpeg cannot write. Between them they hold verbatim frames, mid-side mixing, shifted-off low bytes, the first-order pre-pass, predictor orders 0, 4, 5, 6 and 8 and a short last frame; a copy with co64 for stco reads the same. Fill and data stream elements, mode 1 and verbatim 32-bit stereo frames, which ffmpeg does not decode, give back their source. Fragmented MP4, more than two channels, other bit depths and packets of more than 16384 samples (Apple's own limit) are refused with a reason in plain words, and 4065 broken copies (cut every 7 bytes, or 1 to 8 bytes changed at random) each ended in a result (1677) or a plain Error (2388), whose messages hold no format jargon. With a limit in samples, counted as a deck keeps them (frames times channels, at most two, at the file's own rate), each of the eight files is read with exactly its own count and refused with one sample less; a file of 8 MB that holds 20 hours of silence is refused by its header and packet count before its output is asked for; a sample table that makes 6.4 million 1-byte packets is counted and refused before its tables are asked for; its length, rate and channels from the MP4 header (mp4Header) match; a sample table that claims 2^32 - 1 packets gives tables of only the packets the file holds; and a moov box with a million empty boxes after the track is still named Apple Lossless within 200 ms. In Chromium 159 and Firefox 159 on 10 Dec 2026 the browser's decoder refused all eight files (EncodingError) and the decoder helper read them, every sample exact. A 5-minute 44.1 kHz 16-bit stereo file (14.1 MB) took about 1.0 s to decode on the page in Chromium 159 and about 1.3 to 1.4 s in Firefox 159 on the owner's laptop; through the decoder helper it decodes in a worker, and the page never paused more than about 12 ms. | [`bindings/wasm/tests/alac.test.mjs`](bindings/wasm/tests/alac.test.mjs), [`bindings/wasm/tests/browser/run.mjs`](bindings/wasm/tests/browser/run.mjs), [`bindings/wasm/tests/fixtures/make.mjs`](bindings/wasm/tests/fixtures/make.mjs) |
| `webaudio:FILTER` | T | The filter block runs mixing-core's DjFilter and keeps the rules of every block: in the middle it passes its input bit for bit (added there with full Edge, and back there after a jump to a low-pass, for tones at 40 Hz, 440 Hz, 5 kHz and 15 kHz), and switched off it gives its input bit for bit, as a gain does. At -0.5 and +0.5 (a low-pass and a high-pass at 632 Hz) a tone two octaves past the cutoff came out 24.25 and 24.12 dB down, and one an octave inside it 0.02 dB down. No jump of its control clicks or passes the open middle's sound: a move across the middle, or larger than 0.1 of the control, is a crossfade over 5 ms from the filter as it is to a second one set at the new place, whose memory has first heard the last 4096 frames of the input (the older half fading in). For 16 such moves in one message (end to end both ways, -0.9 to 0.9, -0.6 to 0.6, 0.5 to -0.5, -0.02 to 0.02, back to the middle from -1, -0.6, 0.6 and 1, out of it to -1, 0.6 and 1, -0.1 to -0.9, 0.9 to 0.1, -0.25 to -0.5), with Edge 0, 0.2 and 1 and tones of 0.5 at 101.7 Hz, 443 Hz, 809.3 Hz, 2011.7 Hz and 7919 Hz (they drift against the sample grid), the largest step was at most 0.992 of the no-click bound of the sound before and after the move (its own largest step plus 2·peak/240), and the output on the way was never louder than the louder of before and after by more than 0.154 of that bound (+0.029 dB). With the earlier rule (a glide through the middle that rested there 64 frames) a jump from -1 to +1 let the full tone through for about 7 ms. Until the block has heard 4096 frames since it was added, a move that crossfades waits for them: a jump to -0.8 with full Edge, 0, 30, 300 or 2000 frames after the block was added under a 100 Hz tone, stayed within 0.618 of the bound in step and 0.258 in level; primed from the silence before the block was there, it had reached 14.7 times the bound in level. The five moves of a hand's size listed in the notes glide, a sweep: with Edge 0 their largest step was 0.992 of the bound and their rise +0.077 dB, with Edge 0.2 0.992 and +0.155 dB. | [`tests/strip.rs`](tests/strip.rs), [`tests/scripts/no-click.json`](tests/scripts/no-click.json), [`bindings/wasm/tests/rig.test.mjs`](bindings/wasm/tests/rig.test.mjs), [`bindings/wasm/tests/browser/run.mjs`](bindings/wasm/tests/browser/run.mjs) |
| `webaudio:GAIN-3DB` | T | A gain block gives exactly +3 dB, the channel's Gain at its top: at 10^(3/20) a 997 Hz tone came out 3.000000001 dB louder than at 1 (RMS over one second), and once the block had faded in each sample was within 5.1e-8 of 10^(3/20) times the plain one, the rounding of two 32-bit floats. | [`tests/strip.rs`](tests/strip.rs) |
<!-- claims-table:end -->

Levels: **P** machine-checked proof (Lean 4) · **V** verified numerics · **T** tested · **R** referenced (DOI or PMID) · **M** model assumption.

## The message format

A message sets one control of one block. In JSON:

```json
{ "frame": 96000, "block": 21, "control": "on", "value": 0 }
```

- `frame`: the engine frame it lands on, exactly (frames since the engine started). Left out, or already past: the start of the next block. A host may also send a batch whose frames count from the block in which it arrives (`send(messages, { relative: true })`), so that the batch keeps its own timing; such a batch lands no earlier than the last message still queued that names one of its blocks (as its block, or as the source of a wiring), so batches take effect in the order they were sent.
- `block`: the block's id. Block 0 is the output; then come the decks, tones, gains, splits, crossfaders, limiters and filters, as many of each as the device's limits hold (by default 4, 2, 8, 4, 2, 2 and 4: ids 1 to 4 are decks, 5 and 6 tones, 7 to 14 gains, 15 to 18 splits, 19 and 20 crossfaders, 21 and 22 limiters, 23 to 26 filters).
- `control` and `value`:

| Control | Kinds | Values |
|---|---|---|
| `present` | all but the output | 1 adds the block (it fades in); 0 removes it, only once it is off and no block reads it |
| `on` | all | 1 on, 0 off. Off, an effect passes its dry input (a plus b) and a source is silent and stands still |
| `in_a`, `in_b` | output, gain, split, crossfader, limiter, filter | the block feeding that input, or -1 |
| `level`, `freq` | tone | 0 to 1; 1 to 20 000 Hz |
| `play`, `rate`, `seek`, `interp` | deck | 1 plays, 0 pauses; -4 to 4 (negative plays backwards); a position in track frames; 0 linear, 1 cubic |
| `shift` | deck | a move of the place by this many track frames (negative: back), counted from where the deck is at the jump, so the move does not depend on when the message lands; the place stops at the start of the track |
| `gain` | gain | 0 to 4, linear |
| `low`, `mid`, `high`, `kill_low`, `kill_mid`, `kill_high` | split | 0 to 4, linear; 1 kills the band |
| `x`, `curve` | crossfader | 0 only input a, 1 only input b; 0 smooth (constant power), 1 sharp (cut) |
| `filter`, `edge` | filter | -1 a low-pass at 20 Hz, 0 the middle (the sound unchanged), 1 a high-pass at 20 kHz (at most 0.45 of the sample rate), even in pitch between; Edge 0 to 1 (Q 0.71 to 4) |
| `start` | gain, split, crossfader, limiter, filter | only in the frame the block is added: what it fades in from, 3 input a plus input b (its dry input, the default), 1 input a, 2 input b, 0 silence |

The engine refuses at once a message with an unknown block or control, a control the block's kind does not have, or a value out of range. It also refuses, when its frame comes, a message that does not fit the state then (adding a block that is there, removing one that is on or still read, a loop in the wiring, a `start` after the frame its block was added in); the readings carry the count. The tables come from one place, `src/table.rs`: `cargo run --example describe -- --write` writes [`bindings/wasm/js/table.js`](bindings/wasm/js/table.js) and the schemas from it, and a test fails when they are stale.

A **script** is a setup plus a list of messages ([`tests/scripts/`](tests/scripts)). The same script renders natively (`cargo run --release --example render -- tests/scripts/two-deck.json out.f32`) and in the browser, and the two are compared.

## No click: the 5 ms glide

Every switch, gain, band, fader and transport glides in a straight line over 5 ms (mixing-core's `RAMP_SECONDS`: 240 frames at 48 kHz, 221 at 44.1 kHz). Why 5 ms: short enough to feel instant to a hand, and long enough that the glide adds less to each step than a tone moves by itself. A straight fade over R frames adds at most peak/R to a step; a sine's own largest step is 2·peak·sin(π·f/sr). The fade's part is the smaller one for every tone above about sr/(2π·R), which is 32 Hz for 5 ms at any sample rate (computed).

- **Adding** a block starts it off, where its output is exactly its dry input (or silence for a source), wires it in in the same frame, and fades it in. A block with a delay line (the limiter's 1.5 ms look-ahead) first holds off for that long, so that the delayed sound does not start with a jump.
- **Starting from what was heard:** a block with two inputs whose readers heard only one of them (a crossfader put between two playing decks where the output heard deck A, say) would start from both at once. With `start` in the same frame it starts from that one input instead (or from silence, when its readers heard nothing), and the other input joins once it has faded in, when it is no longer heard. The Rig sends `start` itself.
- **A reader that summed both inputs:** when the output heard deck A on `in_a` and deck B on `in_b`, a crossfader between them starts from A plus B, which the output heard. Give the Rig both ports (`into: [[0, 'in_a'], [0, 'in_b']]`): the output then reads the crossfader on `in_a` and `in_b` is cleared in the same frame, so it hears the crossfader once. (Pointing both ports at it would sound A plus B twice at once.) The same holds when one port heard an input and the other nothing: the reader takes the block once. Only a reader that sums its inputs can be given both ports; a crossfader weighs its two inputs, so the Rig refuses to give one block both of its ports.
- **What the Rig cannot keep smooth:** a reader that heard another block changes cable at once, as with `connect`; and when the given readers heard different things (one input A, another nothing), the block starts from both inputs and a reader that heard less changes at once.
- **Switching off** fades to the dry input (an effect; for a crossfader both sides in full) or to silence (a source, which then stands still).
- **Removing** is two steps: off, then one glide later its readers take what it passed (its input, both its inputs, or nothing for a source) and it goes. A block with two inputs goes only into readers that can take both: their other input is free and they sum their inputs (not a crossfader); the Rig refuses otherwise. The engine refuses a removal while the block is on or still read; the Rig sends the right order.
- **The filter's jumps:** a move of a hand's size on one side of the middle (at most 0.1 of the control, about an octave; an arrow key is 0.05) glides, a sweep: that is the filter's own sound, and with Edge up a sweep lifts what the cutoff passes. Every other move is a crossfade over the glide from the filter as it is to a second filter set at the new place: a move across the middle (below it a low-pass whose cutoff falls from the top, above it a high-pass whose cutoff rises from 20 Hz: one memory cannot serve both, and the way between them leads through the open middle) and any larger move (Home, End, a big step, a tap on the scale, the default). Before it is heard, the second filter runs over the last 4096 frames of the input, the older half fading in, so that its memory holds the sound so far. Until the block has heard 4096 frames since it was added (85 ms at 48 kHz), such a move waits for them, so that the memory is never primed from the silence before the block was there; a value given in the frame the block is added waits too, while the block fades in at the middle. So a jump from one end to the other is never louder on the way than before or after it (`webaudio:FILTER`). It costs time once: on the laptop, in Node, a block with a jump took 41 µs (median; at most 107 µs) against 11 µs without, for a tone through the filter.
- **Seeking** a playing deck fades out, jumps and fades in; so does a **shift**, whose move is counted from the place at the jump. **Loading** a track is refused while the deck can be heard: pause it first.
- A cable changed with `in_a` or `in_b` changes at once, like a real patch cable: switch the block off first for no click.
- **In order:** the Rig sends each operation as one relative batch, and the host lands a batch no earlier than what earlier batches still have queued for its blocks. So operations sent at once take effect in the order they were sent: an add right after a removal waits for the removal's rewiring, one glide (5 ms) later, and the engine ends as the Rig's copy says. A message queued for a frame further ahead holds back the batches that name its blocks until then.

## Use

**JavaScript** (no build step; `npm install @chethandvg/web-audio-kit` once it is published):

```js
import { Engine, Rig, compileEngine, decodeFile, engineLimits, settings, startFromTap, watchSound } from '@chethandvg/web-audio-kit';

button.onclick = async () => {
  const ctx = new AudioContext({ latencyHint: 'interactive' });
  await startFromTap(ctx); // asks for the "playback" session where there is one, then resumes
  const device = settings(); // this device's row of the settings table
  const engine = await Engine.create(ctx, await compileEngine(), { limits: engineLimits(device, ctx.sampleRate) });
  engine.node.connect(ctx.destination);
  await engine.ready;
  const rig = new Rig(engine);
  const tone = rig.add('tone', { controls: { freq: 440, level: 0.3 }, into: [[0, 'in_a']] });
  const split = rig.insert('split', tone); // fades in, no click
  rig.set(split, 'kill_low', 1);
  rig.remove(split); // off, then out
  const deck = rig.add('deck');
  const track = await decodeFile(ctx, await file.arrayBuffer()); // our own readers for AIFF and Apple Lossless
  await engine.load(deck, track, { chunkSamples: device.chunkSamples, window: device.loadWindow });
  watchSound(ctx, ({ needsTap }) => (again.hidden = !needsTap)); // "Start again" calls startFromTap(ctx)
  engine.on('r', () => draw(engine.reading(tone))); // { frame, low, mid, high, position, peak, rms, left, right }
};
```

**Rust** (the same engine without a browser, for tests and offline renders):

```toml
[dependencies]
web-audio-kit = "0.1.0"
```

```rust
use web_audio_kit::{Control, Engine, Kind, Limits, Message};

let limits = Limits::DEFAULT;
let mut engine = Engine::new(48_000, limits)?; // every block is set up here
let tone = limits.first(Kind::Tone);
let m = |block, control, value| Message { frame: 0, block, control, value };
for msg in [m(tone, Control::Present, 1.0), m(0, Control::InA, tone as f64)] {
    assert!(engine.send(msg));
}
engine.render(128); // no memory requested, no lock, no text
let mut readings = vec![0.0; engine.reading_len()];
engine.readings(&mut readings);
```

Left out, `Engine.create` takes the limits and the readings per second, and `engine.load` the chunk size and the loading window, from this device's row of the settings table (`settings()`), never from fixed numbers in the host. `DEFAULT_LIMITS` (and Rust's `Limits::DEFAULT`) are only the limits of a script that gives none.

The test page `bindings/wasm/demo/` plays a tone and a track of your own through a crossfader, with a split and a limiter to add, remove and switch off while it plays. In `bindings/wasm`: `node tools/build.mjs`, then `node tools/serve.mjs`, then open `http://127.0.0.1:8871/bindings/wasm/demo/`.

## Real time

- **Everything is set up beforehand.** `Engine::new` sets up every block the device's limits allow (a pool), so adding a block requests no memory. `render`, the messages and the readings request none, take no lock and handle no text (`webaudio:REALTIME`).
- **Blocks of 128 frames**, split at the exact frame of each message.
- **Tracks** are kept in pieces of 64 KB. The page converts each chunk to 16 bits just before it sends it; at most `loadWindow` chunks are in flight (16 in the standard row of the settings table); the audio thread stores at most one per block; memory comes one 64 KB piece at a time, or none when room was set up (`reserve`). This is the pacing M0 Trial B found.
- **A dropout watch** on the audio thread counts blocks rendered more than 20 ms late (`engine.stats()`). It counted 3 of 3 injected 40 ms stalls in Chromium and in Firefox.

**Time for one 128-frame block of the full two-deck rig** (two decks playing, a split and a channel fader each, the crossfader, a master gain, the limiter and the output, every block metered), measured on 10 Dec 2026 on the owner's laptop (Ryzen 7 6800H) while other builds ran:

| Where | Time per block | Share of the budget |
|---|---|---|
| Native, 20 000 blocks at 48 kHz | mean 34.0 µs, p99 49.9 µs, worst 185.2 µs | 1.3 % of 2 667 µs (p99: 1.9 %) |
| Native, 20 000 blocks at 44.1 kHz | mean 33.9 µs, p99 45.6 µs | 1.2 % of 2 902 µs |
| Chromium 159, audio thread, 2000 blocks at 48 kHz (four runs) | 38.5 to 44 µs | 1.4 to 1.7 % of 2 667 µs |
| Firefox 159, audio thread, 2000 blocks at 48 kHz (three runs) | 45 to 50.5 µs | 1.7 to 1.9 % of 2 667 µs |

On the audio thread only `Date.now` exists (1 ms steps), so the time is taken over 2000 blocks (77 to 101 ms in all). The runs: `cargo run --release --example bench`, and `wak.bench` in the browser tests.

## How it is verified

- **CI** (`.github/workflows/ci.yml`) runs the shared Rust job: `cargo fmt --check`, clippy, `cargo test --all-targets` and the doctests. The WebAssembly build, its Node tests and the npm package are not in CI yet: the shared workflows expect a wasm-bindgen pin and a Python package, and this repository has neither.
- **Locally**, `bash check.sh` runs the whole list: formatting and clippy of both crates, the Rust tests (unit, property, no-click, script, real-time, the strip's blocks), the WebAssembly build, the type check (`tsc` on the typed comments), the Node tests, the JSON Schemas, the native renders of the scripts, and Playwright in Chromium and Firefox.
- **Property tests** use seeded random numbers (signal-core's SplitMix64): random messages, random block sizes, random rates, random tones and events.
- **Browsers:** Chromium 159 and Firefox 159 (Playwright 1.65.2). Playwright's WebKit for Windows has no AudioContext, so no WebKit or Safari result exists.

## Open items

- The filter's crossing rule (a crossfade to a second filter instead of a sweep through the middle) is the engine's own. mixing-core's `DjFilter`, used alone as its Rust, WebAssembly and Python users get it, still jumps when its control crosses the middle (a review measured up to 5.4 times the no-click bound). The rule moves into `DjFilter` in mixing maths 0.2, after the key-keeping work there has merged; then the engine only hosts it.
- `src/glide.rs` repeats mixing-core's private `Ramp` and `ramp_frames` (a straight glide over `RAMP_SECONDS`), with a wait added. Mixing maths 0.2, the next wave, will export its ramp; then the glide uses it and keeps only the wait. mixing-core 0.1 is not changed for this.

## Apple Lossless (ALAC)

- **What is read:** an MP4 file (.m4a, .mp4, .mov) whose first sound track is ALAC, mono or stereo, 16, 20, 24 or 32 bits, packets of up to 16 384 sample frames (Apple's ReadMe.txt, line 19: larger packets are not supported; its encoder writes 4096): the moov box before or after the sound, any number of stsc entries, stco or co64, the 'alac' box with or without a version and flags in front of its 24 bytes (and inside a QuickTime 'wave' box). A file cut short gives the whole packets that are there.
- **The reader** (`js/alac.js`) is a port of Apple's ALAC decoder (Apache-2.0, https://github.com/macosforge/alac): the adaptive Golomb decoder, the dynamic predictor, the mid-side unmix and the output code, with C's 32-bit integer arithmetic kept, so the samples are the same bit for bit. It writes into one output buffer and requests no memory per frame. Its file header lists what the port changes.
- **Refused, with a reason in plain words:** sound stored in fragments (fragmented MP4: moof boxes or an mvex box), more than two channels, other bit depths, packets of more than 16 384 samples, missing or damaged settings, a damaged or missing table of where the sound lies, damage in the sound ("the file is damaged 1:23 into its sound"). ALAC in a CAF file is not read. Each Error keeps its name and its fields, also from the worker: RangeError when the memory is not there, TooLongError past `maxSamples`.
- **Length and memory:** `decodeFile(ctx, bytes, { maxSamples })` gives our readers a limit counted as a deck keeps a track (`samplesOf` in `device.js`: frames times channels, at most two, at the file's own rate; a deck holds `engineLimits(...).trackSamples`). A 96 kHz file takes twice the room of a 48 kHz one of the same length, and mono half the room of stereo. A larger Apple Lossless sound is refused by its media header and its packet count, and a larger AIFF by its frame count, before its tables and its output are asked for (in a test, 8 MB of ALAC held 20 hours of silence). The TooLongError carries the sound's `frames`, `rate` and `channels`, so that an app can say why. `mp4Header(blob)` reads only the box headers and the moov box and gives the sound track's length (from its media header), its rate and its channels, so that an app can refuse a long file before it reads it. The tables of where the sound lies hold only the packets the file holds, and box searches stop at the first box they look for. With `{ transfer: true }` the bytes move to the worker instead of being copied (the caller no longer needs them); the worker gets them only once it has started, so that the page can still read them itself when it does not.
- **Speed:** a 5-minute 44.1 kHz 16-bit stereo file (the test track ten times, 14.1 MB) decodes in about 1.0 s on the page in Chromium 159 and about 1.3 to 1.4 s in Firefox 159 on the owner's laptop (Ryzen 7 6800H; every run on 10 Dec 2026). The whole decode would block the page that long, so `decodeFile` runs the reader in a module Worker (where the page has none, or the worker cannot start, on the page): the page then never paused more than about 12 ms. A phone is slower; no phone was measured.
- **ffmpeg 8.0.1 differs from Apple's decoder** in three things our test writer can make, so the files ffmpeg checks leave them out and a Node test checks them against their source alone: fill and data stream elements, and verbatim 32-bit stereo frames (ffmpeg: "not yet implemented"), and a predictor mode other than 0 or 15 (Apple's decoder runs the first-order pass for every mode but 0; ffmpeg's gave other samples for mode 1).

## Not tested

- **No phone has run this engine**, neither the owner's Android phone nor an iPhone. The phone results in the DJ build plan (section 17) came from the M0 trial pages; there is no iPhone to test on. The Apple Lossless reader's speed on a phone is not measured.
- No file from Apple's own ALAC encoder (iTunes, Music, `afconvert`): the ALAC test files came from ffmpeg 8.0.1 and our own test writer.
- Real Safari (Mac or iPhone), and with it the "playback" session and the "interrupted" state, which only Safari has; Bluetooth outputs, long runs, background tabs.
- Listening by ear: every browser run was muted.
- Real GitHub Pages hosting.

## Limits

- A deck reads silence past either end of its track and keeps counting; the page stops it.
- A deck's speed (its rate times the track's sample rate over the engine's) is held within ±16, and a track's sample rate must be within 4 times the engine's.
- Every input sums at most two blocks (`in_a` and `in_b`); a gain with both inputs is a two-way mixer.
- A deck's output can differ in the last bit between two ways of cutting the stream into blocks (`webaudio:BLOCK-SIZE`).

## Cite

If you use this work, please cite it. GitHub's **Cite this repository** button gives APA and BibTeX from [CITATION.cff](CITATION.cff).

## Licence

Code: Apache-2.0 ([LICENSE](LICENSE)). Copyright notices are in [NOTICE](NOTICE).
