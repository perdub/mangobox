use std::fmt;
use std::fs;
use std::io::Write;
use std::path::Path;

use aes_gcm::aead::{Aead, KeyInit};
use aes_gcm::{Aes256Gcm, Nonce};
use anyhow::{anyhow, Context, Result};
use argon2::password_hash::SaltString;
use argon2::{Argon2, PasswordHash, PasswordHasher, PasswordVerifier};
use base64::engine::general_purpose::{STANDARD, STANDARD_NO_PAD, URL_SAFE, URL_SAFE_NO_PAD};
use base64::Engine;
use rand::rngs::OsRng;
use rand::RngCore;
use sha2::{Digest, Sha256};
use subtle::ConstantTimeEq;

use crate::config::AppConfig;

const NONCE_LEN: usize = 12;
const KEY_LEN: usize = 32;
const MASTER_KEY_FILE: &str = ".master_key";

/// AES-256-GCM cipher using a 32-byte master key for encrypting stored bot tokens.
#[derive(Clone)]
pub struct MasterCipher {
    cipher: Aes256Gcm,
}

impl fmt::Debug for MasterCipher {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("MasterCipher").finish_non_exhaustive()
    }
}

impl MasterCipher {
    /// Construct a `MasterCipher` directly from a 32-byte key.
    pub fn from_key_bytes(key: &[u8; KEY_LEN]) -> Self {
        let cipher = Aes256Gcm::new_from_slice(key).expect("32-byte key is valid for AES-256-GCM");
        Self { cipher }
    }

    /// Load the master key from `config.master_key` or `<data_dir>/.master_key`,
    /// creating and persisting a random key with `0o600` permissions if absent.
    pub fn load_or_init(config: &AppConfig) -> Result<Self> {
        if let Some(ref raw_key) = config.master_key {
            let key = parse_configured_key(raw_key);
            return Ok(Self::from_key_bytes(&key));
        }

        let key_path = config.data_dir.join(MASTER_KEY_FILE);
        if key_path.exists() {
            let raw = fs::read_to_string(&key_path).with_context(|| {
                format!("Failed to read master key file {}", key_path.display())
            })?;
            let trimmed = raw.trim();
            let key = decode_hex_key(trimmed).with_context(|| {
                format!(
                    "Invalid master key in {} (expected 64 hex characters)",
                    key_path.display()
                )
            })?;
            return Ok(Self::from_key_bytes(&key));
        }

        fs::create_dir_all(&config.data_dir).with_context(|| {
            format!(
                "Failed to create data directory {}",
                config.data_dir.display()
            )
        })?;

        let mut key = [0u8; KEY_LEN];
        OsRng.fill_bytes(&mut key);
        let hex_key = hex::encode(key);
        write_secret_file(&key_path, &hex_key)?;
        Ok(Self::from_key_bytes(&key))
    }

    /// Encrypt `plaintext` as `[12-byte random nonce || ciphertext]`.
    pub fn encrypt(&self, plaintext: &str) -> Result<Vec<u8>> {
        let mut nonce_bytes = [0u8; NONCE_LEN];
        OsRng.fill_bytes(&mut nonce_bytes);
        let nonce = Nonce::from_slice(&nonce_bytes);
        let ciphertext = self
            .cipher
            .encrypt(nonce, plaintext.as_bytes())
            .map_err(|e| anyhow!("AES-256-GCM encryption failed: {e}"))?;

        let mut out = Vec::with_capacity(NONCE_LEN + ciphertext.len());
        out.extend_from_slice(&nonce_bytes);
        out.extend_from_slice(&ciphertext);
        Ok(out)
    }

    /// Decrypt `[12-byte nonce || ciphertext]` back to a UTF-8 string.
    pub fn decrypt(&self, blob: &[u8]) -> Result<String> {
        if blob.len() < NONCE_LEN {
            return Err(anyhow!("Encrypted blob too short"));
        }
        let (nonce_bytes, ciphertext) = blob.split_at(NONCE_LEN);
        let nonce = Nonce::from_slice(nonce_bytes);
        let plaintext = self
            .cipher
            .decrypt(nonce, ciphertext)
            .map_err(|e| anyhow!("AES-256-GCM decryption failed: {e}"))?;
        String::from_utf8(plaintext).context("Decrypted secret is not valid UTF-8")
    }
}

fn parse_configured_key(raw: &str) -> [u8; KEY_LEN] {
    let trimmed = raw.trim();
    if let Ok(key) = decode_hex_key(trimmed) {
        return key;
    }
    if let Some(key) = decode_base64_key(trimmed) {
        return key;
    }
    let digest = Sha256::digest(trimmed.as_bytes());
    let mut key = [0u8; KEY_LEN];
    key.copy_from_slice(&digest);
    key
}

fn decode_hex_key(trimmed: &str) -> Result<[u8; KEY_LEN]> {
    if trimmed.len() != KEY_LEN * 2 {
        return Err(anyhow!("Expected {} hex characters", KEY_LEN * 2));
    }
    let bytes = hex::decode(trimmed).context("Invalid hex string")?;
    bytes
        .try_into()
        .map_err(|_| anyhow!("Decoded hex key is not 32 bytes"))
}

fn decode_base64_key(trimmed: &str) -> Option<[u8; KEY_LEN]> {
    for engine in [&STANDARD, &STANDARD_NO_PAD, &URL_SAFE, &URL_SAFE_NO_PAD] {
        if let Ok(bytes) = engine.decode(trimmed) {
            if bytes.len() == KEY_LEN {
                let mut key = [0u8; KEY_LEN];
                key.copy_from_slice(&bytes);
                return Some(key);
            }
        }
    }
    None
}

fn write_secret_file(path: &Path, content: &str) -> Result<()> {
    #[cfg(unix)]
    {
        use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .open(path)
            .with_context(|| format!("Failed to create master key file {}", path.display()))?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
        fs::set_permissions(path, fs::Permissions::from_mode(0o600))?;
    }
    #[cfg(not(unix))]
    {
        let mut file = fs::OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(path)
            .with_context(|| format!("Failed to create master key file {}", path.display()))?;
        file.write_all(content.as_bytes())?;
        file.sync_all()?;
    }
    Ok(())
}

/// Generate a virtual bot token formatted as `<tg_bot_id>:vt_<32_urlsafe_random>`.
pub fn generate_virtual_token(tg_bot_id: i64) -> String {
    let secret = generate_random_secret(24);
    format!("{tg_bot_id}:vt_{secret}")
}

/// Generate `num_bytes` of cryptographic randomness encoded as URL-safe unpadded base64.
pub fn generate_random_secret(num_bytes: usize) -> String {
    let mut buf = vec![0u8; num_bytes];
    OsRng.fill_bytes(&mut buf);
    URL_SAFE_NO_PAD.encode(&buf)
}

/// Hash a password using Argon2id with a random 128-bit salt.
pub fn hash_password(password: &str) -> Result<String> {
    let mut salt_bytes = [0u8; 16];
    OsRng.fill_bytes(&mut salt_bytes);
    let salt = SaltString::encode_b64(&salt_bytes)
        .map_err(|e| anyhow!("Failed to encode Argon2 salt: {e}"))?;
    let hash = Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map_err(|e| anyhow!("Argon2id password hashing failed: {e}"))?;
    Ok(hash.to_string())
}

/// Verify a password against an Argon2id PHC hash string.
pub fn verify_password(password: &str, hash: &str) -> bool {
    let Ok(parsed) = PasswordHash::new(hash) else {
        return false;
    };
    Argon2::default()
        .verify_password(password.as_bytes(), &parsed)
        .is_ok()
}

/// Constant-time string equality check.
pub fn constant_time_eq(a: &str, b: &str) -> bool {
    a.as_bytes().ct_eq(b.as_bytes()).into()
}

#[cfg(test)]
mod tests {
    use super::*;
    use tempfile::TempDir;

    #[test]
    fn test_encrypt_decrypt_roundtrip_and_wrong_key() {
        let dir1 = TempDir::new().unwrap();
        let dir2 = TempDir::new().unwrap();

        let cfg1 =
            AppConfig::test_default(dir1.path().to_path_buf(), "http://127.0.0.1:8081".into());
        let cfg2 =
            AppConfig::test_default(dir2.path().to_path_buf(), "http://127.0.0.1:8081".into());

        let cipher1 = MasterCipher::load_or_init(&cfg1).unwrap();
        let cipher2 = MasterCipher::load_or_init(&cfg2).unwrap();

        let secret = "123456789:AAH_real_telegram_token_xyz";
        let blob1 = cipher1.encrypt(secret).unwrap();
        let blob2 = cipher1.encrypt(secret).unwrap();

        assert_ne!(
            blob1, blob2,
            "random nonces must produce distinct ciphertexts"
        );
        assert_eq!(cipher1.decrypt(&blob1).unwrap(), secret);
        assert!(cipher2.decrypt(&blob1).is_err());
        assert!(cipher1.decrypt(&[1, 2, 3]).is_err());
    }

    #[test]
    fn test_master_key_variants_and_persistence() {
        let dir = TempDir::new().unwrap();
        let mut cfg =
            AppConfig::test_default(dir.path().to_path_buf(), "http://127.0.0.1:8081".into());

        // Hex key (64 chars -> 32 bytes)
        let hex_key = "00112233445566778899aabbccddeeff00112233445566778899aabbccddeeff";
        cfg.master_key = Some(hex_key.to_string());
        let c_hex = MasterCipher::load_or_init(&cfg).unwrap();
        let expected =
            MasterCipher::from_key_bytes(&hex::decode(hex_key).unwrap().try_into().unwrap());
        let blob = c_hex.encrypt("hello").unwrap();
        assert_eq!(expected.decrypt(&blob).unwrap(), "hello");

        // Base64 key (32 bytes)
        let raw_bytes = [0x42u8; 32];
        cfg.master_key = Some(STANDARD.encode(raw_bytes));
        let c_b64 = MasterCipher::load_or_init(&cfg).unwrap();
        let expected_b64 = MasterCipher::from_key_bytes(&raw_bytes);
        let blob_b64 = c_b64.encrypt("world").unwrap();
        assert_eq!(expected_b64.decrypt(&blob_b64).unwrap(), "world");

        // Passphrase -> SHA-256
        cfg.master_key = Some("my-passphrase-secret".to_string());
        let c_pass = MasterCipher::load_or_init(&cfg).unwrap();
        let digest: [u8; 32] = Sha256::digest(b"my-passphrase-secret").into();
        let expected_pass = MasterCipher::from_key_bytes(&digest);
        let blob_pass = c_pass.encrypt("pass").unwrap();
        assert_eq!(expected_pass.decrypt(&blob_pass).unwrap(), "pass");

        // File persistence when master_key is None
        cfg.master_key = None;
        let first = MasterCipher::load_or_init(&cfg).unwrap();
        let key_file = dir.path().join(".master_key");
        assert!(key_file.exists());
        #[cfg(unix)]
        {
            use std::os::unix::fs::PermissionsExt;
            let mode = fs::metadata(&key_file).unwrap().permissions().mode() & 0o777;
            assert_eq!(mode, 0o600);
        }
        let encrypted = first.encrypt("persisted-secret").unwrap();
        let reloaded = MasterCipher::load_or_init(&cfg).unwrap();
        assert_eq!(reloaded.decrypt(&encrypted).unwrap(), "persisted-secret");
    }

    #[test]
    fn test_virtual_token_and_random_secret_format() {
        let vt = generate_virtual_token(987654321);
        let (id_part, rest) = vt.split_once(':').unwrap();
        assert_eq!(id_part, "987654321");
        assert!(rest.starts_with("vt_"));
        let rand_part = &rest[3..];
        assert_eq!(rand_part.len(), 32);
        assert!(rand_part
            .bytes()
            .all(|b| b.is_ascii_alphanumeric() || b == b'-' || b == b'_'));

        let s = generate_random_secret(16);
        assert!(!s.is_empty());
        assert!(!s.contains('='));
    }

    #[test]
    fn test_argon2id_hash_and_verify() {
        let hash = hash_password("correct-horse-battery-staple").unwrap();
        assert!(hash.starts_with("$argon2id$"));
        assert!(verify_password("correct-horse-battery-staple", &hash));
        assert!(!verify_password("wrong-password", &hash));
        assert!(!verify_password("anything", "not-a-valid-phc-hash"));
    }

    #[test]
    fn test_constant_time_eq() {
        assert!(constant_time_eq("secret-123", "secret-123"));
        assert!(!constant_time_eq("secret-123", "secret-124"));
        assert!(!constant_time_eq("short", "longer-string"));
    }
}
