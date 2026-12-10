use crate::proxy::config::{ProxyAuthMode, ProxyConfig, SecurityMonitorConfig};
use argon2::{
    password_hash::{PasswordHash, PasswordHasher, PasswordVerifier, SaltString},
    Argon2,
};
use sha2::{Digest, Sha256};

#[derive(Debug, Clone)]
pub struct ProxySecurityConfig {
    pub auth_mode: ProxyAuthMode,
    pub api_key: String,
    pub admin_password: Option<String>,
    pub allow_lan_access: bool,
    pub cors_allowed_origins: Vec<String>,
    pub admin_max_body_bytes: usize,
    pub port: u16,
    pub security_monitor: SecurityMonitorConfig,
}

impl ProxySecurityConfig {
    pub fn from_proxy_config(config: &ProxyConfig) -> Self {
        Self {
            auth_mode: config.auth_mode.clone(),
            api_key: config.api_key.clone(),
            admin_password: config.admin_password.clone(),
            allow_lan_access: config.allow_lan_access,
            cors_allowed_origins: config.cors_allowed_origins.clone(),
            admin_max_body_bytes: config.admin_max_body_bytes,
            port: config.port,
            security_monitor: config.security_monitor.clone(),
        }
    }

    pub(crate) fn for_listener(mut self, host: &str) -> Result<Self, String> {
        self.allow_lan_access = !ProxyConfig::is_loopback_host(host);
        if let Some(password) = admin_password_from_env() {
            self.admin_password = Some(password);
        }
        if let Some(origins) = configured_env("ABV_CORS_ALLOWED_ORIGINS")? {
            self.cors_allowed_origins = if origins.trim().is_empty() {
                Vec::new()
            } else {
                origins
                    .split(',')
                    .map(|origin| origin.trim().to_owned())
                    .collect()
            };
        }
        if let Some(limit) = configured_env("ABV_ADMIN_MAX_BODY_BYTES")? {
            self.admin_max_body_bytes = limit.trim().parse().map_err(|_| {
                "ABV_ADMIN_MAX_BODY_BYTES must be an integer between 1024 and 16777216"
            })?;
        }
        self.validate_listener()?;
        Ok(self)
    }

    pub(crate) fn validate_listener(&self) -> Result<(), String> {
        if !(1024..=16 * 1024 * 1024).contains(&self.admin_max_body_bytes) {
            return Err("Admin request body limit must be between 1024 and 16777216 bytes".into());
        }
        if self.cors_allowed_origins.len() > 64 {
            return Err("Configure at most 64 CORS origins".into());
        }
        for origin in &self.cors_allowed_origins {
            let url = url::Url::parse(origin).map_err(|_| "Invalid CORS origin")?;
            if !matches!(url.scheme(), "http" | "https")
                || url.origin().ascii_serialization() != *origin
                || origin.len() > 2048
            {
                return Err(
                    "CORS requires exact HTTP(S) origins without a path or trailing slash".into(),
                );
            }
        }
        if !self.allow_lan_access {
            return Ok(());
        }
        if matches!(self.effective_auth_mode(), ProxyAuthMode::Off) {
            return Err("LAN access requires authentication".into());
        }
        if self.api_key.trim().len() < 32
            || self.api_key.trim() != self.api_key
            || crate::utils::crypto::is_undecrypted_ciphertext(&self.api_key)
        {
            return Err(
                "LAN access requires an API key of at least 32 bytes; generate a random key".into(),
            );
        }
        let Some(password) = self
            .admin_password
            .as_deref()
            .filter(|value| !value.is_empty())
        else {
            return Err("LAN access requires a separate admin password".into());
        };
        if password.starts_with(LOOPBACK_ADMIN_HASH_PREFIX) {
            return Err(
                "Replace the legacy loopback-only admin password before enabling LAN access".into(),
            );
        }
        if password.starts_with('$') {
            validate_admin_hash(password)?;
        } else if !valid_admin_password(password, &self.api_key) {
            return Err("LAN access requires a separate admin password of at least 12 bytes, different from the example password".into());
        }
        Ok(())
    }

    pub fn effective_auth_mode(&self) -> ProxyAuthMode {
        match self.auth_mode {
            ProxyAuthMode::Auto => {
                if self.allow_lan_access {
                    ProxyAuthMode::AllExceptHealth
                } else {
                    ProxyAuthMode::Off
                }
            }
            ref other => other.clone(),
        }
    }
}

pub(crate) fn admin_password_from_env() -> Option<String> {
    ["ABV_WEB_PASSWORD", "WEB_PASSWORD"]
        .iter()
        .filter_map(|name| std::env::var(name).ok())
        .find(|password| !password.is_empty())
}

const ADMIN_HASH_PREFIX: &str = "$argon2id$";
const LOOPBACK_ADMIN_HASH_PREFIX: &str = "$loopback-only$";

pub(crate) fn is_stored_admin_hash(password: &str) -> bool {
    password.starts_with(ADMIN_HASH_PREFIX) || password.starts_with(LOOPBACK_ADMIN_HASH_PREFIX)
}

pub(crate) fn is_legacy_admin_password(password: &str) -> bool {
    !password.is_empty()
        && !is_stored_admin_hash(password)
        && !crate::utils::crypto::is_undecrypted_ciphertext(password)
}

pub(crate) fn valid_admin_password(password: &str, api_key: &str) -> bool {
    (12..=1024).contains(&password.len())
        && password.trim() == password
        && !password.eq_ignore_ascii_case("admin-password")
        && !crate::utils::crypto::is_undecrypted_ciphertext(password)
        && !password.starts_with('$')
        && password != api_key
}

pub(crate) fn hash_admin_password(password: &str, api_key: &str) -> Result<String, String> {
    if !valid_admin_password(password, api_key) {
        return Err("Use a separate admin password of 12 to 1024 bytes, different from the example password".into());
    }
    derive_admin_hash(password)
}

pub(crate) fn migrate_admin_password(password: &str, api_key: &str) -> Result<String, String> {
    let hash = derive_admin_hash(password)?;
    if valid_admin_password(password, api_key) {
        Ok(hash)
    } else {
        // Keep weak legacy credentials usable for local login without granting LAN access.
        Ok(format!("{LOOPBACK_ADMIN_HASH_PREFIX}{hash}"))
    }
}

fn derive_admin_hash(password: &str) -> Result<String, String> {
    let salt = SaltString::generate(&mut rand::rngs::OsRng);
    Argon2::default()
        .hash_password(password.as_bytes(), &salt)
        .map(|hash| hash.to_string())
        .map_err(|_| "Unable to hash admin password".into())
}

pub(crate) fn validate_admin_hash(value: &str) -> Result<PasswordHash<'_>, &'static str> {
    const INVALID: &str = "Invalid Argon2id admin credential; set a new password";
    let hash = PasswordHash::new(value).map_err(|_| INVALID)?;
    if hash.algorithm.as_str() != "argon2id"
        || hash.version != Some(19)
        || hash.salt.is_none()
        || hash.hash.is_none()
        || !hash
            .params
            .get_decimal("m")
            .is_some_and(|m| (19_456..=65_536).contains(&m))
        || !hash
            .params
            .get_decimal("t")
            .is_some_and(|t| (2..=4).contains(&t))
        || !hash
            .params
            .get_decimal("p")
            .is_some_and(|p| (1..=4).contains(&p))
    {
        return Err(INVALID);
    }
    Ok(hash)
}

// Cache only successful verifications in memory. Separate Argon2 worker limits keep
// expensive password checks away from the async HTTP executor and bound their memory.
static ADMIN_VERIFY_SLOTS: tokio::sync::Semaphore = tokio::sync::Semaphore::const_new(2);
static LAST_VALID_ADMIN: std::sync::Mutex<Option<[u8; 32]>> = std::sync::Mutex::new(None);

pub(crate) async fn verify_admin_hash(candidate: &str, value: &str) -> bool {
    let legacy_hash = value.strip_prefix(LOOPBACK_ADMIN_HASH_PREFIX);
    let value = legacy_hash.unwrap_or(value);
    if candidate.is_empty()
        || (legacy_hash.is_none() && candidate.len() > 1024)
        || validate_admin_hash(value).is_err()
    {
        return false;
    }
    let mut hasher = Sha256::new();
    hasher.update(value.as_bytes());
    hasher.update([0]);
    hasher.update(candidate.as_bytes());
    let digest: [u8; 32] = hasher.finalize().into();
    if LAST_VALID_ADMIN
        .lock()
        .ok()
        .and_then(|cached| *cached)
        .is_some_and(|cached| super::middleware::auth::constant_time_bytes(&digest, &cached))
    {
        return true;
    }
    let Ok(Ok(permit)) = tokio::time::timeout(
        std::time::Duration::from_millis(500),
        ADMIN_VERIFY_SLOTS.acquire(),
    )
    .await
    else {
        return false;
    };
    let value = value.to_owned();
    let candidate = candidate.to_owned();
    tokio::task::spawn_blocking(move || {
        let _permit = permit;
        let valid = validate_admin_hash(&value).is_ok_and(|hash| {
            Argon2::default()
                .verify_password(candidate.as_bytes(), &hash)
                .is_ok()
        });
        if valid {
            if let Ok(mut cached) = LAST_VALID_ADMIN.lock() {
                *cached = Some(digest);
            }
        }
        valid
    })
    .await
    .unwrap_or(false)
}

fn configured_env(name: &str) -> Result<Option<String>, String> {
    match std::env::var(name) {
        Ok(value) => Ok(Some(value)),
        Err(std::env::VarError::NotPresent) => Ok(None),
        Err(std::env::VarError::NotUnicode(_)) => Err(format!("{name} must be valid UTF-8")),
    }
}

pub(crate) fn generate_api_key() -> String {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use rand::{rngs::OsRng, RngCore};

    let mut bytes = [0; 32];
    OsRng.fill_bytes(&mut bytes);
    format!("sk-{}", URL_SAFE_NO_PAD.encode(bytes))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn auto_mode_resolves_off_for_local_only() {
        let s = ProxySecurityConfig {
            auth_mode: ProxyAuthMode::Auto,
            api_key: "sk-test".to_string(),
            admin_password: None,
            allow_lan_access: false,
            cors_allowed_origins: Vec::new(),
            admin_max_body_bytes: crate::proxy::config::default_admin_max_body_bytes(),
            port: 8080,
            security_monitor: crate::proxy::config::SecurityMonitorConfig::default(),
        };
        assert!(matches!(s.effective_auth_mode(), ProxyAuthMode::Off));
    }

    #[test]
    fn auto_mode_resolves_all_except_health_for_lan() {
        let s = ProxySecurityConfig {
            auth_mode: ProxyAuthMode::Auto,
            api_key: "sk-test".to_string(),
            admin_password: None,
            allow_lan_access: true,
            cors_allowed_origins: Vec::new(),
            admin_max_body_bytes: crate::proxy::config::default_admin_max_body_bytes(),
            port: 8080,
            security_monitor: crate::proxy::config::SecurityMonitorConfig::default(),
        };
        assert!(matches!(
            s.effective_auth_mode(),
            ProxyAuthMode::AllExceptHealth
        ));
    }
}
