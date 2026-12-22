//! HTTPS downloads with streaming SHA-256 verification.
//!
//! Only `https://` URLs are accepted, also after redirects. Files are written
//! to `<dest>.part` and renamed only after the size and checksum match, so a
//! failed download never leaves a file that looks complete.

use runtime_core::{Error, Progress, ProgressEvent, Result, Stage};
use sha2::{Digest, Sha256};
use std::fs::{self, File};
use std::io::{Read, Write};
use std::path::{Path, PathBuf};
use std::time::{Duration, Instant};

const MAX_TEXT_BYTES: u64 = 4 * 1024 * 1024;

/// Options for [`download_to_file`].
#[derive(Debug, Clone, Default)]
pub struct DownloadOptions {
    /// Expected lower-case hex SHA-256. The download fails if it differs.
    pub expected_sha256: Option<String>,
    /// Expected size in bytes, checked before and after the download.
    pub expected_size: Option<u64>,
    /// Hard limit for the download. Defaults to 2 GiB.
    pub max_bytes: Option<u64>,
}

/// Result of a verified download.
#[derive(Debug, Clone)]
pub struct DownloadedFile {
    pub path: PathBuf,
    pub size: u64,
    pub sha256: String,
}

fn agent() -> ureq::Agent {
    ureq::AgentBuilder::new()
        .timeout_connect(Duration::from_secs(30))
        .timeout_read(Duration::from_secs(120))
        .user_agent(concat!("material-linux/", env!("CARGO_PKG_VERSION")))
        .build()
}

fn require_https(url: &str) -> Result<()> {
    if url.starts_with("https://") {
        Ok(())
    } else {
        Err(Error::Unsupported(format!(
            "only https URLs are allowed, got: {url}"
        )))
    }
}

fn check_final_url(url: &str) -> Result<()> {
    require_https(url)?;
    Ok(())
}

/// Download `url` to `dest` and verify it.
///
/// If `dest` already exists and matches the expected checksum, the download is
/// skipped.
pub fn download_to_file(
    url: &str,
    dest: &Path,
    options: &DownloadOptions,
    progress: &dyn Progress,
) -> Result<DownloadedFile> {
    require_https(url)?;
    let max_bytes = options.max_bytes.unwrap_or(2 * 1024 * 1024 * 1024);

    if let Some(expected) = &options.expected_sha256 {
        if dest.is_file() {
            let (actual, size) = runtime_core::hash::sha256_file(dest, |_| {})?;
            if actual.eq_ignore_ascii_case(expected) {
                progress.report(ProgressEvent::new(
                    Stage::Verify,
                    size,
                    Some(size),
                    "using cached download",
                ));
                return Ok(DownloadedFile {
                    path: dest.to_path_buf(),
                    size,
                    sha256: actual,
                });
            }
        }
    }

    if let Some(parent) = dest.parent() {
        fs::create_dir_all(parent)?;
    }
    let part = part_path(dest);
    let _ = fs::remove_file(&part);

    progress.report(ProgressEvent::new(
        Stage::Download,
        0,
        options.expected_size,
        format!("connecting to {url}"),
    ));

    let response = agent()
        .get(url)
        .call()
        .map_err(|e| Error::Http(format!("GET {url} failed: {e}")))?;
    check_final_url(response.get_url())?;

    let declared_size = response
        .header("content-length")
        .and_then(|v| v.trim().parse::<u64>().ok());
    if let (Some(declared), Some(expected)) = (declared_size, options.expected_size) {
        if declared != expected {
            return Err(Error::SizeMismatch {
                artifact: url.to_string(),
                expected,
                actual: declared,
            });
        }
    }
    if let Some(declared) = declared_size {
        if declared > max_bytes {
            return Err(Error::Http(format!(
                "refusing download of {declared} bytes from {url}: limit is {max_bytes}"
            )));
        }
    }

    let total = options.expected_size.or(declared_size);
    let mut reader = response.into_reader();
    let mut file = File::create(&part)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 128 * 1024];
    let mut done: u64 = 0;
    let mut last_report = Instant::now() - Duration::from_secs(1);

    loop {
        if progress.is_cancelled() {
            drop(file);
            let _ = fs::remove_file(&part);
            return Err(Error::Canceled);
        }
        let n = reader
            .read(&mut buf)
            .map_err(|e| Error::Http(format!("reading {url} failed: {e}")))?;
        if n == 0 {
            break;
        }
        done += n as u64;
        if done > max_bytes {
            drop(file);
            let _ = fs::remove_file(&part);
            return Err(Error::Http(format!(
                "download from {url} exceeded the limit of {max_bytes} bytes"
            )));
        }
        hasher.update(&buf[..n]);
        file.write_all(&buf[..n])?;
        if last_report.elapsed() >= Duration::from_millis(250) {
            progress.report(ProgressEvent::new(Stage::Download, done, total, "downloading"));
            last_report = Instant::now();
        }
    }
    file.flush()?;
    file.sync_all()?;
    drop(file);

    let sha256 = hex::encode(hasher.finalize());

    progress.report(ProgressEvent::new(
        Stage::Verify,
        done,
        Some(done),
        "verifying SHA-256",
    ));

    if let Some(expected_size) = options.expected_size {
        if done != expected_size {
            let _ = fs::remove_file(&part);
            return Err(Error::SizeMismatch {
                artifact: url.to_string(),
                expected: expected_size,
                actual: done,
            });
        }
    }
    if let Some(expected) = &options.expected_sha256 {
        if !sha256.eq_ignore_ascii_case(expected) {
            let _ = fs::remove_file(&part);
            return Err(Error::ChecksumMismatch {
                artifact: url.to_string(),
                expected: expected.clone(),
                actual: sha256,
            });
        }
    }

    if dest.exists() {
        let _ = fs::remove_file(dest);
    }
    fs::rename(&part, dest)?;

    Ok(DownloadedFile {
        path: dest.to_path_buf(),
        size: done,
        sha256,
    })
}

fn part_path(dest: &Path) -> PathBuf {
    let mut name = dest.as_os_str().to_os_string();
    name.push(".part");
    PathBuf::from(name)
}

/// Fetch a small text document (for example `SHA256SUMS`).
pub fn fetch_text(url: &str) -> Result<String> {
    require_https(url)?;
    let response = agent()
        .get(url)
        .call()
        .map_err(|e| Error::Http(format!("GET {url} failed: {e}")))?;
    check_final_url(response.get_url())?;
    let mut text = String::new();
    response
        .into_reader()
        .take(MAX_TEXT_BYTES + 1)
        .read_to_string(&mut text)
        .map_err(|e| Error::Http(format!("reading {url} failed: {e}")))?;
    if text.len() as u64 > MAX_TEXT_BYTES {
        return Err(Error::Http(format!("{url} is larger than {MAX_TEXT_BYTES} bytes")));
    }
    Ok(text)
}

/// Find the SHA-256 of `file_name` in the output of `sha256sum`.
///
/// Accepts the formats `"<hex>  <name>"`, `"<hex> *<name>"` and
/// `"<hex> <dir>/<name>"`.
pub fn sha256_for_file(sha256sums: &str, file_name: &str) -> Option<String> {
    for line in sha256sums.lines() {
        let line = line.trim();
        let mut parts = line.split_whitespace();
        let (Some(hash), Some(name)) = (parts.next(), parts.next()) else {
            continue;
        };
        if hash.len() != 64 || !hash.chars().all(|c| c.is_ascii_hexdigit()) {
            continue;
        }
        let name = name.trim_start_matches('*');
        let base = name.rsplit('/').next().unwrap_or(name);
        if base == file_name {
            return Some(hash.to_ascii_lowercase());
        }
    }
    None
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn rejects_plain_http() {
        let dir = tempfile::tempdir().unwrap();
        let err = download_to_file(
            "http://example.com/x.tar.gz",
            &dir.path().join("x"),
            &DownloadOptions::default(),
            &runtime_core::NoProgress,
        )
        .unwrap_err();
        assert!(matches!(err, Error::Unsupported(_)));
    }

    #[test]
    fn parses_sha256sums_formats() {
        let text = "\
7b2dced6dd56ad5e4a813fa25c8de307b655fdabc6ea9213175a92c48dabb048 *ubuntu-base-24.04.3-base-arm64.tar.gz
a91d5a93010193712d346d761372b7c9db6dfcf093893161c64ca107f05914f2  ubuntu-base-24.04.5-base-arm64.tar.gz
garbage line
";
        assert_eq!(
            sha256_for_file(text, "ubuntu-base-24.04.5-base-arm64.tar.gz").as_deref(),
            Some("a91d5a93010193712d346d761372b7c9db6dfcf093893161c64ca107f05914f2")
        );
        assert_eq!(
            sha256_for_file(text, "ubuntu-base-24.04.3-base-arm64.tar.gz").as_deref(),
            Some("7b2dced6dd56ad5e4a813fa25c8de307b655fdabc6ea9213175a92c48dabb048")
        );
        assert!(sha256_for_file(text, "other.tar.gz").is_none());
    }
}
