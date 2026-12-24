# Voice typing

Speech into the message box, as text, on the computer it is spoken at.

## How it runs

`velo-speech` opens the microphone the way a voice message does, and starts
the `velo` binary again with `--velo-speech-worker`. That process loads the
model, reads 16 kHz samples from a pipe and answers with the text so far, one
JSON line at a time. The composer replaces what the dictation wrote with each
answer and touches nothing else in the field.

The process ends with the dictation. Memory for voice typing is therefore zero
while nobody is speaking, and a fault in the engine ends a dictation rather
than the window.

The microphone closes when the speaker finishes or discards, when the chat
changes, when a call starts or is answered, and after 30 seconds without a new
word.

## The model

NVIDIA Nemotron 3.5 ASR streaming 0.6B, Q5_K_M, under the OpenMDW 1.1
licence. It is not part of Velo's download. `crates/speech/src/model.rs` pins
its address, length and SHA-256, and a stopped download resumes. It is kept in
`voice` in Velo's data folder.

## What it costs

Measured on Linux x86-64 with two threads, on clips from the FLEURS test set,
18 for each language. A lower error rate is better.

| | |
|-|-|
| Word error rate, English | 9.6% (9.1% with the language detected) |
| Word error rate, Hindi | 13.6% (13.9% detected) |
| Word error rate, Arabic | 14.1% |
| Speed | about 4 times faster than speech |
| Model load | 0.2 to 0.3 seconds |
| Delay from saying to seeing | 1 to 2 seconds |
| Memory while speaking | about 480 MB private, plus 550 MB of the model file that the system can drop |
| Memory otherwise | none |

Numbers spelled out as words count as errors there, and are part of the rate.
On 12 of the English clips Whisper large-v3-turbo made fewer errors, 4.1%
against 7.2%, but ran at 1.2 times the speed of speech on four threads and
only answers after the speaker has finished.

To repeat it with a 16-bit WAV file:

```bash
cargo run --release -p velo-speech --example dictate -- voice.gguf en-US speech.wav live
```

## Building

The engine is C++ and needs CMake. `.cargo/config.toml` turns off tuning for
the build machine, so a release runs on any x86-64 processor with AVX2, FMA,
F16C and BMI2. Velo asks for those before it draws the control.
