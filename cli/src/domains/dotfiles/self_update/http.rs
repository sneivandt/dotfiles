//! HTTP plumbing for self-update downloads and SHA-256 checksum verification.

use std::io::{Read, Seek as _, Write as _};

use anyhow::{Context as _, Result, bail};
use sha2::{Digest, Sha256};

use super::{REPO, SelfUpdateCancelled};
use crate::infra::cancellation::CancellationToken;

/// Number of attempts made for a single GET before the failure is reported.
const MAX_GET_ATTEMPTS: u32 = 3;
const MAX_CHECKSUM_BYTES: usize = 64 * 1024;
const MAX_BINARY_BYTES: u64 = 128 * 1024 * 1024;

#[derive(Debug, thiserror::Error)]
#[error("{0:#}")]
struct RetryableTransportError(#[source] anyhow::Error);

struct TransportReader<'a>(&'a mut dyn Read);

impl Read for TransportReader<'_> {
    fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
        self.0.read(buffer).map_err(|error| {
            if is_transient_io_error(&error) {
                std::io::Error::other(RetryableTransportError(error.into()))
            } else {
                error
            }
        })
    }
}

/// Trait for making HTTP GET requests, enabling test injection.
///
/// Production code uses [`UreqClient`]; tests inject a mock that returns
/// predetermined responses without touching the network.
pub(super) trait HttpClient: std::fmt::Debug + Send + Sync {
    /// Perform an HTTP GET request and return an owned response-body reader.
    ///
    /// # Errors
    ///
    /// Returns an error on network failures, non-success status codes, or
    /// response-body read errors.
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Box<dyn Read>>;
}

use crate::infra::github::UreqClient;

impl HttpClient for UreqClient {
    fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Box<dyn Read>> {
        self.reader(url, headers)
    }
}

/// Build the default HTTP client used by the self-update subsystem.
pub(super) fn default_http_client() -> UreqClient {
    UreqClient::new(std::time::Duration::from_secs(120))
}

/// Perform a GET, retrying transient network and server failures.
///
/// Self-update runs unattended before mutating commands, so a single
/// dropped connection should not fail the run when a retry would succeed.
/// Permanent failures (404, checksum host misconfiguration, TLS errors) are
/// returned on the first attempt so genuine problems stay fast and visible.
fn get_with_retry<T>(
    client: &dyn HttpClient,
    url: &str,
    headers: &[(&str, &str)],
    token: &CancellationToken,
    mut read_body: impl FnMut(&mut dyn Read) -> Result<T>,
) -> Result<T> {
    let mut attempt = 1_u32;
    loop {
        if token.is_cancelled() {
            return Err(SelfUpdateCancelled.into());
        }
        match client
            .get(url, headers)
            .map_err(|error| {
                if is_transient_http_error(&error) {
                    RetryableTransportError(error).into()
                } else {
                    error
                }
            })
            .and_then(|mut reader| {
                read_body(&mut TransportReader(&mut *reader))
                    .with_context(|| format!("reading response from {url}"))
            }) {
            Ok(body) => return Ok(body),
            Err(_) if token.is_cancelled() => return Err(SelfUpdateCancelled.into()),
            Err(error) if attempt < MAX_GET_ATTEMPTS && is_retryable_transport_failure(&error) => {
                tracing::warn!(
                    "transient failure for GET {url} (attempt {attempt}/{MAX_GET_ATTEMPTS}), retrying: {error:#}"
                );
                if !token.sleep(retry_delay(attempt)) {
                    return Err(SelfUpdateCancelled.into());
                }
                attempt = attempt.saturating_add(1);
            }
            Err(error) => return Err(error),
        }
    }
}

fn read_limited(reader: &mut dyn Read, limit: usize) -> Result<Vec<u8>> {
    let mut bytes = Vec::new();
    reader
        .take(u64::try_from(limit)?.saturating_add(1))
        .read_to_end(&mut bytes)?;
    anyhow::ensure!(
        bytes.len() <= limit,
        "HTTP response exceeds the {limit}-byte limit"
    );
    Ok(bytes)
}

/// Report whether `error` describes a condition worth retrying.
fn is_transient_http_error(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause
            .downcast_ref::<ureq::Error>()
            .is_some_and(is_transient_ureq_error)
            || cause
                .downcast_ref::<std::io::Error>()
                .is_some_and(is_transient_io_error)
    })
}

fn is_transient_ureq_error(error: &ureq::Error) -> bool {
    if let ureq::Error::Io(io_error) = error {
        return is_transient_io_error(io_error);
    }
    matches!(
        error,
        ureq::Error::StatusCode(408 | 425 | 500 | 502 | 503 | 504)
            | ureq::Error::HostNotFound
            | ureq::Error::Timeout(_)
            | ureq::Error::ConnectionFailed
    )
}

fn is_transient_io_error(error: &std::io::Error) -> bool {
    matches!(
        error.kind(),
        std::io::ErrorKind::BrokenPipe
            | std::io::ErrorKind::ConnectionAborted
            | std::io::ErrorKind::ConnectionRefused
            | std::io::ErrorKind::ConnectionReset
            | std::io::ErrorKind::TimedOut
            | std::io::ErrorKind::UnexpectedEof
            | std::io::ErrorKind::NetworkUnreachable
            | std::io::ErrorKind::HostUnreachable
    ) || error
        .get_ref()
        .and_then(|inner| inner.downcast_ref::<ureq::Error>())
        .is_some_and(is_transient_ureq_error)
}

fn is_retryable_transport_failure(error: &anyhow::Error) -> bool {
    error.chain().any(|cause| {
        cause.is::<RetryableTransportError>()
            || cause
                .downcast_ref::<std::io::Error>()
                .is_some_and(|io_error| {
                    io_error.get_ref().is_some_and(
                        <dyn std::error::Error + Send + Sync>::is::<RetryableTransportError>,
                    )
                })
    })
}

#[cfg(not(test))]
fn retry_delay(attempt: u32) -> std::time::Duration {
    std::time::Duration::from_secs(u64::from(attempt))
}

#[cfg(test)]
const fn retry_delay(_attempt: u32) -> std::time::Duration {
    std::time::Duration::ZERO
}

/// Stream a release asset into its staging file and return its SHA-256 digest.
///
/// A retry restarts both the file and the hash, including after a partial body.
pub(super) fn download_to_file(
    client: &dyn HttpClient,
    url: &str,
    file: &mut std::fs::File,
    token: &CancellationToken,
) -> Result<String> {
    download_to_file_with_limit(client, url, file, MAX_BINARY_BYTES, token)
}

fn download_to_file_with_limit(
    client: &dyn HttpClient,
    url: &str,
    file: &mut std::fs::File,
    limit: u64,
    token: &CancellationToken,
) -> Result<String> {
    get_with_retry(
        client,
        url,
        &[("User-Agent", "dotfiles-cli")],
        token,
        |reader| {
            file.set_len(0).context("clearing staged download")?;
            file.rewind().context("rewinding staged download")?;
            let mut hasher = Sha256::new();
            let mut reader = reader.take(limit.saturating_add(1));
            let mut downloaded = 0_u64;
            let mut buffer = vec![0_u8; 64 * 1024].into_boxed_slice();
            loop {
                if token.is_cancelled() {
                    return Err(SelfUpdateCancelled.into());
                }
                let count = match reader.read(&mut buffer) {
                    Ok(0) => break,
                    Ok(count) => count,
                    Err(error) if error.kind() == std::io::ErrorKind::Interrupted => continue,
                    Err(error) => return Err(error.into()),
                };
                let bytes = buffer.split_at(count).0;
                downloaded += u64::try_from(count)?;
                anyhow::ensure!(
                    downloaded <= limit,
                    "binary HTTP response exceeds the {limit}-byte limit"
                );
                file.write_all(bytes).context("writing staged download")?;
                hasher.update(bytes);
            }
            file.flush().context("flushing staged download")?;
            Ok(super::hex_encode(&hasher.finalize()))
        },
    )
    .with_context(|| format!("downloading {url}"))
}

/// Fetch and validate the expected SHA-256 checksum for a release asset.
pub(super) fn expected_checksum(
    client: &dyn HttpClient,
    tag: &str,
    asset: &str,
    token: &CancellationToken,
) -> Result<String> {
    let url = format!("https://github.com/{REPO}/releases/download/{tag}/checksums.sha256");
    let checksums = get_with_retry(
        client,
        &url,
        &[("User-Agent", "dotfiles-cli")],
        token,
        |reader| read_limited(reader, MAX_CHECKSUM_BYTES),
    )
    .context("downloading checksums file")?;
    let checksums_str = std::str::from_utf8(&checksums).context("decoding checksums file")?;

    let mut matches = checksums_str.lines().filter_map(|line| {
        let mut parts = line.split_whitespace();
        let hash = parts.next()?;
        let parsed_name = parts.collect::<Vec<_>>().join(" ");
        let stripped_name = parsed_name.strip_prefix('*').unwrap_or(&parsed_name);
        (stripped_name == asset).then(|| hash.to_string())
    });
    let expected = matches
        .next()
        .ok_or_else(|| anyhow::anyhow!("checksum not found for {asset}"))?;
    anyhow::ensure!(
        matches.next().is_none(),
        "duplicate checksum entry for {asset}"
    );

    if expected.len() != 64 || !expected.chars().all(|c| c.is_ascii_hexdigit()) {
        bail!("invalid checksum format for {asset}: expected 64 hex chars, got '{expected}'");
    }

    Ok(expected)
}

// ---------------------------------------------------------------------------
// Test-only mock and unit tests.
// ---------------------------------------------------------------------------

#[cfg(test)]
pub(super) mod test_support {
    use super::*;

    /// A mock HTTP client that returns pre-configured responses from a FIFO queue.
    #[derive(Debug)]
    pub(crate) struct MockHttpClient {
        responses: std::sync::Mutex<std::collections::VecDeque<Result<Vec<u8>>>>,
        requests: std::sync::Mutex<Vec<Vec<(String, String)>>>,
        urls: std::sync::Mutex<Vec<String>>,
    }

    impl MockHttpClient {
        /// Create a client that returns the given responses in order.
        pub(crate) fn new(responses: Vec<Result<Vec<u8>>>) -> Self {
            Self {
                responses: std::sync::Mutex::new(responses.into()),
                requests: std::sync::Mutex::new(Vec::new()),
                urls: std::sync::Mutex::new(Vec::new()),
            }
        }

        pub(crate) fn request_headers(&self) -> Vec<Vec<(String, String)>> {
            self.requests.lock().expect("mutex poisoned").clone()
        }

        pub(crate) fn request_urls(&self) -> Vec<String> {
            self.urls.lock().expect("mutex poisoned").clone()
        }
    }

    impl HttpClient for MockHttpClient {
        fn get(&self, url: &str, headers: &[(&str, &str)]) -> Result<Box<dyn Read>> {
            self.urls
                .lock()
                .expect("mutex poisoned")
                .push(url.to_string());
            self.requests.lock().expect("mutex poisoned").push(
                headers
                    .iter()
                    .map(|(name, value)| ((*name).to_string(), (*value).to_string()))
                    .collect(),
            );
            self.responses
                .lock()
                .expect("mutex poisoned")
                .pop_front()
                .unwrap_or_else(|| bail!("no more mock responses"))
                .map(|bytes| -> Box<dyn Read> { Box::new(std::io::Cursor::new(bytes)) })
        }
    }
}

#[cfg(test)]
mod tests {
    use super::test_support::MockHttpClient;
    use super::*;

    #[test]
    fn default_binary_limit_is_128_mib_for_streamed_assets() {
        #[derive(Debug)]
        struct SizedClient(u64);
        impl HttpClient for SizedClient {
            fn get(&self, _: &str, _: &[(&str, &str)]) -> Result<Box<dyn Read>> {
                Ok(Box::new(std::io::repeat(0).take(self.0)))
            }
        }
        let expected_limit = 128_u64 * 1024 * 1024;
        for length in [expected_limit, expected_limit + 1] {
            let mut file = tempfile::NamedTempFile::new().unwrap();
            let result = download_to_file(
                &SizedClient(length),
                "https://example.invalid/asset",
                file.as_file_mut(),
                &CancellationToken::new(),
            );
            assert_eq!(result.is_ok(), length == expected_limit, "length={length}");
            assert_eq!(file.as_file().metadata().unwrap().len(), expected_limit);
        }
    }

    #[test]
    fn binary_limit_accepts_exact_size_and_rejects_oversized_streams_without_retry() {
        for length in [0, 15, 16, 17, 32] {
            let client = MockHttpClient::new(vec![Ok(vec![b'x'; length])]);
            let mut file = tempfile::NamedTempFile::new().unwrap();
            let result = download_to_file_with_limit(
                &client,
                "https://example.invalid/asset",
                file.as_file_mut(),
                16,
                &CancellationToken::new(),
            );
            assert_eq!(result.is_ok(), length <= 16, "length={length}");
            assert!(file.as_file().metadata().unwrap().len() <= 16);
            assert_eq!(client.request_urls().len(), 1);
        }
    }

    #[test]
    fn local_failures_and_network_words_are_not_transport_retries() {
        for error in [
            std::io::Error::new(
                std::io::ErrorKind::PermissionDenied,
                "/home/dns/staging: timed out",
            ),
            std::io::Error::from(std::io::ErrorKind::ConnectionReset),
        ] {
            let client = MockHttpClient::new(vec![Ok(b"body".to_vec())]);
            let result: Result<()> = get_with_retry(
                &client,
                "https://example.invalid/asset",
                &[],
                &CancellationToken::new(),
                |_| Err(std::io::Error::new(error.kind(), error.to_string()).into()),
            );
            assert!(result.is_err());
            assert_eq!(client.request_urls().len(), 1);
        }
        let client = MockHttpClient::new(vec![Err(anyhow::anyhow!("dns: connection reset"))]);
        assert!(download_bytes(&client, "https://example.invalid/asset").is_err());
        assert_eq!(client.request_urls().len(), 1);
    }
    fn download_bytes(client: &dyn HttpClient, url: &str) -> Result<Vec<u8>> {
        let mut file = tempfile::NamedTempFile::new()?;
        let digest = download_to_file(client, url, file.as_file_mut(), &CancellationToken::new())?;
        let bytes = std::fs::read(file.path())?;
        assert_eq!(digest, super::super::hex_encode(&Sha256::digest(&bytes)));
        Ok(bytes)
    }

    fn verify_checksum(
        client: &dyn HttpClient,
        tag: &str,
        asset: &str,
        bytes: &[u8],
    ) -> Result<()> {
        let expected = expected_checksum(client, tag, asset, &CancellationToken::new())?;
        let actual = super::super::hex_encode(&Sha256::digest(bytes));
        anyhow::ensure!(
            actual.eq_ignore_ascii_case(&expected),
            "checksum mismatch for {asset}: expected {expected}, got {actual}"
        );
        Ok(())
    }

    #[test]
    fn metadata_limits_accept_the_boundary_and_stop_at_one_extra_byte() {
        assert_eq!(MAX_CHECKSUM_BYTES, 65_536);
        for limit in [MAX_CHECKSUM_BYTES] {
            for length in [0, limit - 1, limit, limit + 1, limit * 2] {
                let mut reader = std::io::Cursor::new(vec![b'x'; length]);
                let result = read_limited(&mut reader, limit);
                assert_eq!(result.is_ok(), length <= limit, "{length}, limit={limit}");
                assert_eq!(
                    reader.position(),
                    u64::try_from(length.min(limit + 1)).unwrap()
                );
                if let Ok(bytes) = result {
                    assert_eq!(bytes.len(), length);
                }
            }
        }
    }

    #[test]
    fn expected_checksum_rejects_duplicate_entries_for_same_asset() {
        let first = "a".repeat(64);
        let second = "b".repeat(64);
        for body in [
            format!("{first}  asset\n{second}  asset\n"),
            format!("{first}  asset\n{first}  *asset\n"),
        ] {
            let client = MockHttpClient::new(vec![Ok(body.into_bytes())]);
            let err =
                expected_checksum(&client, "v1", "asset", &CancellationToken::new()).unwrap_err();
            assert!(
                format!("{err:#}").contains("duplicate checksum entry"),
                "expected duplicate rejection, got: {err:#}"
            );
        }
    }

    #[test]
    fn expected_checksum_rejects_wrong_length_or_non_hex_digests() {
        let short_hex = "a".repeat(32);
        let non_hex_64 = "g".repeat(64);
        for bad in [&short_hex, &non_hex_64] {
            let body = format!("{bad}  asset\n").into_bytes();
            let client = MockHttpClient::new(vec![Ok(body)]);
            let err =
                expected_checksum(&client, "v1", "asset", &CancellationToken::new()).unwrap_err();
            assert!(
                format!("{err:#}").contains("invalid checksum format"),
                "bad={bad}: {err:#}"
            );
        }
    }

    #[test]
    fn oversized_metadata_fails_without_retrying_or_parsing_a_prefix() {
        let checksum_client = MockHttpClient::new(vec![Ok(vec![b' '; MAX_CHECKSUM_BYTES + 1])]);
        let checksum_error =
            verify_checksum(&checksum_client, "v1", "asset", b"bytes").unwrap_err();
        assert!(format!("{checksum_error:#}").contains("65536-byte limit"));
        assert_eq!(checksum_client.request_urls().len(), 1);
    }

    #[test]
    fn a_partial_body_retry_restarts_the_file_and_hash() {
        use std::sync::atomic::{AtomicUsize, Ordering};
        struct BrokenBody {
            remaining: usize,
            failed: bool,
        }
        impl Read for BrokenBody {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                assert!(buffer.len() <= 65_536, "downloads must use bounded chunks");
                if self.remaining == 0 {
                    assert!(!self.failed, "a terminal body error must not be read again");
                    self.failed = true;
                    return Err(std::io::Error::new(
                        std::io::ErrorKind::ConnectionReset,
                        "connection reset",
                    ));
                }
                let count = self.remaining.min(buffer.len());
                buffer.split_at_mut(count).0.fill(b'x');
                self.remaining -= count;
                Ok(count)
            }
        }
        struct InterruptedBody {
            remaining: std::io::Cursor<&'static [u8]>,
            interrupted: bool,
        }
        impl Read for InterruptedBody {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                if self.remaining.position() > 0 && !self.interrupted {
                    self.interrupted = true;
                    return Err(std::io::ErrorKind::Interrupted.into());
                }
                let count = buffer.len().min(2);
                self.remaining.read(buffer.split_at_mut(count).0)
            }
        }
        #[derive(Debug)]
        struct PartialClient {
            attempts: AtomicUsize,
        }
        impl HttpClient for PartialClient {
            fn get(&self, _: &str, _: &[(&str, &str)]) -> Result<Box<dyn Read>> {
                if self.attempts.fetch_add(1, Ordering::Relaxed) == 0 {
                    Ok(Box::new(BrokenBody {
                        remaining: 128 * 1024,
                        failed: false,
                    }))
                } else {
                    Ok(Box::new(InterruptedBody {
                        remaining: std::io::Cursor::new(b"complete"),
                        interrupted: false,
                    }))
                }
            }
        }
        let client = PartialClient {
            attempts: AtomicUsize::new(0),
        };
        assert_eq!(
            download_bytes(&client, "https://example.invalid/asset").unwrap(),
            b"complete"
        );
        assert_eq!(client.attempts.load(Ordering::Relaxed), 2);
    }

    #[test]
    fn download_bytes_returns_response_body() {
        let client = MockHttpClient::new(vec![Ok(b"binary data".to_vec())]);
        let result = download_bytes(&client, "https://example.com/file").unwrap();
        assert_eq!(result, b"binary data");
        assert_eq!(client.request_urls(), ["https://example.com/file"]);
        assert!(
            client
                .request_headers()
                .iter()
                .flatten()
                .all(|(name, _)| name != "Authorization"),
            "release asset downloads must not receive API credentials"
        );
    }

    #[test]
    fn download_bytes_propagates_error() {
        let client = MockHttpClient::new(vec![Err(anyhow::anyhow!("timeout"))]);
        let result = download_bytes(&client, "https://example.com/file");
        assert!(result.is_err());
    }

    #[test]
    fn download_bytes_retries_transient_failure_then_succeeds() {
        let client = MockHttpClient::new(vec![
            Err(std::io::Error::from(std::io::ErrorKind::ConnectionReset).into()),
            Ok(b"binary data".to_vec()),
        ]);
        let result = download_bytes(&client, "https://example.com/file").unwrap();
        assert_eq!(
            result, b"binary data",
            "a retried download should return the successful response body"
        );
        assert_eq!(client.request_urls(), ["https://example.com/file"; 2]);
    }

    #[test]
    fn download_bytes_gives_up_after_the_attempt_limit() {
        let responses = (0..MAX_GET_ATTEMPTS)
            .map(|_| Err(ureq::Error::StatusCode(503).into()))
            .collect();
        let client = MockHttpClient::new(responses);
        let error = download_bytes(&client, "https://example.com/file").unwrap_err();
        let msg = format!("{error:#}");
        assert!(
            msg.contains("503"),
            "the final transient failure should be reported, got: {msg}"
        );
        assert_eq!(
            client.request_urls(),
            vec!["https://example.com/file"; usize::try_from(MAX_GET_ATTEMPTS).unwrap()]
        );
    }

    #[test]
    fn download_bytes_does_not_retry_permanent_failures() {
        let client = MockHttpClient::new(vec![
            Err(ureq::Error::StatusCode(404).into()),
            Ok(b"never reached".to_vec()),
        ]);
        let error = download_bytes(&client, "https://example.com/file").unwrap_err();
        let msg = format!("{error:#}");
        assert!(
            msg.contains("404"),
            "a permanent failure should surface immediately, got: {msg}"
        );
        assert_eq!(client.request_urls(), ["https://example.com/file"]);
    }

    #[test]
    fn verify_checksum_succeeds_with_matching_hash() {
        let data = b"hello world";
        let mut hasher = Sha256::new();
        hasher.update(data);
        let hash = super::super::hex_encode(&hasher.finalize());

        let checksums = format!("{hash}  test-asset\n");
        let client = MockHttpClient::new(vec![Ok(checksums.into_bytes())]);

        verify_checksum(&client, "v1.0.0", "test-asset", data).unwrap();
        assert_eq!(
            client.request_urls(),
            [format!(
                "https://github.com/{REPO}/releases/download/v1.0.0/checksums.sha256"
            )]
        );
    }

    #[test]
    fn verify_checksum_fails_with_wrong_hash() {
        let checksums =
            "deadbeef0123456789abcdef0123456789abcdef0123456789abcdef01234567  test-asset\n";
        let client = MockHttpClient::new(vec![Ok(checksums.as_bytes().to_vec())]);

        let result = verify_checksum(&client, "v1.0.0", "test-asset", b"hello");
        assert!(result.is_err());
        let msg = format!("{:#}", result.unwrap_err());
        assert!(
            msg.contains("checksum mismatch"),
            "expected 'checksum mismatch' in: {msg}"
        );
    }

    #[test]
    fn verify_checksum_fails_when_asset_not_in_checksums() {
        let checksums = "abc123  other-asset\n";
        let client = MockHttpClient::new(vec![Ok(checksums.as_bytes().to_vec())]);

        let result = verify_checksum(&client, "v1.0.0", "missing-asset", b"data");
        assert!(result.is_err());
        let msg = format!("{:#}", result.unwrap_err());
        assert!(
            msg.contains("checksum not found"),
            "expected 'checksum not found' in: {msg}"
        );
    }

    #[test]
    fn verify_checksum_succeeds_when_asset_name_contains_spaces() {
        let data = b"hello world";
        let mut hasher = Sha256::new();
        hasher.update(data);
        let hash = super::super::hex_encode(&hasher.finalize());

        let checksums = format!("{hash}  release build/test asset\n");
        let client = MockHttpClient::new(vec![Ok(checksums.into_bytes())]);

        verify_checksum(&client, "v1.0.0", "release build/test asset", data).unwrap();
    }

    #[test]
    fn verify_checksum_succeeds_with_uppercase_hash() {
        let data = b"hello world";
        let mut hasher = Sha256::new();
        hasher.update(data);
        let hash = super::super::hex_encode_upper(&hasher.finalize());

        let checksums = format!("{hash}  test-asset\n");
        let client = MockHttpClient::new(vec![Ok(checksums.into_bytes())]);

        verify_checksum(&client, "v1.0.0", "test-asset", data).unwrap();
    }

    #[test]
    fn verify_checksum_fails_with_malformed_hash() {
        let checksums = "tooshort  test-asset\n";
        let client = MockHttpClient::new(vec![Ok(checksums.as_bytes().to_vec())]);

        let result = verify_checksum(&client, "v1.0.0", "test-asset", b"data");
        assert!(result.is_err());
        let msg = format!("{:#}", result.unwrap_err());
        assert!(
            msg.contains("invalid checksum format"),
            "expected 'invalid checksum format' in: {msg}"
        );
    }

    #[test]
    fn verify_checksum_accepts_binary_mode_asterisk_prefix() {
        let data = b"binary payload";
        let hash = super::super::hex_encode(&Sha256::digest(data));
        let checksums = format!("{hash} *test-asset\n");
        let client = MockHttpClient::new(vec![Ok(checksums.into_bytes())]);

        verify_checksum(&client, "v1.0.0", "test-asset", data).unwrap();
    }

    #[test]
    fn transient_ureq_and_io_error_classification_covers_all_retryable_kinds() {
        for status in [408, 425, 500, 502, 503, 504] {
            assert!(
                is_transient_ureq_error(&ureq::Error::StatusCode(status)),
                "HTTP {status} must be transient"
            );
        }
        for status in [400, 401, 403, 404, 429] {
            assert!(
                !is_transient_ureq_error(&ureq::Error::StatusCode(status)),
                "HTTP {status} must not be transient"
            );
        }
        for transient in [
            ureq::Error::HostNotFound,
            ureq::Error::Timeout(ureq::Timeout::Global),
            ureq::Error::ConnectionFailed,
            ureq::Error::Io(std::io::Error::from(std::io::ErrorKind::ConnectionReset)),
        ] {
            assert!(
                is_transient_ureq_error(&transient),
                "{transient:?} must be transient"
            );
        }
        assert!(!is_transient_ureq_error(&ureq::Error::Io(
            std::io::Error::from(std::io::ErrorKind::PermissionDenied),
        )));

        for kind in [
            std::io::ErrorKind::BrokenPipe,
            std::io::ErrorKind::ConnectionAborted,
            std::io::ErrorKind::ConnectionRefused,
            std::io::ErrorKind::ConnectionReset,
            std::io::ErrorKind::TimedOut,
            std::io::ErrorKind::UnexpectedEof,
            std::io::ErrorKind::NetworkUnreachable,
            std::io::ErrorKind::HostUnreachable,
        ] {
            assert!(
                is_transient_io_error(&std::io::Error::from(kind)),
                "{kind:?} must be transient"
            );
        }
        for kind in [
            std::io::ErrorKind::NotFound,
            std::io::ErrorKind::PermissionDenied,
            std::io::ErrorKind::InvalidData,
        ] {
            assert!(
                !is_transient_io_error(&std::io::Error::from(kind)),
                "{kind:?} must not be transient"
            );
        }
        assert!(is_transient_io_error(&std::io::Error::other(
            ureq::Error::StatusCode(502),
        )));
        assert!(!is_transient_io_error(&std::io::Error::other(
            ureq::Error::StatusCode(404),
        )));
    }

    #[test]
    fn cancellation_aborts_streaming_download_without_retrying() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        struct CancellingBody {
            token: CancellationToken,
            reads: usize,
        }
        impl Read for CancellingBody {
            fn read(&mut self, buffer: &mut [u8]) -> std::io::Result<usize> {
                self.reads += 1;
                if self.reads == 1 {
                    self.token.cancel();
                    buffer[0] = b'a';
                    return Ok(1);
                }
                panic!("download loop must stop reading once cancelled");
            }
        }
        #[derive(Debug)]
        struct CancellingClient {
            token: CancellationToken,
            attempts: AtomicUsize,
        }
        impl HttpClient for CancellingClient {
            fn get(&self, _: &str, _: &[(&str, &str)]) -> Result<Box<dyn Read>> {
                self.attempts.fetch_add(1, Ordering::SeqCst);
                Ok(Box::new(CancellingBody {
                    token: self.token.clone(),
                    reads: 0,
                }))
            }
        }

        let token = CancellationToken::new();
        let client = CancellingClient {
            token: token.clone(),
            attempts: AtomicUsize::new(0),
        };
        let mut file = tempfile::NamedTempFile::new().unwrap();
        let stream_err = download_to_file(
            &client,
            "https://example.invalid/asset",
            file.as_file_mut(),
            &token,
        )
        .unwrap_err();
        assert!(
            stream_err
                .chain()
                .any(<dyn std::error::Error + 'static>::is::<SelfUpdateCancelled>),
            "{stream_err:#}"
        );
        assert_eq!(client.attempts.load(Ordering::SeqCst), 1);

        // Pre-cancelled token skips GET altogether.
        let skipped = MockHttpClient::new(vec![Ok(b"unused".to_vec())]);
        let pre_err = expected_checksum(&skipped, "v1", "asset", &token).unwrap_err();
        assert!(
            pre_err
                .chain()
                .any(<dyn std::error::Error + 'static>::is::<SelfUpdateCancelled>),
            "{pre_err:#}"
        );
        assert!(skipped.request_urls().is_empty());
    }

    #[test]
    fn cancellation_during_failed_request_reports_cancellation_without_retrying() {
        use std::sync::atomic::{AtomicUsize, Ordering};

        #[derive(Debug)]
        struct CancellingErrorClient {
            token: CancellationToken,
            status: u16,
            attempts: AtomicUsize,
        }
        impl HttpClient for CancellingErrorClient {
            fn get(&self, _: &str, _: &[(&str, &str)]) -> Result<Box<dyn Read>> {
                self.attempts.fetch_add(1, Ordering::SeqCst);
                self.token.cancel();
                Err(ureq::Error::StatusCode(self.status).into())
            }
        }

        for status in [404, 503] {
            let token = CancellationToken::new();
            let client = CancellingErrorClient {
                token: token.clone(),
                status,
                attempts: AtomicUsize::new(0),
            };
            let err = expected_checksum(&client, "v1", "asset", &token).unwrap_err();
            assert!(
                err.chain()
                    .any(<dyn std::error::Error + 'static>::is::<SelfUpdateCancelled>),
                "status={status}: {err:#}"
            );
            assert_eq!(client.attempts.load(Ordering::SeqCst), 1, "status={status}");
        }
    }
}
