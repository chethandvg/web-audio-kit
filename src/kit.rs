// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! The built-in sounds of the pads and the drum machine: sixteen one-shot
//! sounds made by this code, no recording of anyone's. The noise is
//! signal-core's (`white_noise`, seeded) shaped by its zero-phase box filters
//! (`box_lowpass`, `highpass`); tones are sines from the engine's own
//! polynomial (`sin_turns`); every envelope is a power of a straight line.
//! Only `+ - * /` are used (no `sin` or `exp` of a maths library), so the
//! native and the WebAssembly build make the same samples.

use crate::signal::sin_turns;
use signal_core::{box_lowpass, highpass, white_noise};

/// The names of the built-in sounds, by number. The drum machine's rows play the first four.
pub const KIT: [&str; 16] = [
    "Kick", "Snare", "Hat", "Clap", "Tom", "Rim", "Shaker", "Voice", "Bass", "Stab", "Cowbell",
    "Bell", "Sub", "Zap", "Crash", "Air",
];

/// The loudest sample of every built-in sound.
pub const KIT_PEAK: f64 = 0.8;

/// `(1 - t / len)^power` from 1 at t = 0 to 0 at `len`, and 0 after.
fn fall(t: f64, len: f64, power: u32) -> f64 {
    let x = (1.0 - t / len).max(0.0);
    (0..power).fold(1.0, |acc, _| acc * x)
}

/// A straight rise from 0 to 1 over `len` seconds.
fn rise(t: f64, len: f64) -> f64 {
    (t / len).min(1.0)
}

/// A sine whose frequency follows `hz(t)`, its phase summed sample by sample from 0.
fn sweep(n: usize, sr: f64, hz: impl Fn(f64) -> f64) -> Vec<f64> {
    let mut phase = 0.0;
    (0..n)
        .map(|i| {
            let v = sin_turns(phase);
            phase += hz(i as f64 / sr) / sr;
            phase -= phase.floor();
            v
        })
        .collect()
}

/// Harmonics `1..=count` of `hz` with amplitudes `amp(k)`, leaving out every one at or above the Nyquist limit.
fn partials(n: usize, sr: f64, hz: f64, count: usize, amp: impl Fn(usize) -> f64) -> Vec<f64> {
    let mut out = vec![0.0; n];
    for k in (1..=count).filter(|&k| (k as f64) * hz < sr / 2.0) {
        let a = amp(k);
        for (o, v) in out.iter_mut().zip(sweep(n, sr, |_| k as f64 * hz)) {
            *o += a * v;
        }
    }
    out
}

/// White noise, high-passed at `low` Hz and, if `high` is given, low-passed there.
fn noise(n: usize, sr: u32, seed: u64, low: f64, high: Option<f64>) -> Vec<f64> {
    let x = white_noise(n, seed).unwrap_or_else(|_| vec![0.0; n]);
    let x = highpass(&x, 1, low, sr).unwrap_or(x);
    match high {
        Some(h) => box_lowpass(&x, 1, h, sr, 3).unwrap_or(x),
        None => x,
    }
}

/// Sound `index` of [`KIT`] at `sample_rate`, mono, its peak at [`KIT_PEAK`]; `None` past the last.
pub fn kit_sound(index: usize, sample_rate: u32) -> Option<Vec<f32>> {
    let sr = f64::from(sample_rate);
    let seconds = [
        0.4, 0.25, 0.08, 0.3, 0.4, 0.06, 0.12, 0.8, 0.5, 0.35, 0.25, 1.0, 0.7, 0.15, 1.5, 0.8,
    ];
    let n = (seconds.get(index)? * sr) as usize;
    let t = |i: usize| i as f64 / sr;
    let shape = |x: Vec<f64>, env: &dyn Fn(f64) -> f64| -> Vec<f64> {
        x.iter().enumerate().map(|(i, v)| v * env(t(i))).collect()
    };
    let mix = |parts: &[Vec<f64>]| -> Vec<f64> {
        (0..n).map(|i| parts.iter().map(|p| p[i]).sum()).collect()
    };
    let seed = 0x5EED_0000 + index as u64;
    let x: Vec<f64> = match index {
        // Kick: a sine falling from 158 to 48 Hz, and a short click of noise.
        0 => mix(&[
            shape(sweep(n, sr, |t| 48.0 + 110.0 * fall(t, 0.07, 2)), &|t| {
                fall(t, 0.4, 3)
            }),
            shape(noise(n, sample_rate, seed, 3000.0, None), &|t| {
                0.3 * fall(t, 0.004, 1)
            }),
        ]),
        // Snare: two tones and a band of noise.
        1 => mix(&[
            shape(sweep(n, sr, |_| 185.0), &|t| 0.6 * fall(t, 0.1, 3)),
            shape(sweep(n, sr, |_| 330.0), &|t| 0.3 * fall(t, 0.06, 3)),
            shape(noise(n, sample_rate, seed, 1200.0, Some(8000.0)), &|t| {
                0.8 * fall(t, 0.25, 2)
            }),
        ]),
        // Hat: high noise, short.
        2 => shape(noise(n, sample_rate, seed, 7000.0, None), &|t| {
            fall(t, 0.08, 4)
        }),
        // Clap: a band of noise in three quick bursts and a tail.
        3 => shape(noise(n, sample_rate, seed, 900.0, Some(3000.0)), &|t| {
            let burst = |b: f64| if t >= b { fall(t - b, 0.01, 2) } else { 0.0 };
            burst(0.0)
                + burst(0.011)
                + burst(0.022)
                + if t >= 0.03 {
                    0.7 * fall(t - 0.03, 0.27, 3)
                } else {
                    0.0
                }
        }),
        // Tom: a sine falling from 165 to 105 Hz.
        4 => shape(sweep(n, sr, |t| 105.0 + 60.0 * fall(t, 0.15, 2)), &|t| {
            fall(t, 0.4, 2)
        }),
        // Rim: two short tones and a tick of noise.
        5 => mix(&[
            shape(sweep(n, sr, |_| 1700.0), &|t| 0.6 * fall(t, 0.04, 3)),
            shape(sweep(n, sr, |_| 820.0), &|t| 0.3 * fall(t, 0.05, 3)),
            shape(noise(n, sample_rate, seed, 2000.0, None), &|t| {
                0.4 * fall(t, 0.01, 2)
            }),
        ]),
        // Shaker: high noise that swells for 20 ms, then falls.
        6 => shape(noise(n, sample_rate, seed, 5000.0, None), &|t| {
            rise(t, 0.02) * fall(t, 0.12, 2)
        }),
        // Voice: the harmonics of 196 Hz weighted around 700, 1150 and 2600 Hz, an "ah" from no one.
        7 => shape(
            partials(n, sr, 196.0, 40, |k| {
                let f = 196.0 * k as f64;
                let peak = |c: f64, w: f64| 1.0 / (1.0 + ((f - c) / w) * ((f - c) / w));
                (peak(700.0, 150.0) + 0.6 * peak(1150.0, 180.0) + 0.3 * peak(2600.0, 300.0))
                    / k as f64
            }),
            &|t| rise(t, 0.05) * fall(t, 0.8, 2),
        ),
        // Bass: 55 Hz and its octave.
        8 => shape(
            partials(n, sr, 55.0, 2, |k| if k == 1 { 1.0 } else { 0.3 }),
            &|t| rise(t, 0.003) * fall(t, 0.5, 2),
        ),
        // Stab: an A minor chord of soft saws.
        9 => shape(
            mix(&[220.0, 261.63, 329.63].map(|hz| partials(n, sr, hz, 8, |k| 1.0 / k as f64))),
            &|t| rise(t, 0.002) * fall(t, 0.35, 2),
        ),
        // Cowbell: two square-like tones.
        10 => shape(
            mix(&[545.0, 815.0].map(|hz| {
                partials(
                    n,
                    sr,
                    hz,
                    5,
                    |k| if k % 2 == 1 { 1.0 / k as f64 } else { 0.0 },
                )
            })),
            &|t| fall(t, 0.25, 3),
        ),
        // Bell: four partials that are not harmonics, each dying at its own speed.
        11 => mix(&[
            (1.0, 1.0, 1.0),
            (2.76, 0.6, 0.7),
            (5.4, 0.35, 0.4),
            (8.93, 0.2, 0.25),
        ]
        .map(|(ratio, amp, len)| {
            shape(sweep(n, sr, move |_| 620.0 * ratio), &move |t| {
                amp * fall(t, len, 3)
            })
        })),
        // Sub: a deep sine.
        12 => shape(sweep(n, sr, |_| 41.2), &|t| {
            rise(t, 0.008) * fall(t, 0.7, 2)
        }),
        // Zap: a sine falling fast from 2980 Hz to 180 Hz.
        13 => shape(sweep(n, sr, |t| 180.0 + 2800.0 * fall(t, 0.12, 2)), &|t| {
            fall(t, 0.15, 2)
        }),
        // Crash: bright noise with a long tail.
        14 => shape(noise(n, sample_rate, seed, 3500.0, None), &|t| {
            fall(t, 1.5, 3)
        }),
        // Air: very high noise that swells and fades.
        15 => shape(noise(n, sample_rate, seed, 8000.0, Some(14_000.0)), &|t| {
            rise(t, 0.15) * fall(t, 0.8, 2)
        }),
        _ => return None,
    };
    // Every sound starts from silence over its first millisecond, and ends at silence.
    let lead = (sr * 0.001) as usize as f64;
    let x: Vec<f64> = x
        .iter()
        .enumerate()
        .map(|(i, v)| v * rise(i as f64, lead))
        .collect();
    let peak = x.iter().fold(0.0f64, |m, v| m.max(v.abs()));
    let k = if peak > 0.0 { KIT_PEAK / peak } else { 0.0 };
    Some(x.iter().map(|v| (v * k) as f32).collect())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn every_sound_is_there_and_starts_and_ends_quietly() {
        for (i, name) in KIT.iter().enumerate() {
            let s = kit_sound(i, 48_000).unwrap();
            let peak = s.iter().fold(0.0f32, |m, v| m.max(v.abs()));
            assert!(
                (peak - KIT_PEAK as f32).abs() < 1e-6,
                "{name} peaks at {peak}"
            );
            assert_eq!(s[0], 0.0, "{name} starts from silence");
            assert!(
                s[s.len() - 1].abs() < 0.01,
                "{name} ends at {}",
                s[s.len() - 1]
            );
        }
        assert!(kit_sound(16, 48_000).is_none());
        assert_eq!(kit_sound(3, 44_100), kit_sound(3, 44_100));
    }
}
