// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The tone's sine, the 16-bit conversion the page and the engine share, and
//! deterministic test material.

use std::f64::consts::TAU;

/// `floor(x)` as an integer, from a truncating cast (no maths library call).
#[inline(always)]
pub(crate) fn floor_i(x: f64) -> i64 {
    let i = x as i64;
    if (i as f64) > x { i - 1 } else { i }
}

/// `sin(2π·p)` for a phase `p` in turns, from a fixed polynomial (error below
/// 1e-9). It uses only `+ - * /`, so the native and the WebAssembly build give
/// the same bits.
pub fn sin_turns(p: f64) -> f64 {
    let mut x = if (0.0..1.0).contains(&p) {
        p
    } else {
        p - floor_i(p) as f64
    };
    if x >= 0.5 {
        x -= 1.0;
    }
    if x > 0.25 {
        x = 0.5 - x;
    } else if x < -0.25 {
        x = -0.5 - x;
    }
    let t = x * TAU;
    let t2 = t * t;
    t * (1.0
        + t2 * (-1.0 / 6.0
            + t2 * (1.0 / 120.0
                + t2 * (-1.0 / 5040.0
                    + t2 * (1.0 / 362_880.0 + t2 * (-1.0 / 39_916_800.0 + t2 / 6_227_020_800.0))))))
}

/// A float sample in -1..1 as a 16-bit sample: rounded half away from zero,
/// clamped, NaN gives 0. The page's `quantize` (bindings/wasm/js/host.js) does
/// the same; a test checks every half step.
pub fn quantize(x: f32) -> i16 {
    (x * 32768.0).round().clamp(-32768.0, 32767.0) as i16
}

/// Float samples as 16-bit samples ([`quantize`] each).
pub fn to_pcm(x: &[f32]) -> Vec<i16> {
    x.iter().map(|&v| quantize(v)).collect()
}

/// Test material, interleaved stereo: a kick every half second, a three-note
/// chord and a noise hat every quarter second. Deterministic; peak below 1.
pub fn test_material(sample_rate: f64, frames: usize) -> Vec<f32> {
    let mut out = Vec::with_capacity(frames * 2);
    let mut seed: u32 = 0x1234_5678;
    for i in 0..frames {
        let t = i as f64 / sample_rate;
        let kick_env = (1.0 - (t % 0.5) / 0.25).max(0.0);
        let hat_env = (1.0 - (t % 0.25) / 0.03).max(0.0);
        seed = seed.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
        let noise = (seed >> 8) as f64 / 8_388_608.0 - 1.0;
        let kick = 0.4 * sin_turns(55.0 * t) * kick_env * kick_env;
        let hat = 0.15 * noise * hat_env;
        let chord = |shift: f64| {
            0.1 * (sin_turns(220.0 * t + shift)
                + sin_turns(277.18 * t + shift)
                + sin_turns(329.63 * t + shift))
        };
        out.push((kick + hat + chord(0.0)) as f32);
        out.push((kick + hat + chord(0.25)) as f32);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn the_sine_matches_the_maths_library() {
        for i in 0..=30_000 {
            let p = i as f64 / 10_000.0 - 1.0;
            assert!((sin_turns(p) - (p * TAU).sin()).abs() < 1e-9, "sin at {p}");
        }
    }

    #[test]
    fn every_16_bit_value_survives_the_round_trip() {
        for v in i16::MIN..=i16::MAX {
            assert_eq!(quantize(f32::from(v) / 32768.0), v);
        }
        assert_eq!(
            (quantize(2.0), quantize(-2.0), quantize(f32::NAN)),
            (32767, -32768, 0)
        );
        let m = test_material(48_000.0, 48_000);
        assert!(m.iter().all(|v| v.abs() < 1.0));
    }
}
