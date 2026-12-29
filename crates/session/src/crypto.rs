//! Session export archive encryption envelope: Argon2id key derivation +
//! XChaCha20-Poly1305 (spec 0023d).

use argon2::Argon2;
use chacha20poly1305::aead::{Aead, KeyInit};
use chacha20poly1305::{Key, XChaCha20Poly1305, XNonce};

use crate::transfer_error::{SessionTransferError, TransferResult};

/// Magic prefix of an encrypted export envelope.
pub const ENCRYPTED_MAGIC: &[u8] = b"OMNICODE-ENC1\n";
const SALT_LEN: usize = 16;
const NONCE_LEN: usize = 24;
const KEY_LEN: usize = 32;

/// Whether `data` starts with the encrypted export magic.
pub fn is_encrypted(data: &[u8]) -> bool {
    data.starts_with(ENCRYPTED_MAGIC)
}

/// Encrypt `plaintext` with a password (random salt and nonce).
pub fn encrypt(plaintext: &[u8], password: &str) -> TransferResult<Vec<u8>> {
    let mut salt = [0u8; SALT_LEN];
    getrandom::getrandom(&mut salt)
        .map_err(|error| SessionTransferError::Crypto(error.to_string()))?;
    let mut nonce = [0u8; NONCE_LEN];
    getrandom::getrandom(&mut nonce)
        .map_err(|error| SessionTransferError::Crypto(error.to_string()))?;
    let mut key = [0u8; KEY_LEN];
    derive_key(password, &salt, &mut key)?;
    let cipher = XChaCha20Poly1305::new(Key::from_slice(&key));
    let ciphertext = cipher
        .encrypt(XNonce::from_slice(&nonce), plaintext)
        .map_err(|error| SessionTransferError::Crypto(error.to_string()))?;
    let mut out =
        Vec::with_capacity(ENCRYPTED_MAGIC.len() + SALT_LEN + NONCE_LEN + ciphertext.len());
    out.extend_from_slice(ENCRYPTED_MAGIC);
    out.extend_from_slice(&salt);
    out.extend_from_slice(&nonce);
    out.extend_from_slice(&ciphertext);
    Ok(out)
}

/// Decrypt an encrypted export envelope; a wrong password or tampered
/// ciphertext yields `WrongPassword`.
pub fn decrypt(data: &[u8], password: &str) -> TransferResult<Vec<u8>> {
    if !is_encrypted(data) {
        return Err(SessionTransferError::InvalidArchive(
            "not an encrypted export".into(),
        ));
    }
    let header = ENCRYPTED_MAGIC.len();
    if data.len() < header + SALT_LEN + NONCE_LEN {
        return Err(SessionTransferError::InvalidArchive(
            "truncated encrypted export".into(),
        ));
    }
    let salt = &data[header..header + SALT_LEN];
    let nonce = &data[header + SALT_LEN..header + SALT_LEN + NONCE_LEN];
    let ciphertext = &data[header + SALT_LEN + NONCE_LEN..];
    let mut key = [0u8; KEY_LEN];
    derive_key(password, salt, &mut key)?;
    let cipher = XChaCha20Poly1305::new(Key::from_slice(&key));
    cipher
        .decrypt(XNonce::from_slice(nonce), ciphertext)
        .map_err(|_| SessionTransferError::WrongPassword)
}

fn derive_key(password: &str, salt: &[u8], key: &mut [u8; KEY_LEN]) -> TransferResult<()> {
    Argon2::default()
        .hash_password_into(password.as_bytes(), salt, key)
        .map_err(|error| SessionTransferError::Crypto(error.to_string()))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn roundtrip_and_wrong_password() {
        let plain = b"session archive payload";
        let encrypted = encrypt(plain, "correct horse").unwrap();
        assert!(is_encrypted(&encrypted));
        assert_ne!(&encrypted, plain);
        assert_eq!(decrypt(&encrypted, "correct horse").unwrap(), plain);
        assert!(matches!(
            decrypt(&encrypted, "wrong"),
            Err(SessionTransferError::WrongPassword)
        ));
        let mut tampered = encrypted.clone();
        let last = tampered.len() - 1;
        tampered[last] ^= 1;
        assert!(matches!(
            decrypt(&tampered, "correct horse"),
            Err(SessionTransferError::WrongPassword)
        ));
    }

    #[test]
    fn non_encrypted_input_is_rejected() {
        assert!(!is_encrypted(b"PK\x03\x04"));
        assert!(matches!(
            decrypt(b"plain", "pw"),
            Err(SessionTransferError::InvalidArchive(_))
        ));
    }
}
