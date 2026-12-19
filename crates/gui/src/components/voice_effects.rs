//! Voice effects for voice notes: chosen in the recording strip, applied to
//! the recording once it stops, before it is encoded. Never silent: the
//! strip shows which effect is on, and Original sends the voice as recorded.
//!
//! Pure functions over mono samples, so they run off the UI thread and are
//! tested without a microphone. Pitch changes resample and then time-stretch
//! back (`velo_audio::stretch`), so a deep or a chipmunk voice keeps the
//! length it was recorded at.

use std::f32::consts::TAU;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, serde::Serialize, serde::Deserialize)]
pub enum VoiceEffect {
    #[default]
    Original,
    Robot,
    Deep,
    Chipmunk,
    Echo,
    Slow,
    Fast,
    Underwater,
    Helium,
}

impl VoiceEffect {
    pub const ALL: [Self; 9] = [
        Self::Original,
        Self::Robot,
        Self::Deep,
        Self::Chipmunk,
        Self::Echo,
        Self::Slow,
        Self::Fast,
        Self::Underwater,
        Self::Helium,
    ];

    pub fn label(self) -> &'static str {
        match self {
            Self::Original => crate::tr!(VoiceFxOriginal),
            Self::Robot => crate::tr!(VoiceFxRobot),
            Self::Deep => crate::tr!(VoiceFxDeep),
            Self::Chipmunk => crate::tr!(VoiceFxChipmunk),
            Self::Echo => crate::tr!(VoiceFxEcho),
            Self::Slow => crate::tr!(VoiceFxSlow),
            Self::Fast => crate::tr!(VoiceFxFast),
            Self::Underwater => crate::tr!(VoiceFxUnderwater),
            Self::Helium => crate::tr!(VoiceFxHelium),
        }
    }
}

/// `samples` read at `factor` times the speed, by linear interpolation:
/// pitch and tempo both move by `factor`.
fn resample(samples: &[f32], factor: f32) -> Vec<f32> {
    if samples.len() < 2 || factor <= 0.0 {
        return samples.to_vec();
    }
    let len = ((samples.len() as f32) / factor) as usize;
    (0..len)
        .map(|i| {
            let at = i as f32 * factor;
            let index = at as usize;
            let next = (index + 1).min(samples.len() - 1);
            let fraction = at - index as f32;
            samples[index] * (1.0 - fraction) + samples[next] * fraction
        })
        .collect()
}

/// Pitch moved by `factor`, length kept.
fn pitch(samples: &[f32], factor: f32) -> Vec<f32> {
    velo_audio::stretch(resample(samples, factor), 1, 1.0 / factor)
}

fn normalise(mut samples: Vec<f32>) -> Vec<f32> {
    let peak = samples.iter().fold(0.0_f32, |peak, s| peak.max(s.abs()));
    if peak > 0.98 {
        let gain = 0.98 / peak;
        for sample in &mut samples {
            *sample *= gain;
        }
    }
    samples
}

/// The recording with `effect` applied, at the same `rate`.
#[must_use]
pub fn apply(effect: VoiceEffect, samples: &[f32], rate: u32) -> Vec<f32> {
    let rate = rate.max(1) as f32;
    let out = match effect {
        VoiceEffect::Original => return samples.to_vec(),
        VoiceEffect::Robot => samples
            .iter()
            .enumerate()
            .map(|(i, s)| {
                // Ring modulation at a low carrier: the classic metal voice.
                let carrier = (TAU * 55.0 * i as f32 / rate).sin();
                s * (0.25 + 0.75 * carrier)
            })
            .collect(),
        VoiceEffect::Deep => pitch(samples, 0.72),
        VoiceEffect::Chipmunk => pitch(samples, 1.7),
        VoiceEffect::Helium => pitch(samples, 1.35),
        VoiceEffect::Slow => velo_audio::stretch(samples.to_vec(), 1, 0.75),
        VoiceEffect::Fast => velo_audio::stretch(samples.to_vec(), 1, 1.4),
        VoiceEffect::Echo => {
            let delay = (rate * 0.22) as usize;
            let tail = (rate * 0.6) as usize;
            let mut out = samples.to_vec();
            out.resize(samples.len() + tail, 0.0);
            for i in delay..out.len() {
                out[i] += out[i - delay] * 0.45;
            }
            out
        }
        VoiceEffect::Underwater => {
            // A soft low-pass, with a slow wobble in level.
            let cutoff = 550.0;
            let alpha = (TAU * cutoff / rate) / (TAU * cutoff / rate + 1.0);
            let mut state = 0.0;
            samples
                .iter()
                .enumerate()
                .map(|(i, s)| {
                    state += alpha * (s - state);
                    let wobble = 0.8 + 0.2 * (TAU * 3.0 * i as f32 / rate).sin();
                    state * 1.6 * wobble
                })
                .collect()
        }
    };
    normalise(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    fn tone(rate: u32, seconds: f32, hz: f32) -> Vec<f32> {
        (0..(rate as f32 * seconds) as usize)
            .map(|i| (TAU * hz * i as f32 / rate as f32).sin() * 0.5)
            .collect()
    }

    /// Zero crossings per second: twice the frequency of a pure tone.
    fn crossings_per_second(samples: &[f32], rate: u32) -> f32 {
        let crossings = samples
            .windows(2)
            .filter(|w| (w[0] < 0.0) != (w[1] < 0.0))
            .count();
        crossings as f32 / (samples.len() as f32 / rate as f32)
    }

    #[test]
    fn original_changes_nothing() {
        let input = tone(16_000, 0.5, 220.0);
        assert_eq!(apply(VoiceEffect::Original, &input, 16_000), input);
    }

    #[test]
    fn deep_and_chipmunk_move_pitch_and_keep_length() {
        let rate = 16_000;
        let input = tone(rate, 2.0, 300.0);
        let base = crossings_per_second(&input, rate);
        let deep = apply(VoiceEffect::Deep, &input, rate);
        let high = apply(VoiceEffect::Chipmunk, &input, rate);
        assert!(crossings_per_second(&deep, rate) < base * 0.85);
        assert!(crossings_per_second(&high, rate) > base * 1.4);
        for out in [&deep, &high] {
            let ratio = out.len() as f32 / input.len() as f32;
            assert!((0.85..1.15).contains(&ratio), "length ratio {ratio}");
        }
    }

    #[test]
    fn slow_and_fast_change_length_echo_adds_a_tail() {
        let rate = 16_000;
        let input = tone(rate, 2.0, 200.0);
        assert!(apply(VoiceEffect::Slow, &input, rate).len() > input.len());
        assert!(apply(VoiceEffect::Fast, &input, rate).len() < input.len());
        assert!(apply(VoiceEffect::Echo, &input, rate).len() > input.len());
    }

    #[test]
    fn nothing_clips() {
        let rate = 16_000;
        let loud: Vec<f32> = tone(rate, 1.0, 150.0).iter().map(|s| s * 1.9).collect();
        for effect in VoiceEffect::ALL {
            let out = apply(effect, &loud, rate);
            if effect != VoiceEffect::Original {
                assert!(out.iter().all(|s| s.abs() <= 0.99), "{effect:?}");
            }
        }
    }
}
