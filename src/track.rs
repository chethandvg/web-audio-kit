// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama

//! A deck's track: interleaved 16-bit samples kept in pieces of 64 KB.
//!
//! Memory never comes in one large request on the audio thread: the pieces
//! are set up beforehand ([`Track::reserve`]), or added one per chunk while a
//! track loads, and a new track reuses the pieces of the old one (M0 Trial B).

const SEG_SHIFT: u32 = 15;
/// 16-bit samples in one piece of track memory (64 KB), and the most samples
/// one loading chunk carries. A whole number of frames for 1 or 2 channels.
pub const SEG_SAMPLES: usize = 1 << SEG_SHIFT;
const SEG_MASK: usize = SEG_SAMPLES - 1;
/// The most 16-bit samples one deck may hold: 2^28, about 46 minutes of stereo at 48 kHz.
pub const MAX_TRACK_SAMPLES: usize = 1 << 28;

pub(crate) struct Track {
    segs: Vec<Vec<i16>>,
    /// The most samples this deck may hold (a device setting).
    max: usize,
    /// Samples stored, and samples announced by `start`.
    len: usize,
    want: usize,
    /// 0 when nothing is loaded.
    pub(crate) channels: usize,
    /// Whole frames stored so far.
    pub(crate) frames: usize,
}

impl Track {
    pub(crate) fn new(max_samples: usize) -> Self {
        let max = max_samples.min(MAX_TRACK_SAMPLES);
        Self {
            segs: Vec::with_capacity(max.div_ceil(SEG_SAMPLES)),
            max,
            len: 0,
            want: 0,
            channels: 0,
            frames: 0,
        }
    }

    /// Adds pieces until `samples` samples fit. False when memory runs out
    /// or `samples` is over this deck's limit.
    pub(crate) fn reserve(&mut self, samples: usize) -> bool {
        if samples > self.max {
            return false;
        }
        while self.segs.len() * SEG_SAMPLES < samples {
            let mut seg = Vec::new();
            if seg.try_reserve_exact(SEG_SAMPLES).is_err() {
                return false;
            }
            self.segs.push(seg);
        }
        true
    }

    /// Drops the old track (keeping its pieces) and expects `frames` frames.
    pub(crate) fn start(&mut self, frames: usize, channels: usize) -> bool {
        for seg in &mut self.segs {
            seg.clear();
        }
        (self.len, self.want, self.channels, self.frames) = (0, 0, 0, 0);
        if frames == 0 || !(1..=2).contains(&channels) || frames > self.max / channels {
            return false;
        }
        (self.want, self.channels) = (frames * channels, channels);
        true
    }

    /// Appends interleaved samples; adds a piece only when the stored ones are full.
    pub(crate) fn append(&mut self, pcm: &[i16]) -> bool {
        if self.channels == 0 || pcm.len() > self.want - self.len || pcm.len() % self.channels != 0
        {
            return false;
        }
        let mut rest = pcm;
        let mut ok = true;
        while !rest.is_empty() {
            let k = self.len >> SEG_SHIFT;
            if k == self.segs.len() && !self.reserve(self.len + 1) {
                ok = false;
                break;
            }
            let seg = &mut self.segs[k];
            let take = (SEG_SAMPLES - seg.len()).min(rest.len());
            seg.extend_from_slice(&rest[..take]);
            self.len += take;
            rest = &rest[take..];
        }
        self.frames = self.len / self.channels;
        ok
    }

    /// Copies frames `first ..` into `dst` (interleaved, `dst.len()` a whole
    /// number of frames); frames outside the stored track are silence.
    pub(crate) fn window(&self, first: i64, dst: &mut [i16]) {
        dst.fill(0);
        let ch = self.channels as i64;
        let total = (self.frames * self.channels) as i64;
        let start = first * ch;
        let (from, to) = (start.max(0), (start + dst.len() as i64).min(total));
        let mut s = from;
        while s < to {
            let (k, off) = ((s as usize) >> SEG_SHIFT, (s as usize) & SEG_MASK);
            let n = ((SEG_SAMPLES - off) as i64).min(to - s) as usize;
            let at = (s - start) as usize;
            dst[at..at + n].copy_from_slice(&self.segs[k][off..off + n]);
            s += n as i64;
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn a_window_reads_like_one_array() {
        for ch in [1, 2] {
            let frames = 5 * SEG_SAMPLES / (2 * ch) + 3;
            let pcm: Vec<i16> = (0..frames * ch)
                .map(|i| (i as i64 * 7919 % 65_536 - 32_768) as i16)
                .collect();
            let mut tr = Track::new(MAX_TRACK_SAMPLES);
            assert!(tr.start(frames, ch));
            for part in pcm.chunks(10_002 / ch * ch) {
                assert!(tr.append(part));
            }
            assert_eq!((tr.frames, tr.segs.len()), (frames, 3));
            let border = (SEG_SAMPLES / ch) as i64;
            for first in [
                -7,
                -1,
                0,
                border - 3,
                2 * border - 1,
                frames as i64 - 2,
                frames as i64 + 5,
            ] {
                let mut got = vec![1; 9 * ch];
                tr.window(first, &mut got);
                let want: Vec<i16> = (0..9 * ch as i64)
                    .map(|j| {
                        let s = first * ch as i64 + j;
                        if (0..pcm.len() as i64).contains(&s) {
                            pcm[s as usize]
                        } else {
                            0
                        }
                    })
                    .collect();
                assert_eq!(got, want, "{ch} channels from frame {first}");
            }
            // Too much, or half a frame, is refused; a new track reuses the pieces.
            assert!(!tr.append(&[0; 2]));
            assert!(tr.start(4, ch) && !tr.append(&vec![0; 5 * ch]));
            assert!(ch == 1 || !tr.append(&[0]));
            assert_eq!(tr.segs.len(), 3);
        }
        let mut small = Track::new(100);
        assert!(!small.start(51, 2) && small.start(50, 2) && !small.reserve(101));
    }
}
