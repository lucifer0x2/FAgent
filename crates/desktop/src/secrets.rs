//! Passwords: the OS keychain, or memory in tests and whenever the config dir is overridden
//! (an isolated run must not touch the user's keychain).
use std::{collections::HashMap, sync::Mutex};

const SERVICE: &str = "FAgent Desktop";

/// The full PostgreSQL URL.
pub const POSTGRES_URL: &str = "postgres-url";

/// The key of the viewer password of one origin, so it is never sent to another server.
pub fn viewer_password(origin: &str) -> String {
    format!("viewer-password:{origin}")
}

/// Errors are messages safe to show; they never hold the secret.
pub trait SecretStore: Send + Sync {
    fn get(&self, key: &str) -> Result<Option<String>, String>;
    fn set(&self, key: &str, value: &str) -> Result<(), String>;
    fn delete(&self, key: &str) -> Result<(), String>;
}

/// The macOS Keychain, Windows Credential Manager or a Secret Service on Linux.
#[derive(Default)]
pub struct Keychain;

impl Keychain {
    fn entry(key: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new(SERVICE, key).map_err(|error| failed(&error))
    }
}

fn failed(error: &keyring::Error) -> String {
    // `BadEncoding` carries the secret's bytes: name the kind only.
    match error {
        keyring::Error::NoStorageAccess(_) => "The system keychain is locked or denied access",
        _ => "The system keychain failed",
    }
    .into()
}

impl SecretStore for Keychain {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        match Self::entry(key)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(error) => Err(failed(&error)),
        }
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        Self::entry(key)?
            .set_password(value)
            .map_err(|error| failed(&error))
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        match Self::entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(error) => Err(failed(&error)),
        }
    }
}

/// Lives as long as the process.
#[derive(Default)]
pub struct MemorySecrets(Mutex<HashMap<String, String>>);

impl SecretStore for MemorySecrets {
    fn get(&self, key: &str) -> Result<Option<String>, String> {
        Ok(self.0.lock().expect("secrets lock").get(key).cloned())
    }

    fn set(&self, key: &str, value: &str) -> Result<(), String> {
        let mut secrets = self.0.lock().expect("secrets lock");
        secrets.insert(key.into(), value.into());
        Ok(())
    }

    fn delete(&self, key: &str) -> Result<(), String> {
        self.0.lock().expect("secrets lock").remove(key);
        Ok(())
    }
}
