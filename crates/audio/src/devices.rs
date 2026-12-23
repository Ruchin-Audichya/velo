//! Inventory never opens a stream. Ringtone owns only an output stream.
use anyhow::Result;
use velo_core::{CallDevice, Ringtone};

pub use imp::{
    RingtonePlayback, call_audio_status, enumerate_audio_devices, open_test_microphone, play_clip,
    prepare_devices, start_ringtone, start_ringtone_cancellable,
};

/// The samples of a 16-bit PCM WAV, mixed down to mono, and its rate.
///
/// Walks the RIFF chunks for `fmt ` and `data` rather than assuming the
/// canonical 44-byte header. `None` for anything that is not 16-bit PCM.
pub fn wav_mono_i16(wav: &[u8]) -> Option<(Vec<i16>, u32)> {
    if wav.len() < 12 || &wav[0..4] != b"RIFF" || &wav[8..12] != b"WAVE" {
        return None;
    }
    let u16_at = |at: usize| u16::from_le_bytes([wav[at], wav[at + 1]]);
    let u32_at = |at: usize| u32::from_le_bytes([wav[at], wav[at + 1], wav[at + 2], wav[at + 3]]);
    let (mut channels, mut rate, mut bits) = (0u16, 0u32, 0u16);
    let mut at = 12;
    while at + 8 <= wav.len() {
        let id = &wav[at..at + 4];
        let len = u32_at(at + 4) as usize;
        let body = at + 8;
        let end = body.checked_add(len)?.min(wav.len());
        if id == b"fmt " && end - body >= 16 {
            if u16_at(body) != 1 {
                return None;
            }
            channels = u16_at(body + 2);
            rate = u32_at(body + 4);
            bits = u16_at(body + 14);
        } else if id == b"data" {
            if bits != 16 || channels == 0 || rate == 0 {
                return None;
            }
            let frame = 2 * channels as usize;
            let samples = wav[body..end]
                .chunks_exact(frame)
                .map(|frame| {
                    let sum: i32 = frame
                        .as_chunks::<2>()
                        .0
                        .iter()
                        .map(|s| i32::from(i16::from_le_bytes(*s)))
                        .sum();
                    (sum / i32::from(channels)) as i16
                })
                .collect();
            return Some((samples, rate));
        }
        at = body + len + (len & 1);
    }
    None
}

/// `samples` at `from` Hz, resampled to `to` Hz by linear interpolation and
/// scaled to `volume` percent. Good enough for a short chime; not for music.
pub fn resample_scaled(samples: &[i16], from: u32, to: u32, volume: u32) -> Vec<i16> {
    let gain = volume.min(100) as f64 / 100.0;
    if samples.is_empty() || from == 0 || to == 0 {
        return Vec::new();
    }
    let out_len = (samples.len() as u64 * u64::from(to) / u64::from(from)) as usize;
    let step = f64::from(from) / f64::from(to);
    (0..out_len)
        .map(|i| {
            let pos = i as f64 * step;
            let index = pos as usize;
            let frac = pos - index as f64;
            let a = f64::from(samples[index.min(samples.len() - 1)]);
            let b = f64::from(samples[(index + 1).min(samples.len() - 1)]);
            ((a + (b - a) * frac) * gain).round() as i16
        })
        .collect()
}

static CALL_PREFERENCES: std::sync::RwLock<(velo_core::CallDevicePreferences, bool)> =
    std::sync::RwLock::new((
        velo_core::CallDevicePreferences {
            microphone: None,
            speaker: None,
            ringtone_output: None,
            camera: None,
            camera_mode: velo_core::CameraMode {
                width: 640,
                height: 480,
                fps: 30,
            },
            ringtone: Ringtone::Signature,
        },
        false,
    ));

pub fn set_call_preferences(preferences: velo_core::CallDevicePreferences) {
    *CALL_PREFERENCES.write().unwrap_or_else(|e| e.into_inner()) = (preferences, true);
}

/// Install launch defaults without replacing legacy input routing before the first save.
pub fn set_call_preferences_from_defaults(preferences: velo_core::CallDevicePreferences) {
    *CALL_PREFERENCES.write().unwrap_or_else(|e| e.into_inner()) = (preferences, false);
}

pub fn call_preferences() -> velo_core::CallDevicePreferences {
    call_preferences_with_origin().0
}

/// One consistent snapshot for consumers that distinguish launch defaults from saved choices.
pub fn call_preferences_with_origin() -> (velo_core::CallDevicePreferences, bool) {
    CALL_PREFERENCES
        .read()
        .unwrap_or_else(|e| e.into_inner())
        .clone()
}

/// How long one ring lasts, phrase and pause together, in seconds.
pub const RING_CYCLE: f64 = 2.6;
/// Every note has died away by here; the rest of the cycle is silence.
pub const RING_PHRASE: f64 = 1.9;
/// The loudest a ring gets: about −14 dBFS, loud enough to hear across a
/// room on laptop speakers and still well clear of clipping.
pub const RING_PEAK: i16 = 6500;

/// One note of a phrase: when it is struck, its pitch, and how hard.
struct Note {
    at: f64,
    hz: f64,
    gain: f64,
}

/// What a tone is: its partials as (ratio to the fundamental, level, decay
/// time constant in seconds), its mallet, and its phrase.
struct Voice {
    partials: &'static [(f64, f64, f64)],
    /// The strike's attack, in seconds: shorter is a harder mallet.
    attack: f64,
    notes: &'static [Note],
}

const C5: f64 = 523.25;
const E5: f64 = 659.26;
const G5: f64 = 783.99;
const A5: f64 = 880.0;
const B5: f64 = 987.77;
const C6: f64 = 1046.5;
const D6: f64 = 1174.66;
const E6: f64 = 1318.51;
const FS5: f64 = 739.99;
const CS6: f64 = 1108.73;

/// Velo Signature: an original motif on a warm synthesized pluck. The
/// partials are harmonic and fade fast above the fundamental, so it reads as
/// soft rather than bright, and the rise E–A–C♯ then the turn to B and home
/// to A is short enough to hear in full on every ring.
const SIGNATURE: Voice = Voice {
    partials: &[
        (1.0, 1.0, 0.42),
        (2.0, 0.22, 0.16),
        (3.0, 0.07, 0.08),
        (0.5, 0.18, 0.5),
    ],
    attack: 0.008,
    notes: &[
        Note {
            at: 0.00,
            hz: E5,
            gain: 0.80,
        },
        Note {
            at: 0.15,
            hz: A5,
            gain: 0.88,
        },
        Note {
            at: 0.30,
            hz: CS6,
            gain: 0.92,
        },
        Note {
            at: 0.56,
            hz: B5,
            gain: 0.78,
        },
        Note {
            at: 0.80,
            hz: A5,
            gain: 0.82,
        },
    ],
};

/// Glass Chime: bells whose partials sit at the non-integer ratios of a
/// struck glass bowl, falling F♯–E–C♯ like a doorbell heard through a wall.
const GLASS: Voice = Voice {
    partials: &[
        (1.0, 1.0, 0.55),
        (2.76, 0.30, 0.22),
        (5.40, 0.10, 0.10),
        (8.93, 0.04, 0.05),
    ],
    attack: 0.002,
    notes: &[
        Note {
            at: 0.00,
            hz: E6,
            gain: 0.70,
        },
        Note {
            at: 0.30,
            hz: CS6,
            gain: 0.72,
        },
        Note {
            at: 0.62,
            hz: FS5,
            gain: 0.80,
        },
    ],
};

/// Classic: a bright marimba phrase climbing a G major arpeggio and
/// answering itself. A marimba bar's overtones sit near 4× and 10× the
/// fundamental and fade far faster than it, which is the woody "tock".
const MARIMBA: Voice = Voice {
    partials: &[(1.0, 1.0, 0.32), (3.93, 0.32, 0.055), (9.2, 0.08, 0.018)],
    attack: 0.003,
    notes: &[
        Note {
            at: 0.00,
            hz: G5,
            gain: 0.95,
        },
        Note {
            at: 0.13,
            hz: B5,
            gain: 0.85,
        },
        Note {
            at: 0.26,
            hz: D6,
            gain: 0.90,
        },
        Note {
            at: 0.39,
            hz: E6,
            gain: 0.80,
        },
        Note {
            at: 0.65,
            hz: D6,
            gain: 0.85,
        },
        Note {
            at: 0.78,
            hz: C6,
            gain: 0.70,
        },
        Note {
            at: 0.91,
            hz: D6,
            gain: 0.95,
        },
    ],
};

/// Gentle: a kalimba, lower and slower. The tine's next partial sits a
/// little sharp of 3× and soft, so it rings like a plucked bar, not a sine.
const KALIMBA: Voice = Voice {
    partials: &[(1.0, 1.0, 0.55), (3.08, 0.12, 0.09), (5.4, 0.04, 0.03)],
    attack: 0.006,
    notes: &[
        Note {
            at: 0.00,
            hz: C5,
            gain: 0.90,
        },
        Note {
            at: 0.24,
            hz: E5,
            gain: 0.80,
        },
        Note {
            at: 0.48,
            hz: G5,
            gain: 0.85,
        },
        Note {
            at: 0.76,
            hz: A5,
            gain: 0.75,
        },
        Note {
            at: 1.00,
            hz: G5,
            gain: 0.80,
        },
    ],
};

/// The longest any note sounds before its fade has taken it to silence.
const NOTE_LENGTH: f64 = 0.8;
/// The end of each note: a raised cosine to exactly zero, so a note never
/// stops mid-wave. A bare cut was the click the first ringtone had on every
/// ring.
const NOTE_FADE: f64 = 0.25;
/// One early reflection, as from a nearby wall: enough room that the ring
/// does not sound like it comes from inside the speaker.
const ECHO_DELAY: f64 = 0.083;
const ECHO_GAIN: f64 = 0.22;

/// The ring at `frame` of a stream at `rate` Hz.
///
/// Deterministic and stateless, so the stream can start at any frame and
/// every ring sounds the same: a phrase of struck notes in the first
/// [`RING_PHRASE`] seconds of every [`RING_CYCLE`], then silence.
pub fn ringtone_sample(tone: Ringtone, frame: u64, rate: u32) -> i16 {
    let voice = match tone {
        Ringtone::Silent => return 0,
        Ringtone::Gentle => &KALIMBA,
        Ringtone::Classic => &MARIMBA,
        Ringtone::Signature => &SIGNATURE,
        Ringtone::GlassChime => &GLASS,
    };
    if rate == 0 {
        return 0;
    }
    let t = (frame as f64 / f64::from(rate)) % RING_CYCLE;
    if t >= RING_PHRASE {
        return 0;
    }
    let dry = |t: f64| -> f64 {
        voice
            .notes
            .iter()
            .map(|note| struck(voice, note, t - note.at))
            .sum()
    };
    let wet = dry(t) + ECHO_GAIN * dry(t - ECHO_DELAY);
    // A gentle saturator rather than a hard clip: where notes overlap the
    // peaks round off instead of squaring, and the curve is smooth, so it
    // adds no click of its own.
    let shaped = (wet * 0.9).tanh() / 0.9_f64.tanh();
    let peak = f64::from(RING_PEAK);
    (shaped * peak).clamp(-peak, peak) as i16
}

/// One note, `age` seconds after it was struck.
fn struck(voice: &Voice, note: &Note, age: f64) -> f64 {
    if !(0.0..NOTE_LENGTH).contains(&age) {
        return 0.0;
    }
    // A raised-cosine attack: smooth at both ends of the rise.
    let attack = if age < voice.attack {
        0.5 * (1.0 - (std::f64::consts::PI * age / voice.attack).cos())
    } else {
        1.0
    };
    let fade_at = NOTE_LENGTH - NOTE_FADE;
    let release = if age > fade_at {
        0.5 * (1.0 + (std::f64::consts::PI * (age - fade_at) / NOTE_FADE).cos())
    } else {
        1.0
    };
    let body: f64 = voice
        .partials
        .iter()
        .map(|&(ratio, level, decay)| {
            level * (-age / decay).exp() * (age * note.hz * ratio * std::f64::consts::TAU).sin()
        })
        .sum();
    note.gain * 0.55 * attack * release * body
}

#[cfg(not(target_family = "wasm"))]
mod imp {
    use super::*;
    /// Open what a live call has to move to before committing call preferences.
    pub fn prepare_devices(
        microphone: Option<&str>,
        speaker: Option<&str>,
    ) -> Result<impl FnOnce() + use<>> {
        crate::call_route::prepare_devices(microphone, speaker)
    }
    pub use crate::call_route::call_audio_status;
    use anyhow::anyhow;
    use cpal::traits::{DeviceTrait, HostTrait, StreamTrait};
    use portable_atomic::AtomicU64;
    use ringbuf::traits::{Producer, Split};
    use std::sync::{
        Arc,
        atomic::{AtomicBool, Ordering},
    };
    use std::time::Duration;

    #[derive(Debug, PartialEq, Eq)]
    pub(crate) enum MicrophoneChoice {
        SystemDefault,
        Device(String),
        LegacyName(String),
    }
    fn choose_microphone(
        device: Option<String>,
        saved: bool,
        legacy: Option<String>,
    ) -> MicrophoneChoice {
        if let Some(id) = device {
            return MicrophoneChoice::Device(id);
        }
        if !saved && let Some(name) = legacy.filter(|s| !s.is_empty()) {
            return MicrophoneChoice::LegacyName(name);
        }
        MicrophoneChoice::SystemDefault
    }
    pub(crate) fn microphone_choice(legacy: Option<String>) -> MicrophoneChoice {
        let preferences = super::CALL_PREFERENCES
            .read()
            .unwrap_or_else(|e| e.into_inner());
        choose_microphone(preferences.0.microphone.clone(), preferences.1, legacy)
    }

    /// Every device worth trying, best first: the one chosen in Settings, the
    /// system default, then every other one.
    ///
    /// A default that cannot be opened is common on Windows: a virtual
    /// device (NVIDIA Broadcast, FxSound, a Bluetooth headset that just
    /// disconnected) stays the default while its app or link is gone, and
    /// activating it fails with "Failed to get audio client". Trying the
    /// others turns that from a voice note that cannot be recorded into one
    /// recorded on the laptop's own microphone.
    pub(crate) fn candidates(input: bool) -> Vec<cpal::Device> {
        let host = cpal::default_host();
        let preferences = super::call_preferences();
        let chosen = if input {
            preferences.microphone
        } else {
            preferences.speaker
        };
        let mut out = Vec::new();
        let mut seen: Vec<String> = Vec::new();
        let mut push = |device: cpal::Device| {
            let id = device.id().ok().map(|id| id.to_string());
            if let Some(id) = id {
                if seen.contains(&id) {
                    return;
                }
                seen.push(id);
            }
            out.push(device);
        };
        if let Some(id) = chosen.and_then(|id| id.parse::<cpal::DeviceId>().ok())
            && let Some(device) = host.device_by_id(&id)
        {
            push(device);
        }
        let default = if input {
            host.default_input_device()
        } else {
            host.default_output_device()
        };
        if let Some(device) = default {
            push(device);
        }
        let all = if input {
            host.input_devices()
        } else {
            host.output_devices()
        };
        if let Ok(all) = all {
            for device in all {
                push(device);
            }
        }
        out
    }

    /// A device's id, as the rest of Velo writes it down.
    pub(crate) fn id_of(device: &cpal::Device) -> Option<String> {
        device.id().ok().map(|id| id.to_string())
    }

    /// A device's name, for the log and for messages.
    pub(crate) fn name_of(device: &cpal::Device) -> String {
        device
            .description()
            .map(|d| d.name().to_owned())
            .unwrap_or_else(|_| "an audio device".to_owned())
    }

    /// The device with `id`, when it is still there.
    pub(crate) fn by_id(id: &str) -> Option<cpal::Device> {
        let id = id.parse::<cpal::DeviceId>().ok()?;
        cpal::default_host().device_by_id(&id)
    }

    /// Dropping this guard cancels startup as well as playback.
    pub struct RingtonePlayback(Arc<AtomicBool>);
    impl Drop for RingtonePlayback {
        fn drop(&mut self) {
            self.0.store(true, Ordering::Release);
        }
    }

    pub async fn open_test_microphone() -> Result<async_channel::Receiver<Vec<i16>>> {
        tokio::task::spawn_blocking(crate::call_device::spawn_mic)
            .await
            .map_err(|e| anyhow!("microphone setup failed: {e}"))?
    }

    pub fn enumerate_audio_devices() -> Result<(Vec<CallDevice>, Vec<CallDevice>)> {
        let host = cpal::default_host();
        let input_default = host.default_input_device().and_then(|d| d.id().ok());
        let output_default = host.default_output_device().and_then(|d| d.id().ok());
        fn entries(
            devices: impl Iterator<Item = cpal::Device>,
            default: Option<cpal::DeviceId>,
        ) -> Vec<CallDevice> {
            devices
                .filter_map(|d| {
                    let id = d.id().ok()?;
                    Some(CallDevice {
                        is_default: default.as_ref() == Some(&id),
                        id: id.to_string(),
                        label: d.description().ok()?.name().to_owned(),
                        modes: Vec::new(),
                    })
                })
                .collect()
        }
        Ok((
            entries(host.input_devices()?, input_default),
            entries(host.output_devices()?, output_default),
        ))
    }

    pub(crate) fn select(id: Option<&str>, input: bool) -> Result<cpal::Device> {
        let host = cpal::default_host();
        match id {
            Some(id) => {
                let id = id
                    .parse::<cpal::DeviceId>()
                    .map_err(|_| anyhow!("invalid audio device id"))?;
                host.device_by_id(&id).ok_or_else(|| anyhow!("selected audio device is unavailable; refresh devices or choose System default"))
            }
            None => if input {
                host.default_input_device()
            } else {
                host.default_output_device()
            }
            .ok_or_else(|| anyhow!("no system default audio device")),
        }
    }

    pub fn start_ringtone(output: Option<String>, tone: Ringtone) -> Result<RingtonePlayback> {
        start_ringtone_cancellable(output, tone, Arc::new(AtomicBool::new(false)))
    }

    /// Play a short mono clip once, on its own thread, and return at once.
    ///
    /// For notification chimes: the whole clip is queued before the stream
    /// starts, the thread sleeps for its length, then drops the stream. A
    /// device that cannot be opened is a log line, never an error the
    /// caller has to handle: a missing chime must not stop a notification.
    pub fn play_clip(output: Option<String>, samples: Vec<i16>, rate: u32, volume: u32) {
        if volume == 0 || samples.is_empty() {
            return;
        }
        let spawned = std::thread::Builder::new()
            .name("clip".into())
            .spawn(move || {
                let played = (|| -> Result<()> {
                    let device =
                        select(output.as_deref(), false).or_else(|_| select(None, false))?;
                    let (config, format) = crate::call_device::default_config(&device, false)?;
                    let clip = super::resample_scaled(&samples, rate, config.sample_rate, volume);
                    let seconds = clip.len() as f64 / f64::from(config.sample_rate);
                    let (mut producer, consumer) =
                        ringbuf::HeapRb::<i16>::new(clip.len() + config.sample_rate as usize / 10)
                            .split();
                    producer.push_slice(&clip);
                    let stream = crate::call_device::build_output_stream(
                        &device,
                        &config,
                        format,
                        config.channels as usize,
                        consumer,
                        crate::call_device::SpeakerCounters {
                            pops: Arc::new(AtomicU64::new(0)),
                            underruns: Arc::new(AtomicU64::new(0)),
                        },
                        Arc::new(|| {}),
                    )?;
                    stream.play()?;
                    // Wall-clock wait on a thread of its own: the stream is
                    // only kept alive for as long as the clip lasts.
                    std::thread::sleep(Duration::from_secs_f64(seconds + 0.15));
                    drop(stream);
                    Ok(())
                })();
                if let Err(error) = played {
                    log::debug!("a notification sound could not be played: {error:#}");
                }
            });
        if let Err(error) = spawned {
            log::debug!("no thread for a notification sound: {error}");
        }
    }

    pub fn start_ringtone_cancellable(
        output: Option<String>,
        tone: Ringtone,
        stop: Arc<AtomicBool>,
    ) -> Result<RingtonePlayback> {
        if tone == Ringtone::Silent {
            return Ok(RingtonePlayback(stop));
        }
        start_worker(
            stop,
            Duration::from_secs(5),
            move |stop| {
                let device = select(output.as_deref(), false)?;
                let (config, format) = crate::call_device::default_config(&device, false)?;
                let (mut producer, consumer) =
                    ringbuf::HeapRb::<i16>::new(config.sample_rate as usize).split();
                // Queued before the stream starts, so its first callback has
                // a ring to play rather than silence: a stream started empty
                // underran on its first buffers, a click at every ring.
                let mut frame = 0;
                top_up(
                    &mut producer,
                    tone,
                    &mut frame,
                    config.sample_rate,
                    PREFILL_SECONDS,
                );
                let on_error = {
                    let stop = stop.clone();
                    Arc::new(move || stop.store(true, Ordering::Release))
                };
                let underruns = Arc::new(AtomicU64::new(0));
                let stream = crate::call_device::build_output_stream(
                    &device,
                    &config,
                    format,
                    config.channels as usize,
                    consumer,
                    crate::call_device::SpeakerCounters {
                        pops: Arc::new(AtomicU64::new(0)),
                        underruns: underruns.clone(),
                    },
                    on_error,
                )?;
                if stop.load(Ordering::Acquire) {
                    anyhow::bail!("ringtone cancelled");
                }
                stream.play()?;
                Ok((stream, config.sample_rate, producer, frame, underruns))
            },
            move |(_stream, rate, mut producer, mut frame, underruns), stop| {
                // Everything the queue has room for, every pass. The loop used
                // to push a fixed 10 ms and then sleep "5 ms", but Windows'
                // default timer sleeps about 15.6 ms, so it fed 10 ms of ring
                // per 15.6 ms of playback: the queue ran dry over and over,
                // the callback filled the gaps with silence, and the ring
                // stuttered. Topping up to capacity makes the feed independent
                // of how long the sleep really was.
                while !stop.load(Ordering::Acquire) {
                    top_up(&mut producer, tone, &mut frame, rate, f64::INFINITY);
                    std::thread::park_timeout(Duration::from_millis(20));
                }
                let gaps = underruns.load(Ordering::Relaxed);
                if gaps > 0 {
                    log::debug!("the ringtone underran {gaps} times");
                }
            },
        )
    }

    /// Seconds of ring queued before the stream starts.
    const PREFILL_SECONDS: f64 = 0.25;

    /// Push ring samples from `frame` on until the queue is full or `seconds`
    /// of them have gone in; `frame` advances past what went in.
    pub(crate) fn top_up(
        producer: &mut impl Producer<Item = i16>,
        tone: Ringtone,
        frame: &mut u64,
        rate: u32,
        seconds: f64,
    ) {
        let limit = (seconds * f64::from(rate)).min(u32::MAX as f64) as u64;
        let mut pushed = 0;
        while pushed < limit
            && producer
                .try_push(ringtone_sample(tone, *frame, rate))
                .is_ok()
        {
            *frame += 1;
            pushed += 1;
        }
    }

    fn start_worker<T: 'static>(
        stop: Arc<AtomicBool>,
        timeout: Duration,
        open: impl FnOnce(Arc<AtomicBool>) -> Result<T> + Send + 'static,
        run: impl FnOnce(T, Arc<AtomicBool>) + Send + 'static,
    ) -> Result<RingtonePlayback> {
        let guard = RingtonePlayback(stop.clone());
        if stop.load(Ordering::Acquire) {
            anyhow::bail!("ringtone cancelled");
        }
        let (ready_tx, ready_rx) = std::sync::mpsc::channel();
        std::thread::spawn(move || match open(stop.clone()) {
            Err(error) => {
                let _ = ready_tx.send(Err(error));
            }
            Ok(output) => {
                if stop.load(Ordering::Acquire) {
                    let _ = ready_tx.send(Err(anyhow!("ringtone cancelled")));
                    return;
                }
                if ready_tx.send(Ok(())).is_err() {
                    return;
                }
                run(output, stop);
            }
        });
        ready_rx
            .recv_timeout(timeout)
            .map_err(|_| anyhow!("ringtone output startup timed out"))??;
        Ok(guard)
    }

    #[cfg(test)]
    mod lifecycle_tests {
        use super::*;
        use std::sync::mpsc;
        struct FakeOutput(mpsc::Sender<()>);
        impl Drop for FakeOutput {
            fn drop(&mut self) {
                let _ = self.0.send(());
            }
        }

        #[test]
        fn saved_system_default_overrides_the_legacy_environment_selection() {
            assert_eq!(
                choose_microphone(None, true, Some("legacy-input".into())),
                MicrophoneChoice::SystemDefault
            );
        }
        #[test]
        fn missing_settings_preserve_the_legacy_environment_selection() {
            assert_eq!(
                choose_microphone(None, false, Some("legacy-input".into())),
                MicrophoneChoice::LegacyName("legacy-input".into())
            );
            assert_eq!(
                choose_microphone(None, false, None),
                MicrophoneChoice::SystemDefault
            );
        }
        #[test]
        fn an_explicit_endpoint_wins_over_legacy_routing() {
            assert_eq!(
                choose_microphone(Some("fixture-id".into()), true, Some("legacy-input".into())),
                MicrophoneChoice::Device("fixture-id".into())
            );
        }
        #[test]
        fn cancellation_while_opening_drops_late_output() {
            let stop = Arc::new(AtomicBool::new(false));
            let token = stop.clone();
            let (entered_tx, entered_rx) = mpsc::channel();
            let (release_tx, release_rx) = mpsc::channel();
            let (dropped_tx, dropped_rx) = mpsc::channel();
            let worker = std::thread::spawn(move || {
                start_worker(
                    token,
                    Duration::from_secs(5),
                    move |_| {
                        entered_tx.send(()).unwrap();
                        release_rx.recv().unwrap();
                        Ok(FakeOutput(dropped_tx))
                    },
                    |_, _| panic!("cancelled output must never run"),
                )
            });
            entered_rx.recv_timeout(Duration::from_secs(5)).unwrap();
            stop.store(true, Ordering::Release);
            release_tx.send(()).unwrap();
            assert!(worker.join().unwrap().is_err());
            dropped_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        }

        #[test]
        fn startup_timeout_disowns_the_output_that_finishes_later() {
            let stop = Arc::new(AtomicBool::new(false));
            let token = stop.clone();
            let (release_tx, release_rx) = mpsc::channel();
            let (dropped_tx, dropped_rx) = mpsc::channel();
            let result = start_worker(
                token,
                Duration::from_millis(10),
                move |_| {
                    release_rx.recv().unwrap();
                    Ok(FakeOutput(dropped_tx))
                },
                |_, _| panic!("timed out output must never run"),
            );
            assert!(result.is_err());
            assert!(stop.load(Ordering::Acquire));
            release_tx.send(()).unwrap();
            dropped_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        }

        #[test]
        fn dropping_successful_playback_releases_its_output() {
            let stop = Arc::new(AtomicBool::new(false));
            let (dropped_tx, dropped_rx) = mpsc::channel();
            let playback = start_worker(
                stop.clone(),
                Duration::from_secs(5),
                move |_| Ok(FakeOutput(dropped_tx)),
                |output, stop| {
                    let _output = output;
                    while !stop.load(Ordering::Acquire) {
                        std::thread::park_timeout(Duration::from_millis(1));
                    }
                },
            )
            .unwrap();
            drop(playback);
            assert!(stop.load(Ordering::Acquire));
            dropped_rx.recv_timeout(Duration::from_secs(5)).unwrap();
        }

        #[test]
        fn output_failure_preserves_the_original_cause() {
            let error = start_worker::<()>(
                Arc::new(AtomicBool::new(false)),
                Duration::from_secs(5),
                |_| Err(anyhow!("selected audio device is unavailable")),
                |_, _| {},
            )
            .err()
            .unwrap();
            assert!(
                error
                    .to_string()
                    .contains("selected audio device is unavailable")
            );
        }
    }
}

#[cfg(target_family = "wasm")]
mod imp {
    use super::*;
    pub struct RingtonePlayback;
    /// This backend has no selectable device inventory.
    pub fn prepare_devices(_: Option<&str>, _: Option<&str>) -> Result<impl FnOnce() + use<>> {
        Ok(|| ())
    }
    /// The browser owns this audio and does not say what it is doing.
    pub fn call_audio_status() -> Option<velo_core::CallAudioStatus> {
        None
    }
    pub async fn open_test_microphone() -> Result<async_channel::Receiver<Vec<i16>>> {
        anyhow::bail!("Microphone testing is unavailable from this browser connection")
    }

    pub fn enumerate_audio_devices() -> Result<(Vec<CallDevice>, Vec<CallDevice>)> {
        anyhow::bail!("Device inventory is unavailable from this browser connection")
    }
    pub fn start_ringtone_cancellable(
        output: Option<String>,
        tone: Ringtone,
        stop: std::sync::Arc<std::sync::atomic::AtomicBool>,
    ) -> Result<RingtonePlayback> {
        if stop.load(std::sync::atomic::Ordering::Acquire) {
            anyhow::bail!("ringtone cancelled");
        }
        start_ringtone(output, tone)
    }
    /// A page has no output stream of its own to play a chime on.
    pub fn play_clip(_output: Option<String>, _samples: Vec<i16>, _rate: u32, _volume: u32) {}

    pub fn start_ringtone(_output: Option<String>, tone: Ringtone) -> Result<RingtonePlayback> {
        if tone == Ringtone::Silent {
            Ok(RingtonePlayback)
        } else {
            anyhow::bail!("Ringtone playback is unavailable from this browser connection")
        }
    }
}

#[cfg(not(target_family = "wasm"))]
pub(crate) use imp::{
    MicrophoneChoice, by_id, candidates, id_of, microphone_choice, name_of, select,
};

#[cfg(test)]
mod tests {
    use super::*;

    #[cfg(not(target_family = "wasm"))]
    #[test]
    fn the_ring_feed_fills_its_queue_however_long_the_sleep_was() {
        use ringbuf::traits::{Observer, Split};
        let rate = 48_000;
        let (mut producer, consumer) = ringbuf::HeapRb::<i16>::new(rate as usize).split();
        let mut frame = 0;
        super::imp::top_up(&mut producer, Ringtone::Classic, &mut frame, rate, 0.25);
        assert_eq!(
            consumer.occupied_len(),
            12_000,
            "a quarter second before play"
        );
        super::imp::top_up(
            &mut producer,
            Ringtone::Classic,
            &mut frame,
            rate,
            f64::INFINITY,
        );
        assert_eq!(
            consumer.occupied_len(),
            rate as usize,
            "one pass fills it to capacity"
        );
        assert_eq!(
            frame,
            u64::from(rate),
            "and the ring continues where it left off"
        );
    }
    #[test]
    fn tones_are_bounded_and_have_silent_gaps() {
        let rate = 16_000;
        let cycle = (RING_CYCLE * f64::from(rate)) as u64;
        let phrase = (RING_PHRASE * f64::from(rate)) as u64 + 1;
        for tone in [
            Ringtone::Classic,
            Ringtone::Gentle,
            Ringtone::Signature,
            Ringtone::GlassChime,
            Ringtone::Silent,
        ] {
            assert!((0..cycle * 2).all(|i| ringtone_sample(tone, i, rate).abs() <= RING_PEAK));
            assert!(
                (phrase..cycle).all(|i| ringtone_sample(tone, i, rate) == 0),
                "{tone:?} is silent between rings"
            );
        }
        assert!((0..cycle).all(|i| ringtone_sample(Ringtone::Silent, i, rate) == 0));
    }

    /// The click that made the first ring sound broken: no sample-to-sample
    /// jump larger than the notes' own waves could make, every note has
    /// faded out before the pause, and the ring is loud enough to hear.
    #[test]
    fn the_ring_has_no_clicks() {
        let rate = 48_000;
        for tone in [
            Ringtone::Classic,
            Ringtone::Gentle,
            Ringtone::Signature,
            Ringtone::GlassChime,
        ] {
            let samples: Vec<i32> = (0..(RING_CYCLE * f64::from(rate)) as u64)
                .map(|i| i32::from(ringtone_sample(tone, i, rate)))
                .collect();
            // About the steepest the partials summed at full scale could
            // move in one sample: past it is a discontinuity, not a note.
            let worst = samples
                .windows(2)
                .map(|w| (w[1] - w[0]).abs())
                .max()
                .unwrap();
            assert!(worst < 3200, "{tone:?}: a {worst}-step jump is a click");
            let phrase_end = (RING_PHRASE * f64::from(rate)) as usize;
            assert!(
                samples[phrase_end - 40..phrase_end]
                    .iter()
                    .all(|s| s.abs() < 20),
                "{tone:?} has died away before the pause"
            );
            let loudest = samples.iter().map(|s| s.abs()).max().unwrap();
            assert!(loudest > 3000, "{tone:?} is audible: peak {loudest}");
        }
    }

    /// Starting anywhere in the stream gives the same ring: the sample is a
    /// function of the frame alone.
    #[test]
    fn every_ring_is_the_same() {
        let rate = 16_000;
        let cycle = (RING_CYCLE * f64::from(rate)) as u64;
        for i in (0..cycle).step_by(97) {
            let first = ringtone_sample(Ringtone::Classic, i, rate);
            let later = ringtone_sample(Ringtone::Classic, i + cycle * 5, rate);
            assert!((first - later).abs() <= 1, "frame {i}: {first} vs {later}");
        }
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod cancellation_tests {
    use super::*;
    #[test]
    fn cancelled_startup_never_looks_up_an_output() {
        let cancelled = std::sync::Arc::new(std::sync::atomic::AtomicBool::new(true));
        assert!(
            start_ringtone_cancellable(Some("invalid-id".into()), Ringtone::Classic, cancelled)
                .is_err()
        );
    }
    #[test]
    fn silent_ringtone_does_not_need_an_audio_device() {
        assert!(start_ringtone(Some("invalid-id".into()), Ringtone::Silent).is_ok());
    }
}

#[cfg(test)]
mod clip_tests {
    use super::{resample_scaled, wav_mono_i16};

    const MESSAGE: &[u8] = include_bytes!("../../../packaging/windows/soft-chime.wav");
    const GROUP: &[u8] = include_bytes!("../../../packaging/windows/group-chime.wav");

    #[test]
    fn both_chimes_read_as_audible_48k_mono() {
        for wav in [MESSAGE, GROUP] {
            let (samples, rate) = wav_mono_i16(wav).expect("a 16-bit PCM chime");
            assert_eq!(rate, 48_000);
            // Under a second, and not silence.
            assert!(samples.len() > 10_000 && samples.len() < 48_000);
            assert!(samples.iter().any(|s| s.unsigned_abs() > 1_000));
        }
    }

    #[test]
    fn anything_but_16_bit_pcm_is_refused() {
        assert!(wav_mono_i16(b"not a wav at all").is_none());
        let mut eight_bit = MESSAGE.to_vec();
        // fmt chunk body starts at 20; bits-per-sample sits 14 bytes in.
        eight_bit[34] = 8;
        assert!(wav_mono_i16(&eight_bit).is_none());
    }

    #[test]
    fn resampling_keeps_length_proportional_and_scales_volume() {
        let one_second: Vec<i16> = (0..48_000).map(|i| ((i % 100) * 100) as i16).collect();
        assert_eq!(
            resample_scaled(&one_second, 48_000, 44_100, 100).len(),
            44_100
        );
        assert_eq!(
            resample_scaled(&one_second, 48_000, 96_000, 100).len(),
            96_000
        );
        let full = resample_scaled(&one_second, 48_000, 48_000, 100);
        let half = resample_scaled(&one_second, 48_000, 48_000, 50);
        assert_eq!(full, one_second);
        assert!(full.iter().zip(&half).all(|(f, h)| (f / 2 - h).abs() <= 1));
        assert!(
            resample_scaled(&one_second, 48_000, 48_000, 0)
                .iter()
                .all(|s| *s == 0)
        );
    }
}
