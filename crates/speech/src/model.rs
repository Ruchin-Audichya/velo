//! The voice model: one file, fetched once, checked, and kept.
//!
//! It is not in Velo's own download because it is many times the size of it
//! and most people will never press the button.

use std::fs::{self, File, OpenOptions};
use std::io::{Read as _, Write as _};
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::sync::atomic::{AtomicBool, Ordering};

use portable_atomic::AtomicU64;
use sha2::{Digest as _, Sha256};

/// NVIDIA's Nemotron 3.5 streaming model, as the engine's authors converted
/// it, at one exact revision: what is fetched is what [`SHA256`] describes or
/// it is thrown away.
const URL: &str = "https://huggingface.co/handy-computer/nemotron-3.5-asr-streaming-0.6b-gguf/resolve/53ce288f69326b415aeef030cfcb02a08a8096dd/nemotron-3.5-asr-streaming-0.6b-Q5_K_M.gguf";
const FILE: &str = "nemotron-3.5-asr-streaming-0.6b-Q5_K_M.gguf";
const SHA256: &str = "86429e8c4f7fdcf9b3312269ad1ca6669478ba7805331c4aea7a2e33e9910d65";
/// How much there is to fetch.
pub const DOWNLOAD_BYTES: u64 = 559_647_200;

/// The voice model's place on this computer.
#[derive(Clone, Debug)]
pub struct Voice {
    path: PathBuf,
}

impl Voice {
    /// Kept in `folder`, whether or not it is there yet.
    #[must_use]
    pub fn at(folder: PathBuf) -> Self {
        Self {
            path: folder.join(FILE),
        }
    }

    #[must_use]
    pub fn path(&self) -> &Path {
        &self.path
    }

    /// Whether it is here and whole. The name is only given to a file whose
    /// checksum matched, so its length is enough to ask about afterwards.
    #[must_use]
    pub fn installed(&self) -> bool {
        fs::metadata(&self.path).is_ok_and(|file| file.len() == DOWNLOAD_BYTES)
    }

    /// Give the space back, including a download that stopped part way.
    ///
    /// # Errors
    ///
    /// The file is there and would not go.
    pub fn remove(&self) -> std::io::Result<()> {
        for path in [self.partial(), self.path.clone()] {
            match fs::remove_file(path) {
                Err(error) if error.kind() != std::io::ErrorKind::NotFound => return Err(error),
                _ => {}
            }
        }
        Ok(())
    }

    /// Fetch it, on a thread of its own. Dropping the answer stops it, and
    /// what had arrived is kept for the next time.
    #[must_use]
    pub fn download(&self) -> Download {
        let fetched = Arc::new(AtomicU64::new(0));
        let stop = Arc::new(AtomicBool::new(false));
        let (send, finished) = async_channel::bounded(1);
        let (voice, count, stopping) = (self.clone(), fetched.clone(), stop.clone());
        std::thread::spawn(move || {
            let result = voice.fetch(&count, &stopping);
            if let Err(error) = &result {
                log::warn!("The voice model was not downloaded: {error}");
            }
            let _ = send.send_blocking(result);
        });
        Download {
            fetched,
            stop,
            finished,
        }
    }

    fn partial(&self) -> PathBuf {
        self.path.with_extension("part")
    }

    fn fetch(&self, fetched: &AtomicU64, stop: &AtomicBool) -> Result<(), String> {
        let said = |error: std::io::Error| error.to_string();
        if let Some(folder) = self.path.parent() {
            fs::create_dir_all(folder).map_err(said)?;
        }
        let partial = self.partial();
        let mut have = fs::metadata(&partial).map_or(0, |file| file.len());
        if have > DOWNLOAD_BYTES {
            fs::remove_file(&partial).map_err(said)?;
            have = 0;
        }
        if have < DOWNLOAD_BYTES {
            let mut request =
                ureq::get(URL).header("User-Agent", concat!("Velo/", env!("CARGO_PKG_VERSION")));
            if have > 0 {
                request = request.header("Range", format!("bytes={have}-"));
            }
            let response = request.call().map_err(|error| error.to_string())?;
            // A server that ignored the range is sending all of it again.
            let resumed = response.status().as_u16() == 206;
            let mut file = OpenOptions::new()
                .create(true)
                .write(true)
                .append(resumed)
                .truncate(!resumed)
                .open(&partial)
                .map_err(said)?;
            if !resumed {
                have = 0;
            }
            fetched.store(have, Ordering::Relaxed);
            let mut body = response
                .into_body()
                .into_reader()
                .take(DOWNLOAD_BYTES - have + 1);
            let mut block = vec![0; 256 * 1024];
            loop {
                let read = body.read(&mut block).map_err(said)?;
                // Asked after the wait: whoever stopped this one may have
                // begun another, and the file is that one's now.
                if stop.load(Ordering::Relaxed) {
                    return Err("stopped".to_owned());
                }
                if read == 0 {
                    break;
                }
                file.write_all(&block[..read]).map_err(said)?;
                have += read as u64;
                fetched.store(have, Ordering::Relaxed);
            }
            file.sync_all().map_err(said)?;
        }
        if have < DOWNLOAD_BYTES {
            return Err("the connection ended early".to_owned());
        }
        if digest(&partial).map_err(said)? != SHA256 {
            // Nothing in it can be trusted, so there is nothing to resume.
            let _ = fs::remove_file(&partial);
            return Err("the download did not match its checksum".to_owned());
        }
        fs::rename(&partial, &self.path).map_err(said)
    }
}

fn digest(path: &Path) -> std::io::Result<String> {
    let mut file = File::open(path)?;
    let mut hash = Sha256::new();
    let mut block = vec![0; 1024 * 1024];
    loop {
        let read = file.read(&mut block)?;
        if read == 0 {
            break;
        }
        hash.update(&block[..read]);
    }
    Ok(hash
        .finalize()
        .iter()
        .map(|byte| format!("{byte:02x}"))
        .collect())
}

/// A download under way.
pub struct Download {
    fetched: Arc<AtomicU64>,
    stop: Arc<AtomicBool>,
    finished: async_channel::Receiver<Result<(), String>>,
}

impl Download {
    /// Bytes here so far, out of [`DOWNLOAD_BYTES`].
    #[must_use]
    pub fn fetched(&self) -> u64 {
        self.fetched.load(Ordering::Relaxed)
    }

    /// Answers once, when it is over.
    #[must_use]
    pub fn finished(&self) -> async_channel::Receiver<Result<(), String>> {
        self.finished.clone()
    }
}

impl Drop for Download {
    fn drop(&mut self) {
        self.stop.store(true, Ordering::Relaxed);
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn folder(name: &str) -> PathBuf {
        let folder = std::env::temp_dir().join(format!("velo-voice-{name}-{}", std::process::id()));
        let _ = fs::remove_dir_all(&folder);
        fs::create_dir_all(&folder).unwrap();
        folder
    }

    #[test]
    fn a_checksum_is_of_the_whole_file() {
        let folder = folder("digest");
        let path = folder.join("abc");
        fs::write(&path, "abc").unwrap();
        assert_eq!(
            digest(&path).unwrap(),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
        fs::remove_dir_all(folder).unwrap();
    }

    /// A download that stopped, or a file cut short by a full disk, must not
    /// be handed to the engine.
    #[test]
    fn part_of_a_voice_is_not_a_voice() {
        let folder = folder("part");
        let voice = Voice::at(folder.clone());
        assert!(!voice.installed());
        fs::write(voice.partial(), "some").unwrap();
        fs::write(voice.path(), "some").unwrap();
        assert!(!voice.installed());

        let whole = File::create(voice.path()).unwrap();
        whole.set_len(DOWNLOAD_BYTES).unwrap();
        assert!(voice.installed());

        voice.remove().unwrap();
        assert!(!voice.installed() && !voice.partial().exists());
        voice.remove().expect("removing nothing is not an error");
        fs::remove_dir_all(folder).unwrap();
    }
}
