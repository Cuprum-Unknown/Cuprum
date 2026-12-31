use super::*;

#[test]
fn accepts_https_urls() {
    assert!(validate_url("https://example.com/a?b=c").is_ok());
}

#[test]
fn rejects_non_https_urls() {
    let error = validate_url("http://example.com/a").unwrap_err();
    assert!(matches!(error, NetworkError::InsecureUrl(_)));
    let error = validate_url("ftp://example.com/a").unwrap_err();
    assert!(matches!(error, NetworkError::InsecureUrl(_)));
}

#[test]
fn rejects_invalid_urls() {
    let error = validate_url("not a url").unwrap_err();
    assert!(matches!(error, NetworkError::InvalidUrl(_)));
    let error = validate_url("").unwrap_err();
    assert!(matches!(error, NetworkError::InvalidUrl(_)));
}

#[test]
fn rejects_embedded_credentials() {
    let error = validate_url("https://user:secret@example.com/a").unwrap_err();
    assert!(matches!(error, NetworkError::UrlHasCredentials(_)));
}

#[test]
fn rejects_invalid_header_names_before_requesting() {
    let network = Network::new().unwrap();
    let error = network
        .get_with_headers("https://example.com/", &[("bad header", "value")], 1024)
        .unwrap_err();
    assert!(matches!(error, NetworkError::InvalidHeader { ref name } if name == "bad header"));
}

#[test]
fn body_limit_is_inclusive_and_one_byte_over_fails() {
    let url = Url::parse("https://example.com/a").unwrap();
    let body = read_limited(io::Cursor::new(b"1234"), 4, &url).unwrap();
    assert_eq!(body, b"1234");
    let error = read_limited(io::Cursor::new(b"12345"), 4, &url).unwrap_err();
    assert!(matches!(error, NetworkError::TooLarge { limit: 4, .. }));
}

#[test]
fn download_refuses_existing_destination_before_requesting() {
    let directory = crate::test_support::temp_dir("network-download");
    let destination = directory.join("archive.zip");
    fs::write(&destination, b"old").unwrap();
    let network = Network::new().unwrap();
    let error = network
        .download("https://example.com/archive.zip", &destination, 1024)
        .unwrap_err();
    assert!(matches!(error, NetworkError::DestinationExists(ref path) if path == &destination));
    assert_eq!(fs::read(&destination).unwrap(), b"old");
    fs::remove_dir_all(directory).unwrap();
}

struct Chunked {
    data: Vec<u8>,
    offset: usize,
    chunk: usize,
}

impl Read for Chunked {
    fn read(&mut self, buffer: &mut [u8]) -> io::Result<usize> {
        let end = (self.offset + self.chunk)
            .min(self.data.len())
            .min(self.offset + buffer.len());
        let count = end.saturating_sub(self.offset);
        buffer[..count].copy_from_slice(&self.data[self.offset..end]);
        self.offset = end;
        Ok(count)
    }
}

fn chunked(data: &[u8], chunk: usize) -> Chunked {
    Chunked {
        data: data.to_vec(),
        offset: 0,
        chunk,
    }
}

#[test]
fn reports_progress_after_each_chunk_and_keeps_the_body() {
    let url = Url::parse("https://example.com/a").unwrap();
    let mut reader = chunked(b"0123456789abcdef", 5);
    let mut output = Vec::new();
    let mut seen = Vec::new();
    let written = copy_with_progress(
        &mut reader,
        &mut output,
        Path::new("part.bin"),
        &url,
        Some(16),
        &mut |progress| seen.push(progress),
        None,
    )
    .unwrap();
    assert_eq!(written, 16);
    assert_eq!(output, b"0123456789abcdef");
    assert_eq!(
        seen.iter()
            .map(|progress| progress.written)
            .collect::<Vec<_>>(),
        vec![5, 10, 15, 16]
    );
    assert!(seen.iter().all(|progress| progress.total == Some(16)));
}

#[test]
fn cancelled_download_stops_before_next_chunk() {
    let url = Url::parse("https://example.com/a").unwrap();
    let mut reader = chunked(b"abcd", 2);
    let mut output = Vec::new();
    let cancelled = std::sync::atomic::AtomicBool::new(false);
    let result = copy_with_progress(
        &mut reader,
        &mut output,
        Path::new("part.bin"),
        &url,
        None,
        &mut |_| {
            cancelled.store(true, Ordering::Relaxed);
        },
        Some(&cancelled),
    );
    assert!(result.is_err());
    assert_eq!(output, b"ab");
}

#[test]
fn reports_no_total_when_content_length_is_missing() {
    let url = Url::parse("https://example.com/a").unwrap();
    let mut reader = chunked(b"abcd", 2);
    let mut output = Vec::new();
    let mut totals = Vec::new();
    copy_with_progress(
        &mut reader,
        &mut output,
        Path::new("part.bin"),
        &url,
        None,
        &mut |progress| totals.push(progress.total),
        None,
    )
    .unwrap();
    assert_eq!(totals, vec![None, None]);
    assert_eq!(output, b"abcd");
}

#[test]
fn write_errors_report_local_io_not_network_read() {
    struct FailingWriter;
    impl Write for FailingWriter {
        fn write(&mut self, _: &[u8]) -> io::Result<usize> {
            Err(io::Error::new(io::ErrorKind::StorageFull, "disk full"))
        }
        fn flush(&mut self) -> io::Result<()> {
            Ok(())
        }
    }
    let url = Url::parse("https://example.com/a").unwrap();
    let mut reader = chunked(b"abcd", 2);
    let err = copy_with_progress(
        &mut reader,
        &mut FailingWriter,
        Path::new("/tmp/part.bin"),
        &url,
        Some(4),
        &mut |_| {},
        None,
    )
    .unwrap_err();
    assert!(matches!(
        err,
        NetworkError::Io { ref path, ref source }
            if path == Path::new("/tmp/part.bin") && source.kind() == io::ErrorKind::StorageFull
    ));
}

#[test]
fn progress_downloads_keep_the_destination_and_url_checks() {
    let directory = crate::test_support::temp_dir("network-progress-checks");
    let destination = directory.join("archive.zip");
    fs::write(&destination, b"old").unwrap();
    let network = Network::new().unwrap();
    let mut calls = 0;
    let error = network
        .download_with_progress(
            "https://example.com/archive.zip",
            &destination,
            1024,
            &mut |_| calls += 1,
        )
        .unwrap_err();
    assert!(matches!(error, NetworkError::DestinationExists(ref path) if path == &destination));
    assert_eq!(calls, 0);
    let missing = directory.join("missing.zip");
    let error = network
        .download_with_progress("not a url", &missing, 1024, &mut |_| calls += 1)
        .unwrap_err();
    assert!(matches!(error, NetworkError::InvalidUrl(_)));
    assert!(!missing.exists());
    assert_eq!(fs::read(&destination).unwrap(), b"old");
    fs::remove_dir_all(directory).unwrap();
}

#[test]
fn downloads_without_a_callback_keep_the_old_checks() {
    let directory = crate::test_support::temp_dir("network-legacy-checks");
    let destination = directory.join("archive.zip");
    let network = Network::new().unwrap();
    let error = network
        .download("http://example.com/a", &destination, 1024)
        .unwrap_err();
    assert!(matches!(error, NetworkError::InsecureUrl(_)));
    assert!(!destination.exists());
    assert_eq!(fs::read_dir(&directory).unwrap().count(), 0);
    fs::remove_dir_all(directory).unwrap();
}
