//! A few short, soft sounds, worked out when they're first needed. There are no sound files.

use std::{f32::consts::TAU, sync::OnceLock};

#[derive(Clone, Copy, Debug, PartialEq)]
pub enum Sound {
    /// Something was copied.
    Copy,
    /// The right password, and a wrong one.
    Open,
    Wrong,
    Lock,
    Switch,
    /// Something was saved, and something was taken away.
    Done,
    Gone,
}

/// How loud all of them are.
#[derive(Clone, Copy, Debug, Default, PartialEq, serde::Serialize, serde::Deserialize)]
pub enum Volume {
    Quiet,
    #[default]
    Normal,
    Loud,
}

impl Volume {
    pub const ALL: [Self; 3] = [Self::Quiet, Self::Normal, Self::Loud];

    fn times(self) -> f32 {
        match self {
            Self::Quiet => 0.45,
            Self::Normal => 1.0,
            Self::Loud => 1.9,
        }
    }
}

const RATE: usize = 44_100;

/// One struck note: when it starts, how high it is at first and in the end, how loud, and how fast it's gone.
struct Note {
    at: f32,
    from: f32,
    to: f32,
    loud: f32,
    fades: f32,
}

const fn note(at: f32, from: f32, to: f32, loud: f32, fades: f32) -> Note {
    Note { at, from, to, loud, fades }
}

const COPY: &[Note] = &[note(0.0, 620.0, 930.0, 0.20, 0.030)];
const OPEN: &[Note] = &[note(0.0, 659.3, 659.3, 0.15, 0.10), note(0.085, 987.8, 987.8, 0.17, 0.16)];
const WRONG: &[Note] = &[note(0.0, 208.0, 196.0, 0.26, 0.045), note(0.115, 185.0, 174.6, 0.26, 0.06)];
const LOCK: &[Note] = &[note(0.0, 784.0, 784.0, 0.13, 0.06), note(0.075, 523.3, 523.3, 0.15, 0.10)];
const SWITCH: &[Note] = &[note(0.0, 1250.0, 1050.0, 0.09, 0.010)];
const DONE: &[Note] = &[note(0.0, 587.3, 587.3, 0.12, 0.05), note(0.06, 880.0, 880.0, 0.13, 0.09)];
const GONE: &[Note] = &[note(0.0, 520.0, 300.0, 0.17, 0.045)];

fn notes(which: Sound) -> &'static [Note] {
    match which {
        Sound::Copy => COPY,
        Sound::Open => OPEN,
        Sound::Wrong => WRONG,
        Sound::Lock => LOCK,
        Sound::Switch => SWITCH,
        Sound::Done => DONE,
        Sound::Gone => GONE,
    }
}

fn samples(which: Sound, volume: Volume) -> Vec<i16> {
    let notes = notes(which);
    let long = notes.iter().map(|n| n.at + n.fades * 7.0).fold(0.0, f32::max);
    let mut out = vec![0.0f32; (long * RATE as f32) as usize];
    for n in notes {
        let mut turn = 0.0f32;
        for (i, out) in out.iter_mut().enumerate().skip((n.at * RATE as f32) as usize) {
            let t = i as f32 / RATE as f32 - n.at;
            let high = n.to + (n.from - n.to) * (-t / (n.fades * 0.6)).exp();
            turn = (turn + high / RATE as f32).fract();
            // Not all at once, or it would click. The brighter part is gone first, as with anything that's struck.
            let loud = n.loud * (t / 0.004).min(1.0) * (-t / n.fades).exp();
            *out += loud * ((TAU * turn).sin() + 0.22 * (-t / (n.fades * 0.35)).exp() * (TAU * 4.0 * turn).sin());
        }
    }
    let end = out.len();
    let tail = RATE / 200;
    out.iter().enumerate().map(|(i, v)| (v * volume.times() * ((end - i) as f32 / tail as f32).min(1.0) * f32::from(i16::MAX)) as i16).collect()
}

/// The sound as a whole WAV file.
pub fn wav(which: Sound, volume: Volume) -> &'static [u8] {
    static MADE: [[OnceLock<Vec<u8>>; 7]; 3] = [const { [const { OnceLock::new() }; 7] }; 3];
    MADE[volume as usize][which as usize].get_or_init(|| {
        let samples = samples(which, volume);
        let long = (samples.len() * 2) as u32;
        let rate = RATE as u32;
        let mut file = Vec::with_capacity(44 + samples.len() * 2);
        file.extend(b"RIFF");
        file.extend((36 + long).to_le_bytes());
        file.extend(b"WAVEfmt ");
        file.extend(16u32.to_le_bytes());
        for v in [1u16, 1] {
            file.extend(v.to_le_bytes());
        }
        file.extend(rate.to_le_bytes());
        file.extend((rate * 2).to_le_bytes());
        for v in [2u16, 16] {
            file.extend(v.to_le_bytes());
        }
        file.extend(b"data");
        file.extend(long.to_le_bytes());
        file.extend(samples.iter().flat_map(|v| v.to_le_bytes()));
        file
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn they_are_short_and_soft() {
        let all = [Sound::Copy, Sound::Open, Sound::Wrong, Sound::Lock, Sound::Switch, Sound::Done, Sound::Gone];
        for (which, volume) in all.into_iter().flat_map(|which| Volume::ALL.map(|volume| (which, volume))) {
            let file = wav(which, volume);
            assert_eq!(&file[..4], b"RIFF");
            assert_eq!(u32::from_le_bytes(file[4..8].try_into().unwrap()) as usize + 8, file.len());
            let heard: Vec<i32> = file[44..].chunks(2).map(|b| i16::from_le_bytes([b[0], b[1]]).into()).collect();
            let loudest = heard.iter().map(|v| v.abs()).max().unwrap();
            assert!((700..20_000).contains(&loudest), "{which:?} {volume:?}: {loudest}");
            assert!(heard.len() < RATE * 13 / 10, "{which:?}");
            // It starts and ends at nothing, so it never clicks.
            assert!(heard[0].abs() < 50 && heard.last().unwrap().abs() < 50, "{which:?}");
        }
    }
}
