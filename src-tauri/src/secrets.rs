use serde::Serialize;
use std::collections::HashMap;
use std::sync::Mutex;

const KEYRING_SERVICE: &str = "t-workspace";
const KEYRING_ACCOUNT_PREFIX: &str = "ai:";

#[derive(Debug, Clone, Copy, PartialEq, Eq, Serialize)]
#[serde(rename_all = "snake_case")]
pub enum AiKeyStatus {
    Stored,
    Session,
    Missing,
}

#[derive(Debug, Clone, PartialEq, Eq, Serialize)]
pub struct AiKeySaveResult {
    pub persisted: bool,
    pub fallback_reason: Option<String>,
}

trait SecretBackend: Send + Sync {
    fn set(&self, account: &str, secret: &str) -> Result<(), String>;
    fn get(&self, account: &str) -> Result<Option<String>, String>;
    fn delete(&self, account: &str) -> Result<(), String>;
}

struct KeyringBackend;

impl SecretBackend for KeyringBackend {
    fn set(&self, account: &str, secret: &str) -> Result<(), String> {
        keyring::Entry::new(KEYRING_SERVICE, account)
            .and_then(|entry| entry.set_password(secret))
            .map_err(|_| "keychain_unavailable".to_string())
    }

    fn get(&self, account: &str) -> Result<Option<String>, String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, account)
            .map_err(|_| "keychain_unavailable".to_string())?;
        match entry.get_password() {
            Ok(secret) => Ok(Some(secret)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(_) => Err("keychain_unavailable".to_string()),
        }
    }

    fn delete(&self, account: &str) -> Result<(), String> {
        let entry = keyring::Entry::new(KEYRING_SERVICE, account)
            .map_err(|_| "keychain_unavailable".to_string())?;
        match entry.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(_) => Err("keychain_unavailable".to_string()),
        }
    }
}

pub struct AiSecrets {
    backend: Box<dyn SecretBackend>,
    session: Mutex<HashMap<String, String>>,
}

impl Default for AiSecrets {
    fn default() -> Self {
        Self {
            backend: Box::new(KeyringBackend),
            session: Mutex::new(HashMap::new()),
        }
    }
}

impl AiSecrets {
    #[cfg(test)]
    fn with_backend(backend: Box<dyn SecretBackend>) -> Self {
        Self {
            backend,
            session: Mutex::new(HashMap::new()),
        }
    }

    pub fn set_key(&self, config_id: &str, key: &str, persist: bool) -> AiKeySaveResult {
        if config_id.trim().is_empty() || config_id.chars().count() > 128 {
            return AiKeySaveResult {
                persisted: false,
                fallback_reason: Some("ai_config_missing".into()),
            };
        }
        if key.is_empty() {
            let _ = self.delete_key(config_id);
            return AiKeySaveResult {
                persisted: false,
                fallback_reason: None,
            };
        }
        let account = format!("{KEYRING_ACCOUNT_PREFIX}{config_id}");
        if persist {
            match self.backend.set(&account, key) {
                Ok(()) => {
                    if let Ok(mut session) = self.session.lock() {
                        session.remove(config_id);
                    }
                    return AiKeySaveResult {
                        persisted: true,
                        fallback_reason: None,
                    };
                }
                Err(reason) => {
                    if let Ok(mut session) = self.session.lock() {
                        session.insert(config_id.to_string(), key.to_string());
                    }
                    return AiKeySaveResult {
                        persisted: false,
                        fallback_reason: Some(reason),
                    };
                }
            }
        }
        if let Ok(mut session) = self.session.lock() {
            session.insert(config_id.to_string(), key.to_string());
        }
        AiKeySaveResult {
            persisted: false,
            fallback_reason: None,
        }
    }

    pub fn get_key(&self, config_id: &str) -> String {
        if let Some(secret) = self
            .session
            .lock()
            .ok()
            .and_then(|session| session.get(config_id).cloned())
        {
            if !secret.is_empty() {
                return secret;
            }
        }
        let account = format!("{KEYRING_ACCOUNT_PREFIX}{config_id}");
        match self.backend.get(&account) {
            Ok(Some(secret)) if !secret.is_empty() => secret,
            _ => String::new(),
        }
    }

    pub fn delete_key(&self, config_id: &str) -> Result<(), String> {
        if let Ok(mut session) = self.session.lock() {
            session.remove(config_id);
        }
        let account = format!("{KEYRING_ACCOUNT_PREFIX}{config_id}");
        let _ = self.backend.delete(&account);
        Ok(())
    }

    pub fn status(&self, config_id: &str) -> AiKeyStatus {
        if self
            .session
            .lock()
            .ok()
            .is_some_and(|session| session.contains_key(config_id))
        {
            return AiKeyStatus::Session;
        }
        let account = format!("{KEYRING_ACCOUNT_PREFIX}{config_id}");
        if matches!(self.backend.get(&account), Ok(Some(secret)) if !secret.is_empty()) {
            return AiKeyStatus::Stored;
        }
        AiKeyStatus::Missing
    }
}

#[cfg(test)]
mod tests {
    use super::{AiKeyStatus, AiSecrets, SecretBackend};

    struct NoKeychain;
    impl SecretBackend for NoKeychain {
        fn set(&self, _: &str, _: &str) -> Result<(), String> {
            Err("keychain_unavailable".into())
        }
        fn get(&self, _: &str) -> Result<Option<String>, String> {
            Err("keychain_unavailable".into())
        }
        fn delete(&self, _: &str) -> Result<(), String> {
            Err("keychain_unavailable".into())
        }
    }

    struct MemoryKeychain;
    impl SecretBackend for MemoryKeychain {
        fn set(&self, _: &str, _: &str) -> Result<(), String> {
            Ok(())
        }
        fn get(&self, _: &str) -> Result<Option<String>, String> {
            Ok(None)
        }
        fn delete(&self, _: &str) -> Result<(), String> {
            Ok(())
        }
    }

    #[test]
    fn keychain_failure_falls_back_to_session_only() {
        let secrets = AiSecrets::with_backend(Box::new(NoKeychain));
        let result = secrets.set_key("openai-default", "secret", true);
        assert!(!result.persisted);
        assert_eq!(
            result.fallback_reason.as_deref(),
            Some("keychain_unavailable")
        );
        assert_eq!(secrets.get_key("openai-default"), "secret");
        assert_eq!(secrets.status("openai-default"), AiKeyStatus::Session);
        secrets.delete_key("openai-default").unwrap();
        assert_eq!(secrets.status("openai-default"), AiKeyStatus::Missing);
    }

    #[test]
    fn session_only_never_reports_persisted() {
        let secrets = AiSecrets::with_backend(Box::new(MemoryKeychain));
        let result = secrets.set_key("ollama-default", "secret", false);
        assert!(!result.persisted);
        assert_eq!(secrets.status("ollama-default"), AiKeyStatus::Session);
        assert_eq!(secrets.get_key("ollama-default"), "secret");
    }

    #[test]
    fn empty_key_clears_both_stores() {
        let secrets = AiSecrets::with_backend(Box::new(MemoryKeychain));
        secrets.set_key("openai-default", "secret", false);
        let result = secrets.set_key("openai-default", "", true);
        assert!(result.fallback_reason.is_none());
        assert_eq!(secrets.status("openai-default"), AiKeyStatus::Missing);
    }
}
