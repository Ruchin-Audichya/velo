//! The engine's side of the pipe: this program again, started to listen.
//!
//! # The pipe
//!
//! In: blocks of 16 kHz mono samples, each a little-endian `u32` count and
//! then that many `i16`. A count of zero means the speaker has finished. The
//! pipe closing without one means nobody wants the answer any more, which is
//! also what a window that crashed looks like, so the process never outlives
//! the one that started it.
//!
//! Out: one [`Event`] to a line, as JSON.

use std::io::{Read, Write as _};
use std::path::Path;
use std::sync::mpsc::{Receiver, channel};

use transcribe_cpp::{
    Backend, Model, ModelOptions, ParakeetStreamOptions, RunOptions, SessionOptions,
    StreamExtension, StreamOptions,
};

use crate::Event;

pub(crate) const FLAG: &str = "--velo-speech-worker";

/// The language argument that asks for detection.
pub(crate) const ANY_LANGUAGE: &str = "auto";

/// How much sound after a word the model waits for before settling on it, in
/// its own 80 ms steps. Its largest setting, 1.04 seconds: the text is a
/// little further behind the voice and exactly as accurate as handing it the
/// whole recording at once.
const LOOKAHEAD: i32 = 13;

/// A block larger than this is not a block. Half a minute of sound.
const MAX_BLOCK: u32 = 16_000 * 30;

/// Become the engine, if that is what this process was started for.
///
/// Called first thing in `main`. Answers whether it was, and by then the work
/// is over and the process should end.
#[must_use]
pub fn worker() -> bool {
    let mut args = std::env::args_os().skip(1);
    if args.next().is_none_or(|flag| flag != FLAG) {
        return false;
    }
    let (Some(voice), Some(language)) = (args.next(), args.next()) else {
        return true;
    };
    let language = language.to_str().filter(|code| *code != ANY_LANGUAGE);
    let last = match listen(Path::new(&voice), language) {
        Ok(Some(text)) => Event::Done(text),
        // The pipe closed: there is nobody to tell.
        Ok(None) => return true,
        Err(error) => Event::Failed(error.to_string()),
    };
    let _ = say(&last);
    true
}

fn listen(voice: &Path, language: Option<&str>) -> Result<Option<String>, transcribe_cpp::Error> {
    // Reading starts before the model does: the window writes as it records,
    // and a pipe nobody reads fills up and stops it.
    let blocks = read_blocks();
    let model = Model::load_with(
        voice,
        &ModelOptions {
            backend: Backend::Cpu,
            ..Default::default()
        },
    )?;
    let mut session = model.session_with(&SessionOptions {
        n_threads: threads(),
        ..Default::default()
    })?;
    let mut stream = session.stream(
        &RunOptions {
            language: language.map(str::to_owned),
            ..Default::default()
        },
        &StreamOptions {
            family: Some(StreamExtension::ParakeetStream(ParakeetStreamOptions {
                att_context_right: Some(LOOKAHEAD),
            })),
            ..Default::default()
        },
    )?;
    if say(&Event::Ready).is_err() {
        return Ok(None);
    }
    loop {
        // Everything that arrived while the last block was worked on goes in
        // at once, so a slow moment is caught up on rather than carried.
        let Ok(first) = blocks.recv() else {
            return Ok(None);
        };
        let mut samples = Vec::new();
        let mut finished = false;
        for block in std::iter::once(first).chain(blocks.try_iter()) {
            match block {
                Block::Samples(more) => samples.extend(more),
                Block::End => finished = true,
                Block::Gone => return Ok(None),
            }
        }
        if !samples.is_empty() && stream.feed(&samples)?.result_changed {
            let text = stream.text().display();
            if say(&Event::Text(text.trim().to_owned())).is_err() {
                return Ok(None);
            }
        }
        if finished {
            stream.finalize()?;
            return Ok(Some(stream.text().full.trim().to_owned()));
        }
    }
}

/// Half the processor's threads, up to four: past that a machine with a call
/// or a video going gets slower and the words do not come any sooner. Two at
/// the least where there are two, because one falls behind the speaker.
fn threads() -> i32 {
    let available = std::thread::available_parallelism().map_or(2, usize::from);
    (available / 2).clamp(available.min(2), 4) as i32
}

fn say(event: &Event) -> std::io::Result<()> {
    let mut line = serde_json::to_vec(event).map_err(std::io::Error::other)?;
    line.push(b'\n');
    let mut out = std::io::stdout().lock();
    out.write_all(&line)?;
    out.flush()
}

#[derive(Debug, PartialEq)]
enum Block {
    Samples(Vec<f32>),
    End,
    Gone,
}

fn read_blocks() -> Receiver<Block> {
    let (send, receive) = channel();
    std::thread::spawn(move || {
        let mut input = std::io::stdin().lock();
        loop {
            let block = read_block(&mut input).unwrap_or(Block::Gone);
            let last = !matches!(block, Block::Samples(_));
            if send.send(block).is_err() || last {
                return;
            }
        }
    });
    receive
}

fn read_block(input: &mut impl Read) -> std::io::Result<Block> {
    let mut count = [0; 4];
    input.read_exact(&mut count)?;
    let count = u32::from_le_bytes(count);
    if count == 0 {
        return Ok(Block::End);
    }
    if count > MAX_BLOCK {
        return Ok(Block::Gone);
    }
    let mut bytes = vec![0; count as usize * 2];
    input.read_exact(&mut bytes)?;
    Ok(Block::Samples(
        bytes
            .as_chunks::<2>()
            .0
            .iter()
            .map(|sample| f32::from(i16::from_le_bytes(*sample)) / 32_768.0)
            .collect(),
    ))
}

/// The window's half of [`read_block`]. Nothing is written for no samples:
/// on this pipe that would mean the end.
pub(crate) fn write_block(out: &mut impl std::io::Write, samples: &[i16]) -> std::io::Result<()> {
    for block in samples.chunks(MAX_BLOCK as usize) {
        let mut bytes = Vec::with_capacity(4 + block.len() * 2);
        bytes.extend((block.len() as u32).to_le_bytes());
        for sample in block {
            bytes.extend(sample.to_le_bytes());
        }
        out.write_all(&bytes)?;
    }
    out.flush()
}

pub(crate) fn write_end(out: &mut impl std::io::Write) -> std::io::Result<()> {
    out.write_all(&0u32.to_le_bytes())?;
    out.flush()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn blocks_survive_the_pipe_and_silence_is_not_the_end() {
        let mut pipe = Vec::new();
        write_block(&mut pipe, &[0, 16_384, -32_768]).unwrap();
        write_block(&mut pipe, &[]).unwrap();
        write_block(&mut pipe, &vec![1; MAX_BLOCK as usize + 1]).unwrap();
        write_end(&mut pipe).unwrap();

        let mut input = pipe.as_slice();
        assert_eq!(
            read_block(&mut input).unwrap(),
            Block::Samples(vec![0.0, 0.5, -1.0])
        );
        let Block::Samples(long) = read_block(&mut input).unwrap() else {
            panic!("a long capture is split, not refused");
        };
        assert_eq!(long.len(), MAX_BLOCK as usize);
        assert!(matches!(read_block(&mut input).unwrap(), Block::Samples(rest) if rest.len() == 1));
        assert_eq!(read_block(&mut input).unwrap(), Block::End);
        assert!(read_block(&mut input).is_err(), "and then it is closed");
    }

    #[test]
    fn a_block_too_long_to_be_one_is_never_allocated() {
        let mut input = &u32::MAX.to_le_bytes()[..];
        assert_eq!(read_block(&mut input).unwrap(), Block::Gone);
    }
}
