//! BLAKE3-addressed blob store (`blobs/<hash>`), atomic write via temp file.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::Result;

/// Create a store directory with owner-only permissions (`0700` on Unix).
fn create_private_dir(path: &Path) -> std::io::Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        std::fs::DirBuilder::new()
            .recursive(true)
            .mode(0o700)
            .create(path)
    }
    #[cfg(not(unix))]
    {
        fs::create_dir_all(path)
    }
}

/// Content-addressed blob store rooted at a directory.
#[derive(Debug, Clone)]
pub struct BlobStore {
    root: PathBuf,
}

impl BlobStore {
    pub fn new(root: impl Into<PathBuf>) -> Self {
        Self { root: root.into() }
    }

    pub fn root(&self) -> &Path {
        &self.root
    }

    /// Store `bytes`, returning the BLAKE3 hex digest. Idempotent.
    pub fn put(&self, bytes: &[u8]) -> Result<String> {
        let hash = blake3::hash(bytes).to_hex().to_string();
        let dest = self.path_for(&hash);
        if dest.exists() {
            return Ok(hash);
        }
        create_private_dir(&self.root)?;
        let tmp = self
            .root
            .join(format!(".tmp-{hash}-{}", std::process::id()));
        {
            let mut options = fs::OpenOptions::new();
            options.write(true).create(true).truncate(true);
            #[cfg(unix)]
            {
                use std::os::unix::fs::OpenOptionsExt;
                options.mode(0o600);
            }
            let mut file = options.open(&tmp)?;
            file.write_all(bytes)?;
            file.sync_data()?;
        }
        fs::rename(&tmp, &dest)?;
        Ok(hash)
    }

    /// Read a blob by its hex digest. Rejects any key that is not a 64-char
    /// lowercase hex digest.
    pub fn get(&self, hash: &str) -> Result<Vec<u8>> {
        if !Self::is_valid_key(hash) {
            return Err(crate::KernelError::InvalidBlobKey(hash.to_string()));
        }
        Ok(fs::read(self.path_for(hash))?)
    }

    /// Path for a key. Invalid keys map to an inert path inside the store so
    /// callers can never join an attacker-controlled path or absolute path.
    pub fn path_for(&self, hash: &str) -> PathBuf {
        if Self::is_valid_key(hash) {
            self.root.join(hash)
        } else {
            self.root.join(".invalid-blob-key")
        }
    }

    pub fn has(&self, hash: &str) -> bool {
        Self::is_valid_key(hash) && self.root.join(hash).exists()
    }

    /// Whether `hash` is a 64-character lowercase hex BLAKE3 digest.
    pub fn is_valid_key(hash: &str) -> bool {
        hash.len() == 64 && hash.bytes().all(|b| matches!(b, b'0'..=b'9' | b'a'..=b'f'))
    }
}
