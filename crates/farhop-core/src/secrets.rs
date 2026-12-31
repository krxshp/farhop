//! OS credential store access for optional API tokens.
//!
//! Secrets live in the platform keyring. They are never written to SQLite,
//! settings JSON, exports, or log output.

use std::collections::HashMap;
use std::fmt;
use std::sync::{Mutex, MutexGuard};

/// Keyring service name used for every Farhop secret.
pub const FARHOP_KEYRING_SERVICE: &str = "app.farhop.desktop";

/// Canonical key for the optional Tailscale API access token.
pub const TAILSCALE_API_TOKEN_KEY: &str = "tailscale_api_token";

/// Placeholder written by every Debug and Display implementation that could
/// otherwise leak a secret value.
pub const REDACTED_SECRET: &str = "[REDACTED]";

/// Failures while reading or writing secrets.
#[derive(Debug, thiserror::Error, PartialEq, Eq)]
pub enum SecretError {
    /// The secret key was empty or otherwise unusable.
    #[error("invalid secret key")]
    InvalidKey,
    /// The platform credential store rejected the operation.
    #[error("credential store error: {0}")]
    Backend(String),
    /// The in-memory store lock was poisoned.
    #[error("secret store lock poisoned")]
    Poisoned,
}

/// Read and write optional API credentials.
pub trait SecretStore: Send + Sync {
    /// Returns the secret for `key`, or `None` when it is not stored.
    fn get_secret(&self, key: &str) -> Result<Option<String>, SecretError>;
    /// Stores `value` under `key`, replacing any previous value.
    fn set_secret(&self, key: &str, value: &str) -> Result<(), SecretError>;
    /// Deletes `key` if it exists.
    fn delete_secret(&self, key: &str) -> Result<(), SecretError>;
    /// Returns whether `key` currently has a stored value.
    fn has_secret(&self, key: &str) -> Result<bool, SecretError>;
}

fn validate_key(key: &str) -> Result<(), SecretError> {
    if key.trim().is_empty() || key.chars().any(|ch| ch.is_control()) {
        Err(SecretError::InvalidKey)
    } else {
        Ok(())
    }
}

/// Platform credential store backed by the `keyring` crate.
pub struct KeyringSecretStore {
    service: String,
}

impl KeyringSecretStore {
    /// Opens the default Farhop keyring service.
    pub fn new() -> Self {
        Self {
            service: FARHOP_KEYRING_SERVICE.to_string(),
        }
    }

    /// Opens a custom keyring service name. Used by tests and advanced setups.
    pub fn with_service(service: impl Into<String>) -> Self {
        Self {
            service: service.into(),
        }
    }

    fn entry(&self, key: &str) -> Result<keyring::Entry, SecretError> {
        validate_key(key)?;
        keyring::Entry::new(&self.service, key).map_err(map_keyring_error)
    }
}

impl Default for KeyringSecretStore {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for KeyringSecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        f.debug_struct("KeyringSecretStore")
            .field("service", &self.service)
            .finish()
    }
}

impl fmt::Display for KeyringSecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(
            f,
            "KeyringSecretStore {{ service: {}, secrets: {REDACTED_SECRET} }}",
            self.service
        )
    }
}

impl SecretStore for KeyringSecretStore {
    fn get_secret(&self, key: &str) -> Result<Option<String>, SecretError> {
        match self.entry(key)?.get_password() {
            Ok(value) => Ok(Some(value)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(err) => Err(map_keyring_error(err)),
        }
    }

    fn set_secret(&self, key: &str, value: &str) -> Result<(), SecretError> {
        self.entry(key)?
            .set_password(value)
            .map_err(map_keyring_error)
    }

    fn delete_secret(&self, key: &str) -> Result<(), SecretError> {
        match self.entry(key)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(err) => Err(map_keyring_error(err)),
        }
    }

    fn has_secret(&self, key: &str) -> Result<bool, SecretError> {
        Ok(self.get_secret(key)?.is_some())
    }
}

fn map_keyring_error(err: keyring::Error) -> SecretError {
    SecretError::Backend(sanitize_backend_message(&err.to_string()))
}

fn sanitize_backend_message(message: &str) -> String {
    // keyring errors can include usernames and platform codes, never the secret
    // payload we stored. Still strip anything that looks like a bearer token.
    if message.to_ascii_lowercase().contains("tskey-")
        || message.to_ascii_lowercase().contains("bearer ")
    {
        REDACTED_SECRET.to_string()
    } else {
        message.to_string()
    }
}

/// Thread-safe in-memory secret store for headless tests.
pub struct MemorySecretStore {
    secrets: Mutex<HashMap<String, String>>,
}

impl MemorySecretStore {
    /// Creates an empty in-memory store.
    pub fn new() -> Self {
        Self {
            secrets: Mutex::new(HashMap::new()),
        }
    }

    fn lock(&self) -> Result<MutexGuard<'_, HashMap<String, String>>, SecretError> {
        self.secrets.lock().map_err(|_| SecretError::Poisoned)
    }
}

impl Default for MemorySecretStore {
    fn default() -> Self {
        Self::new()
    }
}

impl fmt::Debug for MemorySecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        let keys: Vec<String> = self
            .secrets
            .lock()
            .map(|guard| {
                let mut keys: Vec<String> = guard.keys().cloned().collect();
                keys.sort();
                keys
            })
            .unwrap_or_default();
        f.debug_struct("MemorySecretStore")
            .field("keys", &keys)
            .field("values", &REDACTED_SECRET)
            .finish()
    }
}

impl fmt::Display for MemorySecretStore {
    fn fmt(&self, f: &mut fmt::Formatter<'_>) -> fmt::Result {
        write!(f, "MemorySecretStore {{ values: {REDACTED_SECRET} }}")
    }
}

impl SecretStore for MemorySecretStore {
    fn get_secret(&self, key: &str) -> Result<Option<String>, SecretError> {
        validate_key(key)?;
        Ok(self.lock()?.get(key).cloned())
    }

    fn set_secret(&self, key: &str, value: &str) -> Result<(), SecretError> {
        validate_key(key)?;
        self.lock()?.insert(key.to_string(), value.to_string());
        Ok(())
    }

    fn delete_secret(&self, key: &str) -> Result<(), SecretError> {
        validate_key(key)?;
        self.lock()?.remove(key);
        Ok(())
    }

    fn has_secret(&self, key: &str) -> Result<bool, SecretError> {
        validate_key(key)?;
        Ok(self.lock()?.contains_key(key))
    }
}
