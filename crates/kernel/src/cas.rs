//! BLAKE3-addressed blob store (`blobs/<hash>`), atomic write via temp file.

use std::fs;
use std::io::Write;
use std::path::{Path, PathBuf};

use crate::Result;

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
        fs::create_dir_all(&self.root)?;
        let tmp = self
            .root
            .join(format!(".tmp-{hash}-{}", std::process::id()));
        {
            let mut file = fs::File::create(&tmp)?;
            file.write_all(bytes)?;
            file.sync_data()?;
        }
        fs::rename(&tmp, &dest)?;
        Ok(hash)
    }

    /// Read a blob by its hex digest.
    pub fn get(&self, hash: &str) -> Result<Vec<u8>> {
        Ok(fs::read(self.path_for(hash))?)
    }

    pub fn path_for(&self, hash: &str) -> PathBuf {
        self.root.join(hash)
    }

    pub fn has(&self, hash: &str) -> bool {
        self.path_for(hash).exists()
    }
}
