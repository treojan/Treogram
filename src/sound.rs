//! Treogram's alert sounds. Almost all are synthesized here (sine bells, marimba, plucked
//! string…); "Bell" is a CC0 recording bundled in ui/sounds (see CREDITS.txt). Each is written
//! once to %LOCALAPPDATA%\Treogram\sounds, then played with PlaySound.

use std::path::PathBuf;
#[cfg(windows)]
use windows::Win32::Media::Audio::{PlaySoundW, SND_ASYNC, SND_FILENAME, SND_LOOP, SND_NODEFAULT};
#[cfg(windows)]
use windows::core::{HSTRING, PCWSTR};

/// Bump when the synthesis changes so old files are regenerated.
const VERSION: &str = "s3";
const RATE: u32 = 44_100;

/// (id, label shown in Preferences)
pub const MESSAGE_SOUNDS: &[(&str, &str)] = &[
    ("bell", "Bell"),
    ("soft", "Soft"),
    ("warm", "Warm"),
    ("pop", "Pop"),
    ("chime", "Chime"),
    ("bubble", "Bubble"),
    ("marimba", "Marimba"),
    ("glass", "Glass"),
    ("pluck", "Pluck"),
    ("none", "No sound"),
];

pub const CALL_SOUNDS: &[(&str, &str)] = &[
    ("ring-soft", "Soft ring"),
    ("ring-marimba", "Marimba ring"),
    ("ring-pulse", "Pulse"),
    ("ring-dream", "Dream"),
    ("none", "No sound"),
];

pub const DEFAULT_MESSAGE: &str = "soft";
pub const DEFAULT_PRIORITY: &str = "warm";
pub const DEFAULT_CALL: &str = "ring-soft";

pub fn is_message_sound(id: &str) -> bool {
    MESSAGE_SOUNDS.iter().any(|(f, _)| *f == id)
}

pub fn is_call_sound(id: &str) -> bool {
    CALL_SOUNDS.iter().any(|(f, _)| *f == id)
}

fn file_for(id: &str) -> PathBuf {
    crate::config::data_dir().join("sounds").join(format!("{VERSION}-{id}.wav"))
}

/// Where an imported sound lives (WAV, converted by the Settings page at import time).
pub fn custom_path(id: &str) -> PathBuf {
    crate::config::data_dir().join("sounds").join("custom").join(format!("{id}.wav"))
}

/// Store an imported sound. Only accepts a real 16-bit PCM WAV of sane size, so nothing else
/// can be smuggled onto disk through this path.
pub fn save_custom(id: &str, wav: &[u8]) -> Result<(), String> {
    if !crate::config::valid_id(id) || !id.starts_with("custom-") {
        return Err("bad sound id".into());
    }
    if wav.len() < 44 || wav.len() > 6 * 1024 * 1024 {
        return Err("The sound must be under 20 seconds.".into());
    }
    let le16 = |o: usize| u16::from_le_bytes([wav[o], wav[o + 1]]);
    if &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" || &wav[12..16] != b"fmt " || le16(20) != 1 || le16(34) != 16 {
        return Err("That file isn't a sound Treogram can play.".into());
    }
    let path = custom_path(id);
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir).map_err(|e| e.to_string())?;
    }
    std::fs::write(&path, wav).map_err(|e| e.to_string())
}

pub fn delete_custom(id: &str) {
    if crate::config::valid_id(id) && id.starts_with("custom-") {
        let _ = std::fs::remove_file(custom_path(id));
    }
}

/// Play a sound by id. `looped` keeps it going until `stop()` (used for ringing).
#[cfg(windows)]
pub fn play(id: &str, looped: bool) {
    if id == "none" {
        return;
    }
    if id.starts_with("custom-") && crate::config::valid_id(id) {
        let path = custom_path(id);
        if path.exists() {
            play_file(&path, looped);
        }
        return;
    }
    if !(is_message_sound(id) || is_call_sound(id)) {
        return;
    }
    let path = file_for(id);
    if !path.exists() {
        let written = if id == "bell" {
            write_bundled(&path, BELL_WAV, 0.32)
        } else {
            let Some(samples) = synth(id) else { return };
            write_wav(&path, &samples)
        };
        if written.is_err() {
            return;
        }
    }
    play_file(&path, looped);
}

#[cfg(windows)]
fn play_file(path: &std::path::Path, looped: bool) {
    let path = HSTRING::from(path.as_os_str());
    let mut flags = SND_FILENAME | SND_ASYNC | SND_NODEFAULT;
    if looped {
        flags |= SND_LOOP;
    }
    unsafe {
        let _ = PlaySoundW(&path, None, flags);
    }
}

#[cfg(windows)]
pub fn stop() {
    unsafe {
        let _ = PlaySoundW(PCWSTR::null(), None, SND_ASYNC);
    }
}

// ───────────────────────────── synthesis ─────────────────────────────

fn buf(seconds: f32) -> Vec<f32> {
    vec![0.0; (seconds * RATE as f32) as usize]
}

/// A struck/bell-like note: sum of partials (frequency multiple, level), each decaying
/// exponentially (higher partials die faster), with a soft attack.
fn note(out: &mut [f32], start: f32, freq: f32, partials: &[(f32, f32)], tau: f32, level: f32) {
    note_a(out, start, freq, partials, tau, level, 0.004);
}

/// Like `note`, with a chosen attack time (longer = softer, rounder onset).
fn note_a(out: &mut [f32], start: f32, freq: f32, partials: &[(f32, f32)], tau: f32, level: f32, attack: f32) {
    let s0 = (start * RATE as f32) as usize;
    for (i, sample) in out.iter_mut().enumerate().skip(s0) {
        let t = (i - s0) as f32 / RATE as f32;
        if t > tau * 7.0 {
            break;
        }
        // Smooth (sine-shaped) fade-in rather than a linear ramp.
        let env_a = if t >= attack { 1.0 } else { (std::f32::consts::FRAC_PI_2 * t / attack).sin() };
        let mut v = 0.0;
        for &(mult, amp) in partials {
            let decay = (-t / (tau / mult.sqrt())).exp();
            v += amp * decay * (std::f32::consts::TAU * freq * mult * t).sin();
        }
        *sample += level * env_a * v;
    }
}

/// A pitch sweep (for pops and bubbles): frequency glides from f0 to f1.
fn sweep(out: &mut [f32], start: f32, f0: f32, f1: f32, glide: f32, tau: f32, level: f32) {
    let s0 = (start * RATE as f32) as usize;
    let mut phase = 0.0f32;
    for (i, sample) in out.iter_mut().enumerate().skip(s0) {
        let t = (i - s0) as f32 / RATE as f32;
        if t > tau * 7.0 {
            break;
        }
        let k = (t / glide).min(1.0);
        let f = f0 + (f1 - f0) * (1.0 - (1.0 - k).powi(2));
        phase += std::f32::consts::TAU * f / RATE as f32;
        let env = (t / 0.003).min(1.0) * (-t / tau).exp();
        *sample += level * env * (phase.sin() + 0.18 * (2.0 * phase).sin());
    }
}

/// Karplus–Strong plucked string.
fn pluck(out: &mut [f32], start: f32, freq: f32, level: f32, seed: u32) {
    let s0 = (start * RATE as f32) as usize;
    let n = (RATE as f32 / freq) as usize;
    let mut state = seed;
    let mut line: Vec<f32> = (0..n)
        .map(|_| {
            state = state.wrapping_mul(1_664_525).wrapping_add(1_013_904_223);
            (state >> 9) as f32 / (1u32 << 23) as f32 * 2.0 - 1.0
        })
        .collect();
    let mut idx = 0;
    for sample in out.iter_mut().skip(s0) {
        let next = (idx + 1) % n;
        let v = line[idx];
        line[idx] = 0.996 * 0.5 * (line[idx] + line[next]);
        *sample += level * v;
        idx = next;
    }
}

fn finish(mut v: Vec<f32>, peak: f32) -> Vec<f32> {
    let max = v.iter().fold(0.0f32, |m, x| m.max(x.abs()));
    if max > 0.0 {
        let g = peak / max;
        v.iter_mut().for_each(|x| *x *= g);
    }
    // Short fade-in/out so nothing clicks (also keeps loops seamless).
    let fade = (RATE as f32 * 0.01) as usize;
    let len = v.len();
    for i in 0..fade.min(len) {
        let g = i as f32 / fade as f32;
        v[i] *= g;
        v[len - 1 - i] *= g;
    }
    v
}

const BELL: &[(f32, f32)] = &[(1.0, 1.0), (2.0, 0.12), (3.0, 0.02)];
/// Almost a pure tone: warm, no bright overtones.
const SOFT: &[(f32, f32)] = &[(1.0, 1.0), (2.0, 0.05)];
const MARIMBA: &[(f32, f32)] = &[(1.0, 1.0), (3.93, 0.32), (9.2, 0.06)];
const GLASS: &[(f32, f32)] = &[(1.0, 1.0), (2.76, 0.35), (5.4, 0.12)];

fn synth(id: &str) -> Option<Vec<f32>> {
    Some(match id {
        // ── texts ──
        // A low, rounded two-note "bloop" (the calm launcher-style message sound).
        "soft" => {
            let mut b = buf(1.0);
            note_a(&mut b, 0.0, 587.33, SOFT, 0.16, 0.9, 0.012);
            note_a(&mut b, 0.085, 880.0, SOFT, 0.22, 0.75, 0.012);
            finish(b, 0.26)
        }
        // Three gentle rising notes, a little warmer, for hearted people.
        "warm" => {
            let mut b = buf(1.3);
            note_a(&mut b, 0.0, 392.0, SOFT, 0.2, 0.8, 0.015);
            note_a(&mut b, 0.09, 523.25, SOFT, 0.22, 0.8, 0.015);
            note_a(&mut b, 0.18, 659.25, SOFT, 0.3, 0.75, 0.015);
            finish(b, 0.26)
        }
        "pop" => {
            let mut b = buf(0.35);
            sweep(&mut b, 0.0, 700.0, 340.0, 0.06, 0.05, 1.0);
            sweep(&mut b, 0.075, 900.0, 520.0, 0.05, 0.045, 0.55);
            finish(b, 0.3)
        }
        "chime" => {
            let mut b = buf(1.4);
            note_a(&mut b, 0.0, 659.25, BELL, 0.32, 1.0, 0.01);
            note_a(&mut b, 0.12, 987.77, BELL, 0.38, 0.8, 0.01);
            finish(b, 0.26)
        }
        "bubble" => {
            let mut b = buf(0.45);
            sweep(&mut b, 0.0, 300.0, 800.0, 0.08, 0.06, 1.0);
            sweep(&mut b, 0.11, 420.0, 1000.0, 0.07, 0.05, 0.7);
            finish(b, 0.3)
        }
        "marimba" => {
            let mut b = buf(1.1);
            note(&mut b, 0.0, 523.25, MARIMBA, 0.22, 1.0);
            note(&mut b, 0.11, 783.99, MARIMBA, 0.25, 0.9);
            finish(b, 0.3)
        }
        "glass" => {
            let mut b = buf(1.8);
            note_a(&mut b, 0.0, 880.0, GLASS, 0.5, 1.0, 0.01);
            note_a(&mut b, 0.0, 882.0, GLASS, 0.5, 0.5, 0.01); // slight detune = shimmer
            note_a(&mut b, 0.08, 1318.5, GLASS, 0.45, 0.5, 0.01);
            finish(b, 0.24)
        }
        "pluck" => {
            let mut b = buf(1.0);
            pluck(&mut b, 0.0, 440.0, 1.0, 7);
            pluck(&mut b, 0.1, 659.25, 0.8, 11);
            finish(b, 0.28)
        }
        // ── ringtones (one loop of the pattern, ending in silence) ──
        "ring-soft" => {
            let mut b = buf(2.6);
            for (i, f) in [523.25, 659.25, 783.99, 659.25, 523.25, 659.25, 783.99, 1046.5].iter().enumerate() {
                note_a(&mut b, i as f32 * 0.14, *f, SOFT, 0.22, 0.9, 0.012);
            }
            finish(b, 0.3)
        }
        "ring-marimba" => {
            let mut b = buf(2.6);
            for (i, f) in [392.0, 523.25, 659.25, 523.25, 392.0, 659.25, 587.33, 523.25].iter().enumerate() {
                note(&mut b, i as f32 * 0.15, *f, MARIMBA, 0.24, 1.0);
            }
            finish(b, 0.32)
        }
        "ring-pulse" => {
            let mut b = buf(2.6);
            for start in [0.0f32, 0.45] {
                // gentle two-tone pulse with a smooth envelope
                let s0 = (start * RATE as f32) as usize;
                let len = (0.32 * RATE as f32) as usize;
                for i in 0..len {
                    let t = i as f32 / RATE as f32;
                    let env = (std::f32::consts::PI * t / 0.32).sin().powf(0.6);
                    let v = (std::f32::consts::TAU * 523.25 * t).sin() + 0.6 * (std::f32::consts::TAU * 659.25 * t).sin();
                    b[s0 + i] += env * v;
                }
            }
            finish(b, 0.26)
        }
        "ring-dream" => {
            let mut b = buf(3.0);
            for (i, f) in [440.0, 554.37, 659.25, 880.0, 659.25, 554.37].iter().enumerate() {
                note_a(&mut b, i as f32 * 0.22, *f, GLASS, 0.45, 0.9, 0.015);
            }
            finish(b, 0.26)
        }
        _ => return None,
    })
}

/// "Pleasing Bell Sound Effect" by Spring Spring, CC0 (opengameart.org).
const BELL_WAV: &[u8] = include_bytes!("../ui/sounds/pleasing-bell.wav");

/// Write a bundled 16-bit PCM WAV, scaled so its loudest point is `peak` (0..1),
/// so it sits at the same gentle volume as the synthesized sounds.
fn write_bundled(path: &std::path::Path, wav: &[u8], peak: f32) -> std::io::Result<()> {
    let bad = || std::io::Error::new(std::io::ErrorKind::InvalidData, "unsupported wav");
    if wav.len() < 12 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return Err(bad());
    }
    let mut out = wav.to_vec();
    let (mut pos, mut pcm16, mut data) = (12usize, false, None);
    while pos + 8 <= wav.len() {
        let id = &wav[pos..pos + 4];
        let size = u32::from_le_bytes(wav[pos + 4..pos + 8].try_into().unwrap()) as usize;
        let body = pos + 8;
        if id == b"fmt " && body + 16 <= wav.len() {
            let tag = u16::from_le_bytes([wav[body], wav[body + 1]]);
            let bits = u16::from_le_bytes([wav[body + 14], wav[body + 15]]);
            pcm16 = tag == 1 && bits == 16;
        } else if id == b"data" {
            data = Some((body, size.min(wav.len() - body)));
        }
        pos = body + size + (size & 1);
    }
    let (start, len) = data.ok_or_else(bad)?;
    if !pcm16 {
        return Err(bad());
    }
    let samples = &mut out[start..start + len - len % 2];
    let loudest = samples
        .chunks_exact(2)
        .map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs())
        .max()
        .unwrap_or(0);
    if loudest > 0 {
        let gain = (peak * 32767.0) / loudest as f32;
        for c in samples.chunks_exact_mut(2) {
            let v = (i16::from_le_bytes([c[0], c[1]]) as f32 * gain).round().clamp(-32768.0, 32767.0) as i16;
            c.copy_from_slice(&v.to_le_bytes());
        }
    }
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, out)?;
    std::fs::rename(tmp, path)
}

fn write_wav(path: &std::path::Path, samples: &[f32]) -> std::io::Result<()> {
    if let Some(dir) = path.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let data_len = (samples.len() * 2) as u32;
    let mut out = Vec::with_capacity(44 + data_len as usize);
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&(36 + data_len).to_le_bytes());
    out.extend_from_slice(b"WAVEfmt ");
    out.extend_from_slice(&16u32.to_le_bytes()); // fmt chunk size
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&1u16.to_le_bytes()); // mono
    out.extend_from_slice(&RATE.to_le_bytes());
    out.extend_from_slice(&(RATE * 2).to_le_bytes()); // byte rate
    out.extend_from_slice(&2u16.to_le_bytes()); // block align
    out.extend_from_slice(&16u16.to_le_bytes()); // bits per sample
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_len.to_le_bytes());
    for s in samples {
        out.extend_from_slice(&((s.clamp(-1.0, 1.0) * 32767.0) as i16).to_le_bytes());
    }
    let tmp = path.with_extension("tmp");
    std::fs::write(&tmp, out)?;
    std::fs::rename(tmp, path)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn bundled_bell_is_volume_matched() {
        let path = std::env::temp_dir().join("treogram-test-bell.wav");
        write_bundled(&path, BELL_WAV, 0.32).expect("bell converts");
        let out = std::fs::read(&path).unwrap();
        assert_eq!(out.len(), BELL_WAV.len(), "same layout, only volume changes");
        assert_eq!(&out[0..4], b"RIFF");
        // pleasing-bell.wav: "data" chunk header at byte 36, samples start at 44
        // (a short metadata chunk follows them, so read only the data chunk).
        assert_eq!(&out[36..40], b"data");
        let len = u32::from_le_bytes(out[40..44].try_into().unwrap()) as usize;
        let peak = out[44..44 + len]
            .chunks_exact(2)
            .map(|c| i16::from_le_bytes([c[0], c[1]]).unsigned_abs())
            .max()
            .unwrap() as f32
            / 32767.0;
        assert!((peak - 0.32).abs() < 0.01, "peak was {peak}");
        let _ = std::fs::remove_file(path);
    }

    #[test]
    fn every_sound_synthesizes() {
        for (id, _) in MESSAGE_SOUNDS.iter().chain(CALL_SOUNDS) {
            if *id == "none" || *id == "bell" {
                continue;
            }
            let s = synth(id).unwrap_or_else(|| panic!("{id} missing"));
            let peak = s.iter().fold(0.0f32, |m, x| m.max(x.abs()));
            assert!(peak > 0.1 && peak <= 0.33, "{id} peak {peak}");
        }
    }
}
