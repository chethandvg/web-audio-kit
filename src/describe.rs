// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The engine's table as the files the page uses: a JavaScript module and the
//! JSON Schemas of a message and a script. They are generated from
//! [`Control`] and [`Kind`] (`cargo run --example describe -- --write`) and a
//! test fails when a checked-in copy is stale, so the page and the engine
//! always agree.

use crate::{
    BLOCK, Control, DRUM_ROWS, KIT, Kind, LOOP_BARS, LOOP_LAYERS, Limits, MAX_BLOCK_ID, NOTES,
    OUTPUTS, PAD_SOUNDS, READING_STRIDE, SEG_SAMPLES, WAVES,
};

/// Where the generated files live, relative to the repository root.
pub const FILES: [&str; 3] = [
    "bindings/wasm/js/table.js",
    "bindings/wasm/schema/message.schema.json",
    "bindings/wasm/schema/script.schema.json",
];

/// The three generated files, in the order of [`FILES`].
pub fn files() -> [String; 3] {
    [js_table(), message_schema(), script_schema()]
}

fn quoted(names: impl Iterator<Item = &'static str>) -> String {
    names
        .map(|n| format!("\"{n}\""))
        .collect::<Vec<_>>()
        .join(", ")
}

const LIMIT_KEYS: [(&str, &str); 15] = [
    ("decks", "decks"),
    ("tones", "tones"),
    ("gains", "gains"),
    ("splits", "splits"),
    ("crossfaders", "crossfaders"),
    ("limiters", "limiters"),
    ("filters", "DJ filters"),
    ("pads", "sets of sampler pads"),
    ("drums", "drum machines"),
    ("synths", "synths"),
    ("fx", "effects units"),
    ("loopers", "loopers"),
    ("trackSamples", "the most 16-bit samples one deck may hold"),
    (
        "soundSamples",
        "the most 16-bit samples one sound of the pads or the drum machine may hold",
    ),
    (
        "loopSamples",
        "the most 32-bit samples one layer of a looper may hold (its room is reserved when it is added)",
    ),
];

fn limit_values(l: &Limits) -> [usize; 15] {
    [
        l.decks,
        l.tones,
        l.gains,
        l.splits,
        l.crossfaders,
        l.limiters,
        l.filters,
        l.pads,
        l.drums,
        l.synths,
        l.fx,
        l.loopers,
        l.track_samples,
        l.sound_samples,
        l.loop_samples,
    ]
}

/// The JavaScript module `bindings/wasm/js/table.js`.
pub fn js_table() -> String {
    let kinds: Vec<String> = Kind::ALL
        .iter()
        .map(|k| {
            format!(
                "  {}: Object.freeze({{ id: {}, source: {}, offIsDry: {}, sums: {}, doc: \"{}\" }}),",
                k.name(),
                k.id(),
                k.is_source(),
                k.off_is_dry(),
                k.sums_inputs(),
                k.doc()
            )
        })
        .collect();
    let controls: Vec<String> = Control::ALL
        .iter()
        .map(|c| {
            let s = c.spec();
            format!(
                "  {}: Object.freeze({{ id: {}, min: {}, max: {}, default: {}, whole: {}, kinds: Object.freeze([{}]), doc: \"{}\" }}),",
                s.name,
                c.id(),
                s.min,
                s.max,
                s.default,
                s.whole,
                quoted(s.kinds.iter().map(|k| k.name())),
                s.doc
            )
        })
        .collect();
    let limits: Vec<String> = LIMIT_KEYS
        .iter()
        .zip(limit_values(&Limits::DEFAULT))
        .map(|((k, _), v)| format!("{k}: {v}"))
        .collect();
    let limit_keys = quoted(LIMIT_KEYS.iter().map(|(k, _)| *k));
    let numbers = |v: &[f64]| v.iter().map(f64::to_string).collect::<Vec<_>>().join(", ");
    let fx = format!(
        "times: Object.freeze([{}]), echoFeedback: {}, flangerFeedback: {}, flangerSeconds: Object.freeze([{}]), reverbTailPerBeat: {}, flangerSweepPerBeat: {}",
        numbers(&mixing_core::FX_TIMES),
        mixing_core::ECHO_FEEDBACK,
        mixing_core::FLANGER_FEEDBACK,
        numbers(&[
            mixing_core::FLANGER_MIN_SECONDS,
            mixing_core::FLANGER_MAX_SECONDS
        ]),
        mixing_core::REVERB_TAIL_PER_BEAT,
        mixing_core::FLANGER_SWEEP_PER_BEAT,
    );
    format!(
        "// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
// Generated from src/table.rs by `cargo run --example describe -- --write`. Do not edit.

/**
 * @typedef {{object}} KindSpec
 * @property {{number}} id The number the engine uses.
 * @property {{boolean}} source A source makes sound and has no inputs.
 * @property {{boolean}} offIsDry Switched off, the block passes its dry input (otherwise it is silent).
 * @property {{boolean}} sums The block hears the sum of its two inputs (all kinds with inputs but the crossfader).
 * @property {{string}} doc One line about the kind.
 */

/**
 * @typedef {{object}} ControlSpec
 * @property {{number}} id The number in a message.
 * @property {{number}} min The smallest value accepted.
 * @property {{number}} max The largest value accepted.
 * @property {{number}} default The value a block starts with when it is added.
 * @property {{boolean}} whole Only whole numbers are accepted.
 * @property {{readonly string[]}} kinds The kinds of block that have this control.
 * @property {{string}} doc One line about the control.
 */

/** The kinds of block, by name. Blocks are laid out in this order after block 0. @type {{Readonly<Record<string, KindSpec>>}} */
export const KINDS = Object.freeze({{
{}
}});

/** The controls, by name. @type {{Readonly<Record<string, ControlSpec>>}} */
export const CONTROLS = Object.freeze({{
{}
}});

/** Frames per render quantum. */
export const BLOCK = {BLOCK};
/** The most blocks one engine holds. */
export const MAX_BLOCKS = {};
/** 16-bit samples in one loading chunk: one 64 KB piece of track memory. */
export const CHUNK_SAMPLES = {SEG_SAMPLES};
/** Numbers per block in a reading: the low, mid and high level, the play position (decks; for an effects unit where the flanger's comb is, 0 to 1; for a looper the first frame of the turn it is in, or of the take that waits for its bar or turn, -1 with no loop), the peak (the largest absolute sample), the RMS level of the whole output, the RMS level of its left and of its right channel, then its state (a looper's layers: how many it keeps, a take waiting or recording among them, negative while the newest is that take, a layer gliding out not counted; 0 for other kinds). */
export const READING_STRIDE = {READING_STRIDE};
/** Channels of the engine's output: 1 and 2 the main output (the master in stereo, or in Split the master in mono and the headphones in mono), 3 and 4 the headphones in stereo. */
export const OUTPUTS = {OUTPUTS};
/** The glide time of every switch and control, in seconds (mixing-core's RAMP_SECONDS). */
export const GLIDE_SECONDS = {};
/** The engine's limits for a script that gives none (scripts and tests). A page takes its limits from the device settings table (device.js), never from here. @type {{Readonly<Record<string, number>>}} */
export const DEFAULT_LIMITS = Object.freeze({{ {} }});
/** The limits' names in the order `eng_init` takes them after the sample rate: the blocks of each kind, in the kinds' order after the output, then the samples a deck, a sound and a looper's layer may hold. */
export const LIMIT_KEYS = Object.freeze([{limit_keys}]);
/** The limits as `eng_init` takes them after the sample rate, a limit left out being 0: `x.eng_init(sampleRate, ...limitArgs(limits))`. @param {{Readonly<Record<string, number>>}} limits @returns {{number[]}} */
export const limitArgs = (limits) => LIMIT_KEYS.map((key) => limits[key] ?? 0);
/** The built-in sounds of the pads and the drum machine (`eng_kit`), by number; the drum machine's rows play the first {DRUM_ROWS}. */
export const KIT = Object.freeze([{}]);
/** Sounds of one set of pads (the `hit` control's values). */
export const PAD_SOUNDS = {PAD_SOUNDS};
/** Rows of the drum machine. */
export const DRUM_ROWS = {DRUM_ROWS};
/** The synth's waves, in the order of its `wave` control. */
export const WAVES = Object.freeze([{}]);
/** Notes the synth sounds at once. */
export const NOTES = {NOTES};
/** The looper's layers (its first take and up to three overdubs), and the lengths it records, in bars of four beats (its `record` control's values). */
export const LOOP_LAYERS = {LOOP_LAYERS};
export const LOOP_BARS = Object.freeze([{}]);
/** The effects unit's constants (mixing-core's FX_TIMES, ECHO_FEEDBACK, FLANGER_FEEDBACK, FLANGER_MIN_SECONDS and FLANGER_MAX_SECONDS, REVERB_TAIL_PER_BEAT, FLANGER_SWEEP_PER_BEAT): the times a DJ picks from, in beats; the echo's and the flanger's feedback at full amount; the flanger's shortest and longest delay, in seconds; and the reverb's tail and the flanger's sweep, in beats per beat of the time. A page draws an effect from these. */
export const FX = Object.freeze({{ {fx} }});
",
        kinds.join("\n"),
        controls.join("\n"),
        MAX_BLOCK_ID + 1.0,
        mixing_core::RAMP_SECONDS,
        limits.join(", "),
        quoted(KIT.into_iter()),
        quoted(WAVES.into_iter()),
        LOOP_BARS.map(|b| b.to_string()).join(", ")
    )
}

/// The JSON Schema of one message, `bindings/wasm/schema/message.schema.json`.
pub fn message_schema() -> String {
    let rules: Vec<String> = Control::ALL
        .iter()
        .map(|c| {
            let s = c.spec();
            let kind = if s.whole { "integer" } else { "number" };
            format!(
                "    {{ \"if\": {{ \"properties\": {{ \"control\": {{ \"const\": \"{}\" }} }} }}, \"then\": {{ \"properties\": {{ \"value\": {{ \"type\": \"{kind}\", \"minimum\": {}, \"maximum\": {} }} }} }} }}",
                s.name, s.min, s.max
            )
        })
        .collect();
    let docs: Vec<String> = Control::ALL
        .iter()
        .map(|c| format!("{}: {}", c.spec().name, c.spec().doc))
        .collect();
    format!(
        "{{
  \"$schema\": \"https://json-schema.org/draft/2020-12/schema\",
  \"$id\": \"https://github.com/chethandvg/web-audio-kit/schema/message.schema.json\",
  \"title\": \"Web Audio kit message\",
  \"description\": \"Set this control of this block to this value, at this frame. Generated from src/table.rs.\",
  \"type\": \"object\",
  \"required\": [\"block\", \"control\", \"value\"],
  \"additionalProperties\": false,
  \"properties\": {{
    \"frame\": {{ \"type\": \"integer\", \"minimum\": 0, \"description\": \"The engine frame it lands on (frames since the engine started). Left out: the start of the next block. A frame that has passed also means the start of the next block. A host may send a batch with frames counted from the frame it arrives at.\" }},
    \"block\": {{ \"type\": \"integer\", \"minimum\": 0, \"maximum\": {}, \"description\": \"The block: 0 is the output, then the decks, tones, gains, splits, crossfaders, limiters, filters, pads, drum machines, synths, effects units and loopers, as many of each as the limits hold.\" }},
    \"control\": {{ \"enum\": [{}], \"description\": {} }},
    \"value\": {{ \"type\": \"number\" }}
  }},
  \"allOf\": [
{}
  ]
}}
",
        MAX_BLOCK_ID,
        quoted(Control::ALL.iter().map(|c| c.spec().name)),
        json_string(&docs.join(" | ")),
        rules.join(",\n")
    )
}

/// The JSON Schema of a script, `bindings/wasm/schema/script.schema.json`.
pub fn script_schema() -> String {
    let limits: Vec<String> = LIMIT_KEYS
        .iter()
        .map(|(k, doc)| {
            format!("        \"{k}\": {{ \"type\": \"integer\", \"minimum\": 0, \"description\": \"{doc}\" }}")
        })
        .collect();
    format!(
        "{{
  \"$schema\": \"https://json-schema.org/draft/2020-12/schema\",
  \"$id\": \"https://github.com/chethandvg/web-audio-kit/schema/script.schema.json\",
  \"title\": \"Web Audio kit script\",
  \"description\": \"A setup plus a list of messages, rendered the same way natively and in the browser and compared. Generated from src/describe.rs.\",
  \"type\": \"object\",
  \"required\": [\"sampleRate\", \"frames\", \"messages\"],
  \"additionalProperties\": false,
  \"properties\": {{
    \"$schema\": {{ \"type\": \"string\" }},
    \"description\": {{ \"type\": \"string\" }},
    \"sampleRate\": {{ \"type\": \"integer\", \"minimum\": 8000, \"maximum\": 384000 }},
    \"frames\": {{ \"type\": \"integer\", \"minimum\": 1, \"description\": \"Frames to render.\" }},
    \"channels\": {{ \"enum\": [2, {OUTPUTS}], \"description\": \"Channels of the output rendered and compared: 2, the main output (left out, 2), or {OUTPUTS}, the headphones' too.\" }},
    \"limits\": {{
      \"type\": \"object\",
      \"description\": \"How many blocks of each kind; left out, the engine's defaults. At most {} blocks in all.\",
      \"additionalProperties\": false,
      \"properties\": {{
{}
      }}
    }},
    \"tracks\": {{
      \"type\": \"array\",
      \"description\": \"Tracks loaded into decks before the first block.\",
      \"items\": {{
        \"type\": \"object\",
        \"required\": [\"block\", \"material\", \"seconds\", \"sampleRate\"],
        \"additionalProperties\": false,
        \"properties\": {{
          \"block\": {{ \"type\": \"integer\", \"minimum\": 1, \"maximum\": {} }},
          \"material\": {{ \"const\": \"test\", \"description\": \"The built-in test material (stereo kick, chord and hat), made by the engine itself on both sides.\" }},
          \"seconds\": {{ \"type\": \"number\", \"exclusiveMinimum\": 0, \"maximum\": 600 }},
          \"sampleRate\": {{ \"type\": \"integer\", \"minimum\": 8000, \"maximum\": 384000 }}
        }}
      }}
    }},
    \"sounds\": {{
      \"type\": \"array\",
      \"description\": \"Built-in sounds loaded into sounds of pads or drum machines before the first block.\",
      \"items\": {{
        \"type\": \"object\",
        \"required\": [\"block\", \"sound\", \"kit\"],
        \"additionalProperties\": false,
        \"properties\": {{
          \"block\": {{ \"type\": \"integer\", \"minimum\": 1, \"maximum\": {} }},
          \"sound\": {{ \"type\": \"integer\", \"minimum\": 0, \"maximum\": {} }},
          \"kit\": {{ \"type\": \"integer\", \"minimum\": 0, \"maximum\": {}, \"description\": \"The number of a built-in sound (KIT), made by the engine itself on both sides at the script's sample rate.\" }}
        }}
      }}
    }},
    \"rooms\": {{
      \"type\": \"array\",
      \"description\": \"Room made in loopers before the first block: each of the looper's layers holds `frames` frames.\",
      \"items\": {{
        \"type\": \"object\",
        \"required\": [\"block\", \"frames\"],
        \"additionalProperties\": false,
        \"properties\": {{
          \"block\": {{ \"type\": \"integer\", \"minimum\": 1, \"maximum\": {} }},
          \"frames\": {{ \"type\": \"integer\", \"minimum\": 1 }}
        }}
      }}
    }},
    \"messages\": {{ \"type\": \"array\", \"maxItems\": {}, \"items\": {{ \"$ref\": \"message.schema.json\" }} }}
  }}
}}
",
        MAX_BLOCK_ID + 1.0,
        limits.join(",\n"),
        MAX_BLOCK_ID,
        MAX_BLOCK_ID,
        PAD_SOUNDS - 1,
        KIT.len() - 1,
        MAX_BLOCK_ID,
        crate::EVENT_CAP
    )
}

/// `s` as a JSON string (the table's text has no control characters).
fn json_string(s: &str) -> String {
    format!("\"{}\"", s.replace('\\', "\\\\").replace('"', "\\\""))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// The limits come in the order `eng_init` takes them (and `limitArgs` gives them): the blocks of
    /// each kind in the kinds' order after the output, then the three numbers of samples.
    #[test]
    fn the_limits_follow_the_kinds() {
        let l = Limits {
            decks: 1,
            tones: 2,
            gains: 3,
            splits: 4,
            crossfaders: 5,
            limiters: 6,
            filters: 7,
            pads: 8,
            drums: 9,
            synths: 10,
            fx: 11,
            loopers: 12,
            track_samples: 13,
            sound_samples: 14,
            loop_samples: 15,
        };
        let counts: Vec<usize> = Kind::ALL[1..].iter().map(|&k| l.count(k)).collect();
        assert_eq!(
            limit_values(&l).to_vec(),
            [counts, vec![13, 14, 15]].concat()
        );
    }
}
