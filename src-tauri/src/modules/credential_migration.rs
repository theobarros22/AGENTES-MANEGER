use crate::utils::{crypto, fs::write_atomic};
use serde::Deserialize;
use serde_json::Value;
use sha2::{Digest, Sha256};
use std::fs;
use std::io::ErrorKind;
use std::path::{Path, PathBuf};

const BACKUPS: &str = "credential-migration-v3";

pub(crate) fn initialize_and_migrate(headless: bool) -> Result<(), String> {
    crypto::initialize(headless)?;
    migrate(&crate::modules::account::get_data_dir()?)
}

fn migrate(data: &Path) -> Result<(), String> {
    let lock = fs::OpenOptions::new()
        .read(true)
        .write(true)
        .create(true)
        .truncate(false)
        .open(data.join("credential-migration.lock"))
        .map_err(|_| "Could not open the credential migration lock")?;
    lock.try_lock()
        .map_err(|_| "Another process is migrating credentials. Try again afterwards")?;

    // Prepare all changes and authenticate existing ciphertext before rewriting anything.
    let mut changes = Vec::new();
    for relative in documents(data)? {
        let is_config = relative == Path::new("gui_config.json");
        let original = match fs::read_to_string(data.join(&relative)) {
            Ok(original) => original,
            Err(error) if !is_config && error.kind() == ErrorKind::InvalidData => {
                tracing::warn!("Credential migration skipped an account document with invalid text encoding. The original file was preserved");
                continue;
            }
            Err(_) => return Err("Could not read a credential document".into()),
        };
        // Match legacy account recovery for an otherwise valid JSON value followed by a stray suffix.
        let mut value = match Value::deserialize(&mut serde_json::Deserializer::from_str(&original))
        {
            Ok(value) => value,
            Err(error) if !is_config => {
                tracing::warn!(line = error.line(), column = error.column(), "Credential migration skipped a malformed account JSON document. The original file was preserved");
                continue;
            }
            Err(error) => {
                return Err(format!(
                    "Could not read credential migration configuration: {error}"
                ))
            }
        };
        // Parsed credential fields still authenticate independently. A wrong key or damaged
        // ciphertext must stop migration before any document is rewritten.
        let changed = if is_config {
            migrate_proxy_passwords(&mut value)
        } else {
            crypto::rewrite_account_secrets(&mut value, true)
        }
        .map_err(|error| {
            format!(
                "Could not migrate credentials in {}: {error}",
                relative.display()
            )
        })?;
        if changed {
            let updated = serde_json::to_vec_pretty(&value)
                .map_err(|_| "Could not serialize migrated credentials")?;
            let fingerprint: [u8; 32] = Sha256::digest(original.as_bytes()).into();
            changes.push((
                relative,
                crypto::encrypt_string(&original)?,
                updated,
                fingerprint,
            ));
        }
    }

    for (path, _, _, fingerprint) in &changes {
        ensure_unchanged(&data.join(path), fingerprint)?;
    }
    for (path, backup, _, _) in &changes {
        let backup_path = data.join(BACKUPS).join(path);
        match fs::read_to_string(&backup_path) {
            Ok(existing) => {
                if !existing.starts_with(crypto::V3_PREFIX)
                    || crypto::decrypt_string(&existing)? != crypto::decrypt_string(backup)?
                {
                    return Err("Credential migration backup conflicts with current data. Keep both copies and review the rollback instructions".into());
                }
            }
            Err(error) if error.kind() == ErrorKind::NotFound => {
                write_atomic(&backup_path, backup.as_bytes())?
            }
            Err(_) => return Err("Could not read the existing credential backup".into()),
        }
    }
    for (path, _, updated, fingerprint) in &changes {
        replace_if_unchanged(&data.join(path), fingerprint, updated)?;
    }
    Ok(())
}

fn ensure_unchanged(path: &Path, expected: &[u8; 32]) -> Result<(), String> {
    let current = zeroize::Zeroizing::new(
        fs::read(path).map_err(|_| "Could not recheck the credential file before migration")?,
    );
    let fingerprint: [u8; 32] = Sha256::digest(current.as_slice()).into();
    if &fingerprint != expected {
        return Err("A credential file changed during migration. Preserve both copies and stop other writers before retrying".into());
    }
    Ok(())
}

fn replace_if_unchanged(path: &Path, expected: &[u8; 32], updated: &[u8]) -> Result<(), String> {
    ensure_unchanged(path, expected)?;
    write_atomic(path, updated)
}

fn documents(data: &Path) -> Result<Vec<PathBuf>, String> {
    let mut paths = Vec::new();
    let config = PathBuf::from("gui_config.json");
    match fs::symlink_metadata(data.join(&config)) {
        Ok(meta) if meta.is_file() => paths.push(config),
        Ok(_) => return Err("Unexpected credential configuration file type".into()),
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(_) => return Err("Could not inspect the credential configuration file".into()),
    }

    let directory = data.join("accounts");
    match fs::read_dir(&directory) {
        Ok(entries) => {
            for item in entries {
                let entry = item.map_err(|_| "Could not read an account directory entry")?;
                if entry
                    .path()
                    .extension()
                    .is_some_and(|extension| extension == "json")
                {
                    if !entry
                        .file_type()
                        .map_err(|_| "Could not inspect an account file")?
                        .is_file()
                    {
                        return Err(
                            "Unexpected account file type during credential migration".into()
                        );
                    }
                    paths.push(Path::new("accounts").join(entry.file_name()));
                }
            }
        }
        Err(error) if error.kind() == ErrorKind::NotFound => {}
        Err(_) => return Err("Could not read accounts for credential migration".into()),
    }
    paths.sort();
    Ok(paths)
}

fn migrate_proxy_passwords(config: &mut Value) -> Result<bool, String> {
    let Some(proxies) = config
        .pointer_mut("/proxy/proxy_pool/proxies")
        .and_then(Value::as_array_mut)
    else {
        return Ok(false);
    };
    let mut changed = false;
    for proxy in proxies {
        let Some(password) = proxy.pointer_mut("/auth/password") else {
            continue;
        };
        let Some(value) = password.as_str().filter(|value| !value.is_empty()) else {
            continue;
        };
        if value.starts_with(crypto::V3_PREFIX) {
            crypto::decrypt_string(value)?;
        } else {
            let plaintext = match crypto::decrypt_string(value) {
                Ok(clear) => clear,
                Err(error) if crypto::is_undecrypted_ciphertext(value) => return Err(error),
                Err(_) => value.to_owned(),
            };
            *password = crypto::encrypt_string(&plaintext)?.into();
            changed = true;
        }
    }
    Ok(changed)
}

/// Export snapshots into a new directory. Rollback is explicit and never overwrites live data.
pub(crate) fn export_backups(data: &Path, output: &Path) -> Result<usize, String> {
    let backups = data.join(BACKUPS);
    let entries = documents(&backups)?;
    if entries.is_empty() {
        return Err("No credential migration backup was found".into());
    }
    let mut snapshots = Vec::new();
    for path in entries {
        let encrypted = fs::read_to_string(backups.join(&path))
            .map_err(|_| "Could not read a credential backup")?;
        if !encrypted.starts_with(crypto::V3_PREFIX) {
            return Err("Invalid credential backup format".into());
        }
        snapshots.push((
            path,
            zeroize::Zeroizing::new(crypto::decrypt_string(&encrypted)?),
        ));
    }
    let mut options = fs::DirBuilder::new();
    #[cfg(unix)]
    {
        use std::os::unix::fs::DirBuilderExt;
        options.mode(0o700);
    }
    options
        .create(output)
        .map_err(|_| "Choose a new rollback directory inside your private user directory")?;
    for (path, snapshot) in &snapshots {
        write_atomic(output.join(path), snapshot.as_bytes())?;
    }
    Ok(snapshots.len())
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn migrates_real_files_and_exports_exact_snapshots_without_touching_live_data() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path();
        let account = data.join("accounts/fixture.json");
        let cfg = data.join("gui_config.json");
        let account_fixture = r#"{"token":{"access_token":"fixture-a","refresh_token":"fixture-r","id_token":"fixture-i"},"unknown":true}"#;
        let config_fixture = r#"{"proxy":{"proxy_pool":{"proxies":[{"auth":{"password":"synthetic-password"}}]}},"unrelated":17}"#;
        write_atomic(&account, account_fixture.as_bytes()).unwrap();
        write_atomic(&cfg, config_fixture.as_bytes()).unwrap();

        migrate(data).unwrap();
        let migrated = fs::read_to_string(&account).unwrap();
        let migrated_cfg = fs::read_to_string(&cfg).unwrap();
        let mut value: Value = serde_json::from_str(&migrated).unwrap();
        crypto::rewrite_account_secrets(&mut value, false).unwrap();
        assert_eq!(
            value,
            serde_json::from_str::<Value>(account_fixture).unwrap()
        );
        assert!(migrated_cfg.contains(crypto::V3_PREFIX));
        for path in ["accounts/fixture.json", "gui_config.json"] {
            let backup = fs::read_to_string(data.join(BACKUPS).join(path)).unwrap();
            assert!(backup.starts_with(crypto::V3_PREFIX));
            assert!(!backup.contains("synthetic-password"));
        }

        migrate(data).unwrap();
        assert_eq!(fs::read_to_string(&account).unwrap(), migrated);
        assert_eq!(fs::read_to_string(&cfg).unwrap(), migrated_cfg);

        let restored = data.join("rollback");
        assert_eq!(export_backups(data, &restored).unwrap(), 2);
        assert!(export_backups(data, &restored).is_err());
        assert_eq!(
            fs::read_to_string(restored.join("accounts/fixture.json")).unwrap(),
            account_fixture
        );
        assert_eq!(
            fs::read_to_string(restored.join("gui_config.json")).unwrap(),
            config_fixture
        );
        assert_eq!(fs::read_to_string(account).unwrap(), migrated);
    }

    #[test]
    fn concurrent_edit_is_not_overwritten_by_prepared_migration() {
        let root = tempfile::tempdir().unwrap();
        let path = root.path().join("account.json");
        let original = b"original fixture";
        let edited = b"concurrent edit";
        let expected: [u8; 32] = Sha256::digest(original).into();
        write_atomic(&path, original).unwrap();
        write_atomic(&path, edited).unwrap();

        assert!(replace_if_unchanged(&path, &expected, b"migrated").is_err());
        assert_eq!(fs::read(&path).unwrap(), edited);
    }

    #[test]
    fn malformed_legacy_account_documents_do_not_block_healthy_accounts() {
        let root = tempfile::tempdir().unwrap();
        let data = root.path();
        let valid = data.join("accounts/good.json");
        write_atomic(&valid, br#"{"token":{"access_token":"synthetic"}}"#).unwrap();
        let fixtures: &[(&str, &[u8])] = &[
            ("accounts/orphan.json", b"{incomplete"),
            ("accounts/invalid-encoding.json", b"\xff\xfe"),
        ];
        for (name, bytes) in fixtures {
            write_atomic(data.join(name), bytes).unwrap();
        }

        migrate(data).unwrap();

        for (name, bytes) in fixtures {
            assert_eq!(fs::read(data.join(name)).unwrap(), *bytes);
            assert!(!data.join(BACKUPS).join(name).exists());
        }
        let disk: Value = serde_json::from_slice(&fs::read(valid).unwrap()).unwrap();
        let encrypted = disk["token"]["access_token"].as_str().unwrap();
        assert!(encrypted.starts_with(crypto::V3_PREFIX));
        assert_eq!(crypto::decrypt_string(encrypted).unwrap(), "synthetic");
    }

    #[test]
    fn unreadable_ciphertext_prevents_all_rewrites() {
        let root = tempfile::tempdir().unwrap();
        let account = root.path().join("accounts/a-fixture.json");
        let fixture = br#"{"token":{"access_token":"fixture"}}"#;
        write_atomic(&account, fixture).unwrap();
        write_atomic(
            root.path().join("accounts/b-fixture.json"),
            br#"{"token":{"access_token":"ag_enc_v3_corrupt.invalid"}}"#,
        )
        .unwrap();

        assert!(migrate(root.path()).is_err());
        assert_eq!(fs::read(account).unwrap(), fixture);
        assert!(!root.path().join(BACKUPS).exists());
    }
}
