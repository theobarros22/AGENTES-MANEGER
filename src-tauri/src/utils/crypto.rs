use aes_gcm::{
    aead::{Aead, KeyInit},
    Aes256Gcm, Nonce,
};
use base64::{engine::general_purpose, Engine as _};
use once_cell::sync::OnceCell;
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Deserializer, Serializer};
use sha2::Digest;

const LEGACY_FIXED_NONCE: &[u8; 12] = b"antigravsalt";
const LEGACY_PREFIX: &str = "ag_enc_";
const V2_PREFIX: &str = "ag_enc_v2_";
pub(crate) const V3_PREFIX: &str = "ag_enc_v3_";
const MASTER_KEY: &str = "ABV_MASTER_KEY";
const MASTER_KEY_FILE: &str = "ABV_MASTER_KEY_FILE";
static KEY: OnceCell<zeroize::Zeroizing<[u8; 32]>> = OnceCell::new();

/// Headless services must have an explicitly configured persistent key before loading data.
pub(crate) fn initialize(headless: bool) -> Result<(), String> {
    if headless
        && std::env::var_os(MASTER_KEY).is_none()
        && std::env::var_os(MASTER_KEY_FILE).is_none()
    {
        return Err(
            "Configure ABV_MASTER_KEY or ABV_MASTER_KEY_FILE to start the headless service".into(),
        );
    }
    key().map(|_| ())
}

fn key() -> Result<&'static [u8; 32], String> {
    KEY.get_or_try_init(|| {
        let value = std::env::var_os(MASTER_KEY);
        let path = std::env::var_os(MASTER_KEY_FILE);
        let key = match (value, path) {
            (Some(_), Some(_)) => {
                return Err("Use only one of ABV_MASTER_KEY and ABV_MASTER_KEY_FILE".into())
            }
            (Some(value), None) => {
                parse_master_key(value.to_str().ok_or("ABV_MASTER_KEY is not UTF-8")?)?
            }
            (None, Some(path)) => {
                use std::io::Read;
                let file =
                    std::fs::File::open(path).map_err(|_| "Could not open ABV_MASTER_KEY_FILE")?;
                let mut contents = zeroize::Zeroizing::new(String::new());
                file.take(129)
                    .read_to_string(&mut contents)
                    .map_err(|_| "Could not read ABV_MASTER_KEY_FILE")?;
                if contents.len() > 128 {
                    return Err("ABV_MASTER_KEY_FILE is too large".into());
                }
                parse_master_key(&contents)?
            }
            (None, None) => desktop_key()?,
        };
        Ok(zeroize::Zeroizing::new(key))
    })
    .map(|key| &**key)
}

fn parse_master_key(value: &str) -> Result<[u8; 32], String> {
    let hex = value.trim().as_bytes();
    if hex.len() != 64 || !hex.iter().all(u8::is_ascii_hexdigit) {
        return Err(
            "The master key must be 64 hexadecimal characters generated from 32 random bytes"
                .into(),
        );
    }
    let mut key = [0; 32];
    for (output, pair) in key.iter_mut().zip(hex.chunks_exact(2)) {
        let nibble = |byte: u8| {
            if byte.is_ascii_digit() {
                byte - b'0'
            } else {
                byte.to_ascii_lowercase() - b'a' + 10
            }
        };
        *output = (nibble(pair[0]) << 4) | nibble(pair[1]);
    }
    if key.iter().all(|byte| *byte == key[0]) {
        return Err("The master key must be generated from 32 random bytes".into());
    }
    Ok(key)
}

#[cfg(all(
    not(test),
    any(target_os = "windows", target_os = "macos", target_os = "linux")
))]
fn desktop_key() -> Result<[u8; 32], String> {
    let entry = keyring::Entry::new("AGENTES-MANEGER", "credential-encryption-v3")
        .map_err(|_| "Could not open the OS credential store for AGENTES-MANEGER")?;
    let read = || -> Result<Option<[u8; 32]>, String> {
        match entry.get_secret() {
            Ok(secret) => {
                let secret = zeroize::Zeroizing::new(secret);
                secret.as_slice().try_into().map(Some)
                    .map_err(|_| "The OS credential store returned an invalid master key".into())
            }
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("The OS credential store is unavailable or locked. Unlock it or configure ABV_MASTER_KEY".into()),
        }
    };
    if let Some(key) = read()? {
        return Ok(key);
    }

    // Serialize first creation across app/CLI processes sharing this credential store.
    let path = dirs::data_local_dir()
        .ok_or("Could not locate the local user data directory")?
        .join("AGENTES-MANEGER");
    std::fs::create_dir_all(&path)
        .map_err(|_| "Could not create the master-key initialization directory")?;
    let lock = std::fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(path.join("master-key.lock"))
        .map_err(|_| "Could not open the master-key initialization lock")?;
    lock.try_lock().map_err(|_| {
        "Could not lock master-key initialization. Retry after the other process starts"
    })?;
    if let Some(key) = read()? {
        return Ok(key);
    }
    let mut new_key = zeroize::Zeroizing::new([0; 32]);
    OsRng
        .try_fill_bytes(new_key.as_mut())
        .map_err(|_| "The OS random number generator is unavailable")?;
    entry
        .set_secret(new_key.as_ref())
        .map_err(|_| "Could not save the new master key in the OS credential store")?;
    let saved = read()?.ok_or("The OS credential store did not persist the new master key")?;
    if &saved != &*new_key {
        return Err("The OS credential store returned a different master key".into());
    }
    Ok(saved)
}

#[cfg(all(
    not(test),
    not(any(target_os = "windows", target_os = "macos", target_os = "linux"))
))]
fn desktop_key() -> Result<[u8; 32], String> {
    Err("No supported OS credential store. Configure ABV_MASTER_KEY or ABV_MASTER_KEY_FILE".into())
}

#[cfg(test)]
fn desktop_key() -> Result<[u8; 32], String> {
    // Test processes always use an ephemeral key. They never change the OS credential store.
    let mut key = [0; 32];
    OsRng
        .try_fill_bytes(&mut key)
        .map_err(|_| "Test entropy unavailable")?;
    Ok(key)
}

// Compatibility for decryption only. Never used for v3 encryption.
fn legacy_key() -> [u8; 32] {
    #[cfg(not(target_os = "android"))]
    let device_id = machine_uid::get().unwrap_or_else(|_| "default".to_owned());
    #[cfg(target_os = "android")]
    let device_id = crate::modules::account::get_data_dir()
        .ok()
        .and_then(|data_dir| {
            std::fs::read_to_string(data_dir.join("device_id"))
                .ok()
                .map(|value| value.trim().to_owned())
                .filter(|value| !value.is_empty())
        })
        .unwrap_or_else(|| "android_termux_default".to_owned());
    sha2::Sha256::digest(device_id.as_bytes()).into()
}

pub fn is_undecrypted_ciphertext(value: &str) -> bool {
    value.starts_with(LEGACY_PREFIX)
}

pub fn serialize_password<S>(password: &str, serializer: S) -> Result<S::Ok, S::Error>
where
    S: Serializer,
{
    if password.is_empty() || is_undecrypted_ciphertext(password) {
        return serializer.serialize_str(password);
    }
    serializer.serialize_str(&encrypt_string(password).map_err(serde::ser::Error::custom)?)
}

pub fn deserialize_password<'de, D>(deserializer: D) -> Result<String, D::Error>
where
    D: Deserializer<'de>,
{
    let raw = String::deserialize(deserializer)?;
    if raw.is_empty() {
        return Ok(raw);
    }
    match decrypt_string(&raw) {
        Ok(plaintext) => Ok(plaintext),
        Err(_) => {
            if is_undecrypted_ciphertext(&raw) {
                tracing::warn!("Stored proxy password could not be decrypted and will not be used");
            }
            Ok(raw)
        }
    }
}

pub fn encrypt_string(plaintext: &str) -> Result<String, String> {
    encrypt_versioned(plaintext, key()?, V3_PREFIX)
}

fn encrypt_versioned(plaintext: &str, key: &[u8; 32], prefix: &str) -> Result<String, String> {
    let mut nonce = [0; 12];
    OsRng
        .try_fill_bytes(&mut nonce)
        .map_err(|_| "The OS random number generator is unavailable")?;
    let ciphertext = Aes256Gcm::new(key.into())
        .encrypt(Nonce::from_slice(&nonce), plaintext.as_bytes())
        .map_err(|_| "Credential encryption failed")?;
    let encoding = general_purpose::STANDARD_NO_PAD;
    Ok(format!(
        "{prefix}{}.{}",
        encoding.encode(nonce),
        encoding.encode(ciphertext)
    ))
}

fn decrypt_versioned(payload: &str, key: &[u8; 32]) -> Result<String, String> {
    let (nonce, ciphertext) = payload
        .split_once('.')
        .ok_or("Invalid encrypted credential")?;
    let encoding = general_purpose::STANDARD_NO_PAD;
    let nonce = encoding
        .decode(nonce)
        .map_err(|_| "Invalid encrypted credential nonce")?;
    if nonce.len() != 12 {
        return Err("Invalid encrypted credential nonce length".into());
    }
    let ciphertext = encoding
        .decode(ciphertext)
        .map_err(|_| "Invalid encrypted credential encoding")?;
    decrypt_bytes(&nonce, &ciphertext, key)
}

fn decrypt_bytes(nonce: &[u8], ciphertext: &[u8], key: &[u8; 32]) -> Result<String, String> {
    let bytes = Aes256Gcm::new(key.into())
        .decrypt(Nonce::from_slice(nonce), ciphertext)
        .map_err(|_| "Could not authenticate encrypted credentials with the configured key")?;
    String::from_utf8(bytes).map_err(|_| "Decrypted credential is not UTF-8".into())
}

pub fn decrypt_string(encrypted: &str) -> Result<String, String> {
    if let Some(payload) = encrypted.strip_prefix(V3_PREFIX) {
        decrypt_versioned(payload, key()?)
    } else if let Some(payload) = encrypted.strip_prefix(V2_PREFIX) {
        decrypt_versioned(payload, &legacy_key())
    } else {
        let payload = encrypted.strip_prefix(LEGACY_PREFIX).unwrap_or(encrypted);
        let ciphertext = general_purpose::STANDARD
            .decode(payload)
            .map_err(|_| "Invalid legacy credential encoding")?;
        decrypt_bytes(LEGACY_FIXED_NONCE, &ciphertext, &legacy_key())
    }
}

/// Decode an account credential at the persistence boundary. Plaintext from 5.0.6 remains readable.
pub(crate) fn account_secret(value: &str) -> Result<String, String> {
    if is_undecrypted_ciphertext(value) {
        decrypt_string(value)
    } else {
        Ok(value.to_owned())
    }
}

pub(crate) fn rewrite_account_secrets(
    value: &mut serde_json::Value,
    encrypt: bool,
) -> Result<bool, String> {
    let Some(token) = value
        .get_mut("token")
        .and_then(serde_json::Value::as_object_mut)
    else {
        return Ok(false);
    };
    let mut changed = false;
    for name in ["access_token", "refresh_token", "id_token"] {
        let Some(field) = token.get_mut(name) else {
            continue;
        };
        if let Some(text) = field.as_str() {
            if !text.is_empty() {
                let plaintext = account_secret(text)?;
                if encrypt && !text.starts_with(V3_PREFIX) {
                    *field = encrypt_string(&plaintext)?.into();
                    changed = true;
                } else if !encrypt && is_undecrypted_ciphertext(text) {
                    *field = plaintext.into();
                    changed = true;
                }
            }
        }
    }
    Ok(changed)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn new_records_are_v3_with_distinct_random_nonces() {
        let secret = "synthetic-account-fixture";
        let first = encrypt_string(secret).unwrap();
        let second = encrypt_string(secret).unwrap();
        assert!(first.starts_with(V3_PREFIX));
        assert_ne!(
            first.split_once('.').unwrap().0,
            second.split_once('.').unwrap().0
        );
        assert_eq!(decrypt_string(&first).unwrap(), secret);
        assert_eq!(decrypt_string(&second).unwrap(), secret);
        assert!(decrypt_versioned(first.strip_prefix(V3_PREFIX).unwrap(), &[0; 32]).is_err());
    }

    #[test]
    fn reads_both_machine_bound_legacy_formats() {
        let fixture = "legacy-fixture";
        let encrypted = encrypt_versioned(fixture, &legacy_key(), V2_PREFIX).unwrap();
        assert_eq!(decrypt_string(&encrypted).unwrap(), fixture);
        let old = Aes256Gcm::new(&legacy_key().into())
            .encrypt(Nonce::from_slice(LEGACY_FIXED_NONCE), fixture.as_bytes())
            .unwrap();
        let old = general_purpose::STANDARD.encode(old);
        assert_eq!(decrypt_string(&old).unwrap(), fixture);
    }

    #[test]
    fn rejects_malformed_or_uniform_master_keys() {
        assert!(parse_master_key("invalid").is_err());
        assert!(parse_master_key(&"00".repeat(32)).is_err());
        assert_eq!(
            parse_master_key(&format!("01{}\n", "23".repeat(31))).unwrap()[0],
            1
        );
    }

    #[test]
    fn proxy_password_serde_keeps_unreadable_ciphertext_and_reads_v3() {
        #[derive(serde::Serialize, Deserialize)]
        struct ProxyPassword {
            #[serde(
                serialize_with = "serialize_password",
                deserialize_with = "deserialize_password"
            )]
            password: String,
        }
        let original = ProxyPassword {
            password: "synthetic-proxy-fixture".into(),
        };
        let encoded = serde_json::to_string(&original).unwrap();
        assert!(encoded.contains(V3_PREFIX));
        assert!(!encoded.contains(&original.password));
        let decrypted = serde_json::from_str::<ProxyPassword>(&encoded).unwrap();
        assert_eq!(decrypted.password, original.password);
        for missing in ["ag_enc_v2_invalid.fixture", "ag_enc_v3_invalid.fixture"] {
            let encoded = serde_json::json!({"password": missing});
            let unchanged = serde_json::from_value::<ProxyPassword>(encoded.clone()).unwrap();
            assert_eq!(unchanged.password, missing);
            assert_eq!(serde_json::to_value(unchanged).unwrap(), encoded);
        }
    }

    #[test]
    fn account_codec_is_idempotent_and_leaves_metadata_intact() {
        let original = serde_json::json!({"token": {"access_token":"synthetic-a", "refresh_token":"synthetic-r", "id_token":"synthetic-id", "project_id":"metadata"}, "future_field":true});
        let mut value = original.clone();
        assert!(rewrite_account_secrets(&mut value, true).unwrap());
        assert!(!rewrite_account_secrets(&mut value, true).unwrap());
        for name in ["access_token", "refresh_token", "id_token"] {
            assert!(value["token"][name]
                .as_str()
                .unwrap()
                .starts_with(V3_PREFIX));
        }
        assert!(rewrite_account_secrets(&mut value, false).unwrap());
        assert_eq!(value, original);
    }
}
