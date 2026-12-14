//! Private plaintext sink for a measured download. The library owns
//! authentication, CDN failover and cleanup. Only an authenticated return
//! hands the buffer to the cache. Progress never exposes the buffer.
use std::io::{self, Cursor, Seek, SeekFrom, Write};
use std::time::Duration;
use wacore::{download::DownloadWriter, time::Instant};

pub(super) struct Sink {
    data: Cursor<Vec<u8>>,
    expected: u64,
    attempt: u32,
    last: Option<Instant>,
    report: Box<dyn Fn(u32, u64) + Send>,
}

impl Sink {
    pub(super) fn new(expected: u64, report: Box<dyn Fn(u32, u64) + Send>) -> Self {
        Self {
            data: Cursor::default(),
            expected,
            attempt: 0,
            last: None,
            report,
        }
    }

    pub(super) fn finish(self) -> Vec<u8> {
        self.data.into_inner()
    }
}

impl Seek for Sink {
    fn seek(&mut self, pos: SeekFrom) -> io::Result<u64> {
        self.data.seek(pos)
    }
}

impl Write for Sink {
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        // Never allocate an untrusted declared length up front.
        let end = usize::try_from(self.data.position())
            .ok()
            .and_then(|p| p.checked_add(bytes.len()))
            .ok_or(io::ErrorKind::InvalidInput)?;
        let data = self.data.get_mut();
        data.try_reserve(end.saturating_sub(data.len()))
            .map_err(io::Error::other)?;
        let prior = data.len() as u64;
        let written = self.data.write(bytes)?;
        // Extent, rather than sum of writes, avoids double counting rewrites.
        let size = self.data.get_ref().len() as u64;
        if size > prior
            && (size == self.expected
                || self
                    .last
                    .is_none_or(|t| t.elapsed() >= Duration::from_millis(120)))
        {
            (self.report)(self.attempt, size);
            self.last = Some(Instant::now());
        }
        Ok(written)
    }

    fn flush(&mut self) -> io::Result<()> {
        self.data.flush()
    }
}

impl DownloadWriter for Sink {
    fn truncate(&mut self, len: u64) -> io::Result<()> {
        let prior = self.data.get_ref().len() as u64;
        self.data.truncate(len)?;
        if len < prior {
            self.attempt = self.attempt.saturating_add(1);
            self.last = None;
            (self.report)(self.attempt, len);
        }
        Ok(())
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn rewind_preserves_extent_and_a_shorter_retry_replaces_it() {
        let (tx, rx) = std::sync::mpsc::channel();
        let mut sink = Sink::new(6, Box::new(move |a, n| tx.send((a, n)).unwrap()));
        sink.write_all(b"abcdef").unwrap();
        sink.rewind().unwrap();
        sink.write_all(b"AB").unwrap();
        sink.truncate(0).unwrap();
        sink.rewind().unwrap();
        sink.write_all(b"xyz").unwrap();
        sink.rewind().unwrap();
        assert_eq!(sink.finish(), b"xyz");
        assert_eq!(rx.iter().collect::<Vec<_>>(), [(0, 6), (1, 0), (1, 3)]);
    }
}

#[cfg(all(test, not(target_family = "wasm")))]
mod stream_tests {
    use super::*;
    use std::sync::Arc;
    use wacore::net::{HttpClient, HttpRequest, HttpResponse, StreamingHttpResponse};
    use whatsapp_rust::download::{DownloadLimits, DownloadParams, MediaDownloader, MediaType};

    struct LocalBody(Vec<u8>);

    #[async_trait::async_trait]
    impl HttpClient for LocalBody {
        async fn execute(&self, _: HttpRequest) -> anyhow::Result<HttpResponse> {
            panic!("the metered fixture requires actual streaming");
        }
        fn supports_streaming(&self) -> bool {
            true
        }
        fn execute_streaming(&self, _: HttpRequest) -> anyhow::Result<StreamingHttpResponse> {
            Ok(StreamingHttpResponse::new(
                200,
                Box::new(Cursor::new(self.0.clone())),
            ))
        }
    }

    /// Run the pinned library's actual streaming decryption and authentication,
    /// substituting only the HTTP body. A corrupt payload may emit tentative
    /// byte counts but must never be handed to the cache.
    #[tokio::test]
    async fn measured_document_uses_plaintext_counts_and_requires_authentication() {
        let original = vec![0x71; 256 * 1024 + 19];
        let size = original.len() as u64;
        let mut encrypted = wacore::upload::encrypt_media(&original, MediaType::Document).unwrap();
        let params = DownloadParams::encrypted(
            "/v/synthetic",
            &encrypted.media_key,
            &encrypted.file_sha256,
            &encrypted.file_enc_sha256,
            size,
            MediaType::Document,
        )
        .unwrap();
        let limits = DownloadLimits::new(encrypted.data_to_upload.len() as u64, size);
        for valid in [true, false] {
            if !valid {
                *encrypted.data_to_upload.last_mut().unwrap() ^= 1;
            }
            let downloader = MediaDownloader::with_default_hosts(
                Arc::new(LocalBody(encrypted.data_to_upload.clone())),
                Arc::new(whatsapp_rust::TokioRuntime),
            );
            let (tx, rx) = std::sync::mpsc::channel();
            let sink = Sink::new(size, Box::new(move |a, n| tx.send((a, n)).unwrap()));
            let outcome = downloader.download_to_writer(&params, sink, limits).await;
            if valid {
                let actual = outcome.unwrap().finish();
                assert_eq!(actual.len() as u64, size);
                assert!(original == actual);
                assert_eq!(rx.iter().last(), Some((0, size)));
            } else {
                assert!(outcome.is_err());
            }
        }
    }
}
