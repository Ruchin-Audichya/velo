//! Media handling for the WhatsApp UI
//!
//! This module contains types and utilities for media handling:
//! - `RecordingState`: PTT recording state machine
//!
//! Note: The actual recording/playback methods remain in `WhatsAppApp` for now
//! due to tight coupling with client, chat state, and UI updates.
//! Future refactoring could introduce a `MediaManager` that owns the
//! `AudioRecorder` and `AudioPlayer` with message-passing to the app.

/// Recording state for PTT voice messages
#[derive(Default, Debug, Clone, Copy, PartialEq, Eq)]
pub enum RecordingState {
    /// Not recording
    #[default]
    Idle,
    /// Currently recording audio
    Recording,
    /// Stopped for a moment: the microphone is closed and what it heard is
    /// kept, to listen to, carry on from or send
    Paused,
    /// Processing recorded audio (encoding, sending)
    Processing,
}

impl RecordingState {
    /// Check if currently recording
    pub fn is_recording(&self) -> bool {
        matches!(self, Self::Recording)
    }

    /// Whether there is a recording that can still be sent, carried on or
    /// thrown away
    pub fn is_open(&self) -> bool {
        matches!(self, Self::Recording | Self::Paused)
    }
}
