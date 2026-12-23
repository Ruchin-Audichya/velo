//! What sits between a call and the devices it uses.
//!
//! The engine holds one microphone channel and one speaker channel for the
//! whole call. The devices behind them come and go: somebody picks another
//! one, a headset runs out of battery, a USB microphone is unplugged. These
//! routes keep the engine's ends alive through all of that, and measure what
//! passes so the call screen can show it.

use std::future::Future;
use std::sync::{Arc, Mutex, Weak};
use std::time::Duration;

use anyhow::{Context as _, Result, anyhow};
use log::{info, warn};
use tokio::sync::mpsc;
use velo_core::CallAudioStatus;
use wacore::time::Instant;

use crate::CALL_FRAME_SAMPLES as FRAME_SAMPLES;
use crate::call_device::{mic_from_device, open_chosen_mic, speaker_from_device};
use crate::devices::{call_preferences, candidates, name_of, select};

pub(crate) type Frames = async_channel::Receiver<Vec<i16>>;
pub(crate) type Playback = async_channel::Sender<Vec<i16>>;

/// How many devices are tried before giving up. Each one may take seconds to
/// refuse, and somebody is waiting for the call to start.
const MAX_TRIES: usize = 4;
/// Between two attempts at replacing a device that stopped.
const RETRY: Duration = Duration::from_secs(2);
/// Long enough for the system to finish moving its default to another device.
const SETTLE: Duration = Duration::from_millis(250);
/// The largest sample a microphone that is blocked or switched off delivers.
/// A working one in a quiet room is well above it.
const SILENCE: u16 = 8;
/// A level older than this belongs to audio that has stopped.
const LEVEL_LIFE: Duration = Duration::from_millis(400);

/// An open device and what to call it.
pub(crate) struct Opened<T> {
    pub(crate) name: String,
    /// It stands in for the chosen device, which would not open.
    pub(crate) fallback: bool,
    pub(crate) io: T,
}

#[derive(Default)]
struct Level {
    value: u8,
    at: Option<Instant>,
}

impl Level {
    fn take(&mut self, peak: u16) {
        // Falls slower than it rises, so a bar follows speech instead of
        // flickering between syllables.
        self.value = level_of(peak).max((f32::from(self.value) * 0.75) as u8);
        self.at = Some(Instant::now());
    }
    fn read(&self) -> u8 {
        match self.at {
            Some(at) if at.elapsed() < LEVEL_LIFE => self.value,
            _ => 0,
        }
    }
}

/// Peak amplitude as 0 to 100, on the scale ears use: -50 dB and below is 0.
fn level_of(peak: u16) -> u8 {
    if peak == 0 {
        return 0;
    }
    let decibels = 20. * (f32::from(peak) / 32768.).log10();
    ((decibels + 50.) * 2.).clamp(0., 100.) as u8
}

fn peak_of(frame: &[i16]) -> u16 {
    frame.iter().map(|s| s.unsigned_abs()).max().unwrap_or(0)
}

#[derive(Default)]
struct Readings {
    microphone: String,
    microphone_fallback: bool,
    microphone_level: Level,
    /// When this microphone was opened, until it picks anything up.
    unheard_since: Option<Instant>,
    speaker: String,
    speaker_fallback: bool,
    speaker_level: Level,
}

#[derive(Default)]
pub(crate) struct Meter(Mutex<Readings>);

impl Meter {
    fn with<R>(&self, f: impl FnOnce(&mut Readings) -> R) -> R {
        f(&mut self.0.lock().unwrap_or_else(|e| e.into_inner()))
    }
    fn microphone_opened<T>(&self, opened: &Opened<T>) {
        self.with(|r| {
            r.microphone = opened.name.clone();
            r.microphone_fallback = opened.fallback;
            r.microphone_level = Level::default();
            r.unheard_since = Some(Instant::now());
        });
    }
    fn speaker_opened<T>(&self, opened: &Opened<T>) {
        self.with(|r| {
            r.speaker = opened.name.clone();
            r.speaker_fallback = opened.fallback;
        });
    }
    fn captured(&self, frame: &[i16]) {
        let peak = peak_of(frame);
        self.with(|r| {
            r.microphone_level.take(peak);
            if peak > SILENCE {
                r.unheard_since = None;
            }
        });
    }
    fn played(&self, frame: &[i16]) {
        let peak = peak_of(frame);
        self.with(|r| r.speaker_level.take(peak));
    }
    fn status(&self) -> CallAudioStatus {
        self.with(|r| CallAudioStatus {
            microphone: r.microphone.clone(),
            speaker: r.speaker.clone(),
            microphone_level: r.microphone_level.read(),
            speaker_level: r.speaker_level.read(),
            unheard_ms: r.unheard_since.map_or(0, |at| {
                at.elapsed().as_millis().min(u128::from(u32::MAX)) as u32
            }),
        })
    }
}

struct Live {
    microphone: mpsc::Sender<Opened<Frames>>,
    speaker: mpsc::Sender<Opened<Playback>>,
    /// Held by the two routes, so it is gone when the call's audio is.
    meter: Weak<Meter>,
}

// A prepared replacement belongs only to the call that requested it. Dropping
// the engine's ends closes the routes even if a device is still starting.
static LIVE: Mutex<Option<Live>> = Mutex::new(None);

/// Put routes between a call and the two devices it starts on.
pub(crate) fn route(microphone: Opened<Frames>, speaker: Opened<Playback>) -> (Frames, Playback) {
    let meter = Arc::new(Meter::default());
    let (switch_microphone, microphone_changes) = mpsc::channel(1);
    let (switch_speaker, speaker_changes) = mpsc::channel(1);
    *LIVE.lock().unwrap_or_else(|e| e.into_inner()) = Some(Live {
        microphone: switch_microphone,
        speaker: switch_speaker,
        meter: Arc::downgrade(&meter),
    });
    let (to_engine, frames) = async_channel::bounded(2);
    let (playback, from_engine) = async_channel::bounded(64);
    tokio::spawn(forward_input(
        microphone,
        microphone_changes,
        to_engine,
        meter.clone(),
        || reopen(open_microphone),
    ));
    tokio::spawn(forward_output(
        speaker,
        speaker_changes,
        from_engine,
        meter,
        || reopen(open_speaker),
    ));
    (frames, playback)
}

/// What the live call's audio is doing, or `None` when no call has any.
pub fn call_audio_status() -> Option<CallAudioStatus> {
    let live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
    Some(live.as_ref()?.meter.upgrade()?.status())
}

async fn reopen<T: Send + 'static>(
    open: impl FnOnce() -> Result<Opened<T>> + Send + 'static,
) -> Option<Opened<T>> {
    tokio::time::sleep(SETTLE).await;
    match tokio::task::spawn_blocking(open).await {
        Ok(Ok(opened)) => {
            info!("call audio moved to {}", opened.name);
            Some(opened)
        }
        Ok(Err(error)) => {
            warn!("call audio has no device to move to: {error}");
            None
        }
        Err(error) => {
            warn!("call audio device task failed: {error}");
            None
        }
    }
}

async fn until_open<T, R, F>(reopen: &R) -> Opened<T>
where
    R: Fn() -> F,
    F: Future<Output = Option<Opened<T>>>,
{
    loop {
        if let Some(opened) = reopen().await {
            return opened;
        }
        tokio::time::sleep(RETRY).await;
    }
}

async fn forward_input<R, F>(
    mut input: Opened<Frames>,
    mut changes: mpsc::Receiver<Opened<Frames>>,
    out: async_channel::Sender<Vec<i16>>,
    meter: Arc<Meter>,
    reopen: R,
) where
    R: Fn() -> F,
    F: Future<Output = Option<Opened<Frames>>>,
{
    meter.microphone_opened(&input);
    loop {
        tokio::select! {
            biased;
            () = out.closed() => break,
            Some(next) = changes.recv() => {
                meter.microphone_opened(&next);
                input = next;
            }
            frame = input.io.recv() => {
                if let Ok(frame) = frame {
                    meter.captured(&frame);
                    if out.send(frame).await.is_err() { break; }
                    continue;
                }
                // The device went away. The call goes on, silent for as long
                // as it takes to find another.
                let mut silence = tokio::time::interval(Duration::from_millis(60));
                let another = until_open(&reopen);
                tokio::pin!(another);
                let next = loop {
                    tokio::select! {
                        biased;
                        () = out.closed() => return,
                        Some(next) = changes.recv() => break next,
                        next = &mut another => break next,
                        _ = silence.tick() => {
                            let _ = out.try_send(vec![0; FRAME_SAMPLES]);
                        }
                    }
                };
                meter.microphone_opened(&next);
                input = next;
            }
        }
    }
}

async fn forward_output<R, F>(
    mut output: Opened<Playback>,
    mut changes: mpsc::Receiver<Opened<Playback>>,
    from: Frames,
    meter: Arc<Meter>,
    reopen: R,
) where
    R: Fn() -> F,
    F: Future<Output = Option<Opened<Playback>>>,
{
    meter.speaker_opened(&output);
    loop {
        tokio::select! {
            biased;
            Some(next) = changes.recv() => {
                meter.speaker_opened(&next);
                output = next;
            }
            frame = from.recv() => {
                let Ok(frame) = frame else { break };
                meter.played(&frame);
                // A full queue is a speaker far behind; losing a frame is
                // better than making the call later and later.
                let Err(async_channel::TrySendError::Closed(_)) = output.io.try_send(frame) else {
                    continue;
                };
                let another = until_open(&reopen);
                tokio::pin!(another);
                let next = loop {
                    tokio::select! {
                        biased;
                        Some(next) = changes.recv() => break next,
                        next = &mut another => break next,
                        // Keep emptying the engine's side, or it stalls.
                        frame = from.recv() => match frame {
                            Ok(frame) => meter.played(&frame),
                            Err(_) => return,
                        }
                    }
                };
                meter.speaker_opened(&next);
                output = next;
            }
        }
    }
}

/// The chosen microphone, or the first other one that opens.
///
/// A call on the wrong microphone can be put right from the call screen. A
/// call that never starts because a headset is in its case cannot.
pub(crate) fn open_microphone() -> Result<Opened<Frames>> {
    open_first(open_chosen_mic, true, mic_from_device)
}

/// The chosen speaker, or the first other one that opens.
pub(crate) fn open_speaker() -> Result<Opened<Playback>> {
    let chosen = || {
        let device = select(call_preferences().speaker.as_deref(), false)?;
        let name = name_of(&device);
        Ok((name, speaker_from_device(device)?))
    };
    open_first(chosen, false, speaker_from_device)
}

fn open_first<T>(
    chosen: impl FnOnce() -> Result<(String, T)>,
    input: bool,
    open: impl Fn(cpal::Device) -> Result<T>,
) -> Result<Opened<T>> {
    let refused = match chosen() {
        Ok((name, io)) => {
            return Ok(Opened {
                name,
                fallback: false,
                io,
            });
        }
        Err(error) => error,
    };
    warn!("the chosen call device did not open, trying others: {refused}");
    for device in candidates(input).into_iter().take(MAX_TRIES) {
        let name = name_of(&device);
        match open(device) {
            Ok(io) => {
                return Ok(Opened {
                    name,
                    fallback: true,
                    io,
                });
            }
            Err(error) => warn!("{name} did not open for the call: {error}"),
        }
    }
    Err(refused)
}

/// Whether a saved choice has to reach the live call, and whether failing to
/// open it is a failure to report.
///
/// Choosing the same device again is how somebody returns to the headset the
/// call had to leave, but every other device setting is saved with the same
/// message, and those must not fail over a headset that is still away.
fn switch_for(saved: Option<&str>, wanted: Option<&str>, fallback: bool) -> Option<bool> {
    if saved != wanted {
        Some(true)
    } else {
        fallback.then_some(false)
    }
}

/// Called on the daemon's blocking preference worker. Open first, then commit
/// only after persistence succeeds. A failed open leaves the old streams live.
pub(crate) fn prepare_devices(
    microphone: Option<&str>,
    speaker: Option<&str>,
) -> Result<impl FnOnce() + use<>> {
    let live = {
        let live = LIVE.lock().unwrap_or_else(|e| e.into_inner());
        live.as_ref().and_then(|live| {
            let meter = live.meter.upgrade()?;
            let (microphone, speaker) = meter.with(|r| (r.microphone_fallback, r.speaker_fallback));
            Some((
                live.microphone.clone(),
                microphone,
                live.speaker.clone(),
                speaker,
            ))
        })
    };
    let saved = call_preferences();
    let (microphone, speaker) = match live {
        Some((to_microphone, microphone_fallback, to_speaker, speaker_fallback)) => (
            stage(
                to_microphone,
                switch_for(saved.microphone.as_deref(), microphone, microphone_fallback),
                || select(microphone, true),
                mic_from_device,
            )
            .context("Could not switch the microphone")?,
            stage(
                to_speaker,
                switch_for(saved.speaker.as_deref(), speaker, speaker_fallback),
                || select(speaker, false),
                speaker_from_device,
            )
            .context("Could not switch the speaker")?,
        ),
        None => (None, None),
    };
    Ok(move || {
        if let Some((permit, opened)) = microphone {
            permit.send(opened);
        }
        if let Some((permit, opened)) = speaker {
            permit.send(opened);
        }
    })
}

type Staged<T> = Option<(mpsc::OwnedPermit<Opened<T>>, Opened<T>)>;

fn stage<T>(
    route: mpsc::Sender<Opened<T>>,
    switch: Option<bool>,
    select: impl FnOnce() -> Result<cpal::Device>,
    open: impl FnOnce(cpal::Device) -> Result<T>,
) -> Result<Staged<T>> {
    let Some(required) = switch.filter(|_| !route.is_closed()) else {
        return Ok(None);
    };
    let staged = (|| {
        let permit = route
            .try_reserve_owned()
            .map_err(|_| anyhow!("another switch is still finishing"))?;
        let device = select()?;
        let name = name_of(&device);
        let io = open(device)?;
        Ok((
            permit,
            Opened {
                name,
                fallback: false,
                io,
            },
        ))
    })();
    match staged {
        Ok(staged) => Ok(Some(staged)),
        Err(error) if required => Err(error),
        Err(_) => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn opened<T>(name: &str, io: T) -> Opened<T> {
        Opened {
            name: name.into(),
            fallback: false,
            io,
        }
    }

    async fn nothing<T>() -> Option<Opened<T>> {
        None
    }

    #[tokio::test]
    async fn switching_releases_old_input_and_hangup_releases_new_input() {
        let (a, first) = async_channel::bounded(1);
        let (b, next) = async_channel::bounded(1);
        let (switch, changes) = mpsc::channel(1);
        let (output, engine) = async_channel::bounded(1);
        let meter = Arc::new(Meter::default());
        let task = tokio::spawn(forward_input(
            opened("Laptop", first),
            changes,
            output,
            meter.clone(),
            nothing,
        ));
        a.send(vec![1]).await.unwrap();
        assert_eq!(engine.recv().await.unwrap(), [1]);
        assert!(switch.send(opened("Headset", next)).await.is_ok());
        b.send(vec![2]).await.unwrap();
        assert_eq!(engine.recv().await.unwrap(), [2]);
        assert_eq!(meter.status().microphone, "Headset");
        assert!(a.is_closed());
        drop(engine);
        task.await.unwrap();
        assert!(b.is_closed());
        assert!(switch.is_closed());
    }

    #[tokio::test(start_paused = true)]
    async fn a_microphone_that_dies_is_replaced_and_the_call_hears_the_new_one() {
        let (dying, first) = async_channel::bounded(1);
        let (spare, next) = async_channel::bounded::<Vec<i16>>(1);
        let (_switch, changes) = mpsc::channel(1);
        let (output, engine) = async_channel::bounded(1);
        let meter = Arc::new(Meter::default());
        let spares = Mutex::new(vec![Some(opened("Laptop", next)), None]);
        tokio::spawn(forward_input(
            opened("Headset", first),
            changes,
            output,
            meter.clone(),
            move || {
                let next = spares.lock().unwrap().pop().flatten();
                async move { next }
            },
        ));
        dying.send(vec![900]).await.unwrap();
        assert_eq!(engine.recv().await.unwrap(), [900]);
        drop(dying);
        // Silence keeps the call fed while the first attempt finds nothing.
        assert_eq!(engine.recv().await.unwrap(), vec![0; FRAME_SAMPLES]);
        spare.send(vec![700]).await.unwrap();
        loop {
            let frame = engine.recv().await.expect("the call kept its microphone");
            if frame == [700] {
                break;
            }
        }
        assert_eq!(meter.status().microphone, "Laptop");
    }

    #[tokio::test]
    async fn switching_the_speaker_moves_playback_and_hanging_up_releases_it() {
        let (first, heard_first) = async_channel::bounded(4);
        let (next, heard_next) = async_channel::bounded(4);
        let (switch, changes) = mpsc::channel(1);
        let (engine, from) = async_channel::bounded(4);
        let meter = Arc::new(Meter::default());
        let task = tokio::spawn(forward_output(
            opened("Laptop", first),
            changes,
            from,
            meter.clone(),
            nothing,
        ));
        engine.send(vec![1]).await.unwrap();
        assert_eq!(heard_first.recv().await.unwrap(), [1]);
        assert!(switch.send(opened("Headset", next)).await.is_ok());
        assert!(
            heard_first.recv().await.is_err(),
            "the old speaker is freed"
        );
        engine.send(vec![2]).await.unwrap();
        assert_eq!(heard_next.recv().await.unwrap(), [2]);
        assert_eq!(meter.status().speaker, "Headset");
        drop(engine);
        task.await.unwrap();
        assert!(heard_next.recv().await.is_err());
    }

    #[tokio::test(start_paused = true)]
    async fn a_speaker_that_dies_does_not_block_the_call() {
        let (first, gone) = async_channel::bounded(1);
        let (next, heard) = async_channel::bounded(200);
        let (_switch, changes) = mpsc::channel(1);
        let (engine, from) = async_channel::bounded(1);
        drop(gone);
        let spare = Mutex::new(Some(opened("Laptop", next)));
        tokio::spawn(forward_output(
            opened("Headset", first),
            changes,
            from,
            Arc::new(Meter::default()),
            move || {
                let next = spare.lock().unwrap().take();
                async move {
                    tokio::time::sleep(Duration::from_millis(300)).await;
                    next
                }
            },
        ));
        for n in 0..20 {
            engine.send(vec![n]).await.unwrap();
            tokio::time::sleep(Duration::from_millis(60)).await;
        }
        assert!(heard.recv().await.is_ok());
    }

    #[test]
    fn a_silent_microphone_is_reported_until_it_picks_something_up() {
        let meter = Meter::default();
        meter.microphone_opened(&opened("Virtual", ()));
        std::thread::sleep(Duration::from_millis(5));
        meter.captured(&[0; 4]);
        assert!(meter.status().unheard_ms > 0);
        assert_eq!(meter.status().microphone_level, 0);
        meter.captured(&[0, 4000, -20, 1]);
        let status = meter.status();
        assert_eq!(status.unheard_ms, 0);
        assert!(status.microphone_level > 40);
        // A pause between words is not a microphone that stopped working.
        meter.captured(&[0; 4]);
        assert_eq!(meter.status().unheard_ms, 0);
    }

    #[test]
    fn only_a_changed_choice_may_fail_a_save() {
        assert_eq!(switch_for(None, None, false), None);
        assert_eq!(switch_for(Some("a"), Some("a"), false), None);
        assert_eq!(switch_for(Some("a"), Some("a"), true), Some(false));
        assert_eq!(switch_for(Some("a"), None, true), Some(true));
        assert_eq!(switch_for(None, Some("b"), false), Some(true));
    }

    #[test]
    fn levels_rise_with_loudness() {
        assert_eq!(level_of(0), 0);
        assert_eq!(level_of(SILENCE), 0);
        assert!(level_of(300) < level_of(3000));
        assert_eq!(level_of(32768), 100);
    }
}
