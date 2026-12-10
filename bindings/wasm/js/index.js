// SPDX-License-Identifier: Apache-2.0
// SPDX-FileCopyrightText: 2026 Chethan Dandebala Venkatarama
//
// Web Audio kit: the engine host for sound in the browser. Plain JavaScript
// modules with typed comments; no build step.

export * from './table.js';
export * from './host.js';
export * from './rig.js';
export * from './decode.js';
export { isAlac, isMp4, mp4Header, readAlac, readAlacIntegers, soundHeader, soundTrack } from './mp4.js';
export * from './device.js';
