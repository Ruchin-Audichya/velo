//! Desktop documents use a temporary ciphertext file so CDN retries seek
//! without re-encrypting or holding another copy of the plaintext in memory.
pub(super) use imp::upload;

#[cfg(target_family = "wasm")]
mod imp {
    pub(crate) async fn upload(
        _: &super::super::Client,
        _: std::fs::File,
        _: impl Fn(u32, u64, u64) + Send + Sync + 'static,
    ) -> Result<whatsapp_rust::upload::UploadResponse, String> {
        Err("File-backed uploads require the desktop app".into())
    }
}

#[cfg(not(target_family = "wasm"))]
mod imp {
    use std::{
        fs::File,
        io::{self, BufReader, BufWriter, Read, Seek, SeekFrom},
        sync::{Arc, Weak},
    };
    use tempfile::NamedTempFile;
    use wacore::{
        download::MediaType,
        upload::{EncryptedMediaInfo, UploadSource, encrypt_media_streaming},
    };

    type Report = Arc<dyn Fn(u32, u64, u64) + Send + Sync>;
    struct Body {
        reader: Checked<BufReader<File>>,
        report: Report,
        attempt: u32,
        offset: u64,
        total: u64,
        mark: wacore::time::Instant,
    }
    impl Read for Body {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            let n = self.reader.read(buf)?;
            self.offset += n as u64;
            if n != 0
                && (self.offset == self.total
                    || self.mark.elapsed() >= std::time::Duration::from_millis(200))
            {
                (self.report)(self.attempt, self.offset, self.total);
                self.mark = wacore::time::Instant::now();
            }
            Ok(n)
        }
    }

    struct Spool {
        report: Report,
        attempt: std::sync::atomic::AtomicU32,
        file: NamedTempFile,
        length: u64,
        active: Weak<()>,
    }

    struct Checked<R>(R, Weak<()>);
    impl<R: Read> Read for Checked<R> {
        fn read(&mut self, buf: &mut [u8]) -> io::Result<usize> {
            if self.1.upgrade().is_none() {
                return Err(io::Error::other("Document transfer cancelled"));
            }
            self.0.read(buf)
        }
    }

    impl UploadSource for Spool {
        fn len(&self) -> u64 {
            self.length
        }
        fn reader_from(&self, offset: u64) -> io::Result<Box<dyn Read + Send>> {
            if offset > self.length {
                return Err(io::Error::other("Invalid upload offset"));
            }
            let mut file = self.file.reopen()?;
            file.seek(SeekFrom::Start(offset))?;
            Ok(Box::new(Body {
                reader: Checked(BufReader::new(file), self.active.clone()),
                report: self.report.clone(),
                attempt: self
                    .attempt
                    .fetch_add(1, std::sync::atomic::Ordering::Relaxed),
                offset,
                total: self.length,
                mark: wacore::time::Instant::now(),
            }))
        }
    }

    fn encrypt(
        source: File,
        active: Weak<()>,
        report: Report,
    ) -> Result<(Spool, EncryptedMediaInfo), String> {
        let length = source.metadata().map_err(|e| e.to_string())?.len();
        if !(1..=velo_core::MAX_DOCUMENT_BYTES).contains(&length) {
            return Err("Document exceeds the 2 GB limit or is empty".into());
        }
        let file = NamedTempFile::new().map_err(|e| e.to_string())?;
        let reader = Checked(
            BufReader::with_capacity(256 * 1024, source.take(length + 1)),
            active.clone(),
        );
        let info = encrypt_media_streaming(
            reader,
            BufWriter::with_capacity(256 * 1024, file.as_file()),
            MediaType::Document,
        )
        .map_err(|e| e.to_string())?;
        if info.file_length != length {
            return Err("Document changed during encryption".into());
        }
        let length = file.as_file().metadata().map_err(|e| e.to_string())?.len();
        Ok((
            Spool {
                report,
                attempt: Default::default(),
                file,
                length,
                active,
            },
            info,
        ))
    }

    pub(crate) async fn upload(
        client: &super::super::Client,
        source: File,
        report: impl Fn(u32, u64, u64) + Send + Sync + 'static,
    ) -> Result<whatsapp_rust::upload::UploadResponse, String> {
        let owner = Arc::new(());
        let active = Arc::downgrade(&owner);
        let (spool, info) = crate::exec::unblock(move || encrypt(source, active, Arc::new(report)))
            .await
            .map_err(|e| e.to_string())??;
        client
            .upload_stream(spool, info, MediaType::Document)
            .await
            .map_err(|e| e.to_string())
    }

    #[cfg(test)]
    mod tests {
        use super::*;
        use std::io::Write as _;
        #[test]
        #[ignore = "writes a full 2 GiB encrypted spool and requires 4 GiB of scratch space"]
        fn full_size_document_streams_through_encryption_and_body() {
            let owner = Arc::new(());
            let source = tempfile::tempfile().unwrap();
            source.set_len(velo_core::MAX_DOCUMENT_BYTES).unwrap();
            let (spool, info) =
                encrypt(source, Arc::downgrade(&owner), Arc::new(|_, _, _| {})).unwrap();
            assert_eq!(info.file_length, velo_core::MAX_DOCUMENT_BYTES);
            assert_eq!(spool.len(), info.file_length + 26);
            let mut body = spool.reader_from(0).unwrap();
            assert_eq!(io::copy(&mut body, &mut io::sink()).unwrap(), spool.len());
            let mut retry = spool.reader_from(info.file_length).unwrap();
            assert_eq!(io::copy(&mut retry, &mut io::sink()).unwrap(), 26);
        }

        #[test]
        fn encrypted_document_reopens_at_retry_offset_and_stops_on_cancel() {
            let owner = Arc::new(());
            let mut f = tempfile::tempfile().unwrap();
            let bytes = vec![42; 512 * 1024 + 19];
            f.write_all(&bytes).unwrap();
            f.rewind().unwrap();
            let (tx, rx) = std::sync::mpsc::channel();
            let (spool, info) = encrypt(
                f,
                Arc::downgrade(&owner),
                Arc::new(move |a, b, t| tx.send((a, b, t)).unwrap()),
            )
            .unwrap();
            assert_eq!(info.file_length, bytes.len() as u64);
            let mut all = Vec::new();
            spool.reader_from(0).unwrap().read_to_end(&mut all).unwrap();
            assert_eq!(all.len() as u64, spool.len());
            let mut tail = Vec::new();
            spool
                .reader_from(999)
                .unwrap()
                .read_to_end(&mut tail)
                .unwrap();
            assert_eq!(tail, all[999..]);
            let samples: Vec<_> = rx.try_iter().collect();
            assert!(samples.contains(&(0, spool.len(), spool.len())));
            assert_eq!(samples.last(), Some(&(1, spool.len(), spool.len())));
            assert!(spool.reader_from(spool.len() + 1).is_err());
            drop(owner);
            assert!(spool.reader_from(0).unwrap().read(&mut [0]).is_err());
        }
    }
}
