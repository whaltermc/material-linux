use crate::Result;
use sha2::{Digest, Sha256};
use std::fs::File;
use std::io::Read;
use std::path::Path;

/// Lower-case hex SHA-256 of a byte slice.
pub fn sha256_bytes(data: &[u8]) -> String {
    let mut hasher = Sha256::new();
    hasher.update(data);
    hex::encode(hasher.finalize())
}

/// SHA-256 and size of a file. `on_bytes` is called with the number of bytes
/// read so far, at most once per megabyte.
pub fn sha256_file(path: &Path, mut on_bytes: impl FnMut(u64)) -> Result<(String, u64)> {
    let mut file = File::open(path)?;
    let mut hasher = Sha256::new();
    let mut buf = vec![0u8; 1024 * 1024];
    let mut total: u64 = 0;
    let mut last_reported: u64 = 0;
    loop {
        let n = file.read(&mut buf)?;
        if n == 0 {
            break;
        }
        hasher.update(&buf[..n]);
        total += n as u64;
        if total - last_reported >= 4 * 1024 * 1024 {
            on_bytes(total);
            last_reported = total;
        }
    }
    on_bytes(total);
    Ok((hex::encode(hasher.finalize()), total))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn known_vector() {
        assert_eq!(
            sha256_bytes(b"abc"),
            "ba7816bf8f01cfea414140de5dae2223b00361a396177a9cb410ff61f20015ad"
        );
    }

    #[test]
    fn file_hash_and_size() {
        let dir = tempfile::tempdir().unwrap();
        let p = dir.path().join("f");
        std::fs::write(&p, b"hello").unwrap();
        let mut seen = 0;
        let (hash, size) = sha256_file(&p, |n| seen = n).unwrap();
        assert_eq!(size, 5);
        assert_eq!(seen, 5);
        assert_eq!(hash, sha256_bytes(b"hello"));
    }
}
