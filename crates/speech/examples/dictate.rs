//! Hear a WAV file the way the window hears a microphone, and say what it
//! cost. For trying a voice model without a window or a voice.
//!
//! ```text
//! cargo run --release -p velo-speech --example dictate -- voice.gguf en-US speech.wav [live]
//! ```
//!
//! The file is 16-bit PCM. With `live` it is played in at the speed it was
//! spoken, which is what the delay between saying and seeing is read from.

#![allow(clippy::print_stdout, clippy::print_stderr)]

#[cfg(target_family = "wasm")]
fn main() {}

#[cfg(not(target_family = "wasm"))]
fn main() {
    use std::path::Path;
    use std::time::Duration;
    use velo_speech::{Event, Helper};

    if velo_speech::worker() {
        return;
    }
    let args: Vec<String> = std::env::args().skip(1).collect();
    let [voice, language, wav, live @ ..] = args.as_slice() else {
        eprintln!("dictate VOICE.gguf LANGUAGE|auto SPEECH.wav [live]");
        return;
    };
    let bytes = std::fs::read(wav).expect("the WAV file");
    let (samples, rate) = velo_audio::wav_mono_i16(&bytes).expect("16-bit PCM");
    let samples = velo_audio::resample_scaled(&samples, rate, velo_audio::TARGET_SAMPLE_RATE, 100);
    let seconds = samples.len() as f64 / f64::from(velo_audio::TARGET_SAMPLE_RATE);

    let program = std::env::current_exe().expect("this program");
    let began = wacore::time::Instant::now();
    let (helper, mut speech) =
        Helper::start(&program, Path::new(voice), Some(language.as_str())).expect("the helper");
    let live = !live.is_empty();
    std::thread::spawn(move || {
        for block in samples.chunks(1280) {
            if speech.write(block).is_err() {
                return;
            }
            if live {
                std::thread::sleep(Duration::from_millis(80));
            }
        }
        let _ = speech.finish();
    });

    let events = helper.events();
    while let Ok(event) = events.recv_blocking() {
        let at = began.elapsed().as_secs_f64();
        match event {
            Event::Ready => eprintln!("{at:6.2}s ready"),
            Event::Text(text) => eprintln!("{at:6.2}s {text}"),
            Event::Failed(error) => {
                eprintln!("failed: {error}");
                return;
            }
            Event::Done(text) => {
                println!("{text}");
                eprintln!(
                    "{at:.2}s for {seconds:.1}s of speech{}",
                    memory(helper.id())
                );
                return;
            }
        }
    }
}

/// The most the helper ever held, where the system says.
#[cfg(not(target_family = "wasm"))]
fn memory(process: u32) -> String {
    std::fs::read_to_string(format!("/proc/{process}/status"))
        .map(|status| {
            status
                .lines()
                .filter(|line| line.starts_with("VmHWM") || line.starts_with("Rss"))
                .map(|line| {
                    format!(
                        ", {}",
                        line.split_whitespace().collect::<Vec<_>>().join(" ")
                    )
                })
                .collect()
        })
        .unwrap_or_default()
}
