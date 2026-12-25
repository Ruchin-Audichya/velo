//! The window's side: a microphone, a helper process, and what it hears.

use std::io::{BufRead as _, BufReader};
use std::path::Path;
use std::process::{Child, ChildStdin, Command, Stdio};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;

use velo_audio::AudioRecorder;

use crate::{Event, worker};

/// How often the microphone is emptied into the helper.
const PUMP: Duration = Duration::from_millis(80);

/// One stretch of somebody talking.
///
/// Dropping it is how it is abandoned: the microphone closes, the helper is
/// ended, and no further event arrives.
pub struct Dictation {
    microphone: AudioRecorder,
    /// Raised once the microphone has closed and the rest of its capture is
    /// ready to be sent.
    closed: Arc<AtomicBool>,
    helper: Helper,
}

impl Dictation {
    /// Open the microphone and start the engine with `voice`.
    ///
    /// The microphone is first and the engine takes a moment to load, so
    /// speech is kept from the moment this returns and caught up on.
    ///
    /// # Errors
    ///
    /// No microphone would open, or the helper could not be started.
    pub fn start(voice: &Path, language: Option<&str>) -> Result<Self, String> {
        let mut microphone = AudioRecorder::new();
        microphone.start().map_err(|error| error.to_string())?;
        let mut tap = microphone.tap().ok_or("the microphone closed again")?;
        let program = std::env::current_exe().map_err(|error| error.to_string())?;
        let (helper, mut speech) = Helper::start(&program, voice, language)?;
        let closed = Arc::new(AtomicBool::new(false));
        let ending = closed.clone();
        std::thread::Builder::new()
            .name("velo-dictation".to_string())
            .spawn(move || {
                loop {
                    // Asked before the capture is emptied, so the last pass
                    // is one that began after the microphone had closed.
                    let last = ending.load(Ordering::Acquire);
                    if speech.write(&tap.take()).is_err() {
                        return;
                    }
                    if last {
                        let _ = speech.finish();
                        return;
                    }
                    std::thread::sleep(PUMP);
                }
            })
            .map_err(|error| error.to_string())?;
        Ok(Self {
            microphone,
            closed,
            helper,
        })
    }

    /// What it hears, as it hears it.
    #[must_use]
    pub fn events(&self) -> async_channel::Receiver<Event> {
        self.helper.events()
    }

    /// How loud the microphone is right now, 0 to 1.
    #[must_use]
    pub fn level(&self) -> f32 {
        self.microphone.level()
    }

    /// Close the microphone and let the engine finish what it was told.
    /// [`Event::Done`] follows.
    pub fn finish(&mut self) {
        // Closes the device and drains what it had buffered into the capture,
        // which the pump then takes. What it answers is that same sound,
        // which is only of use to a voice message.
        let _ = self.microphone.stop();
        self.closed.store(true, Ordering::Release);
    }
}

impl Drop for Dictation {
    fn drop(&mut self) {
        self.microphone.cancel();
        self.closed.store(true, Ordering::Release);
    }
}

/// The engine's process, ended when this is dropped.
pub struct Helper {
    /// Taken when it is dropped.
    child: Option<Child>,
    id: u32,
    events: async_channel::Receiver<Event>,
}

/// The pipe a [`Helper`] hears through: 16 kHz mono samples.
pub struct Speech(ChildStdin);

impl Speech {
    pub fn write(&mut self, samples: &[i16]) -> std::io::Result<()> {
        worker::write_block(&mut self.0, samples)
    }

    pub fn finish(mut self) -> std::io::Result<()> {
        worker::write_end(&mut self.0)
    }
}

impl Helper {
    /// Start `program`, which has to call [`crate::worker`] first thing.
    ///
    /// # Errors
    ///
    /// The process could not be started.
    pub fn start(
        program: &Path,
        voice: &Path,
        language: Option<&str>,
    ) -> Result<(Self, Speech), String> {
        let mut command = Command::new(program);
        command
            .arg(worker::FLAG)
            .arg(voice)
            .arg(language.unwrap_or(worker::ANY_LANGUAGE))
            .stdin(Stdio::piped())
            .stdout(Stdio::piped())
            .stderr(Stdio::null());
        quiet(&mut command);
        let mut child = command.spawn().map_err(|error| error.to_string())?;
        let (Some(input), Some(output)) = (child.stdin.take(), child.stdout.take()) else {
            return Err("the speech helper has no pipes".to_owned());
        };
        let (send, events) = async_channel::unbounded();
        std::thread::Builder::new()
            .name("velo-dictation-text".to_string())
            .spawn(move || {
                let mut over = false;
                for line in BufReader::new(output).lines().map_while(Result::ok) {
                    let Ok(event) = serde_json::from_str::<Event>(&line) else {
                        continue;
                    };
                    over = matches!(event, Event::Done(_) | Event::Failed(_));
                    if send.send_blocking(event).is_err() || over {
                        break;
                    }
                }
                if !over {
                    let _ =
                        send.send_blocking(Event::Failed("the speech helper stopped".to_owned()));
                }
            })
            .map_err(|error| error.to_string())?;
        let id = child.id();
        Ok((
            Self {
                child: Some(child),
                id,
                events,
            },
            Speech(input),
        ))
    }

    #[must_use]
    pub fn events(&self) -> async_channel::Receiver<Event> {
        self.events.clone()
    }

    /// The process, for a measurement.
    #[must_use]
    pub const fn id(&self) -> u32 {
        self.id
    }
}

impl Drop for Helper {
    fn drop(&mut self) {
        let Some(mut child) = self.child.take() else {
            return;
        };
        // Also after it finished, when both answer at once: a child nobody
        // waits for stays in the process table. The wait is not the window's
        // to sit through, since giving a gigabyte back takes a moment.
        let _ = child.kill();
        std::thread::spawn(move || child.wait());
    }
}

/// No console window beside the application.
#[cfg(windows)]
fn quiet(command: &mut Command) {
    use std::os::windows::process::CommandExt as _;
    const CREATE_NO_WINDOW: u32 = 0x0800_0000;
    command.creation_flags(CREATE_NO_WINDOW);
}

#[cfg(not(windows))]
fn quiet(_command: &mut Command) {}
