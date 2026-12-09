//! Хранилище токенов.

use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};

pub trait TokenStore: Send + Sync + 'static {
    fn get(&self, user_id: &str) -> Result<Option<String>, String>;
    fn set(&self, user_id: &str, token: &str) -> Result<(), String>;
    fn delete(&self, user_id: &str) -> Result<(), String>;
    fn kind(&self) -> &'static str;
}

/// Windows Credential Manager.
#[cfg(windows)]
pub struct KeyringStore;

#[cfg(windows)]
impl KeyringStore {
    fn entry(user_id: &str) -> Result<keyring::Entry, String> {
        keyring::Entry::new("sLINO", &format!("twitch:{user_id}")).map_err(|e| e.to_string())
    }
}

#[cfg(windows)]
impl TokenStore for KeyringStore {
    fn get(&self, user_id: &str) -> Result<Option<String>, String> {
        match Self::entry(user_id)?.get_password() {
            Ok(p) => Ok(Some(p)),
            Err(keyring::Error::NoEntry) => Ok(None),
            Err(e) => Err(e.to_string()),
        }
    }
    fn set(&self, user_id: &str, token: &str) -> Result<(), String> {
        Self::entry(user_id)?.set_password(token).map_err(|e| e.to_string())
    }
    fn delete(&self, user_id: &str) -> Result<(), String> {
        match Self::entry(user_id)?.delete_credential() {
            Ok(()) | Err(keyring::Error::NoEntry) => Ok(()),
            Err(e) => Err(e.to_string()),
        }
    }
    fn kind(&self) -> &'static str {
        "windows-credential-manager"
    }
}

/// Файл в папке данных (не Windows). Не шифруется.
pub struct FileStore {
    path: PathBuf,
    lock: Mutex<()>,
}

impl FileStore {
    pub fn new(dir: &Path) -> Self {
        Self { path: dir.join("tokens.json"), lock: Mutex::new(()) }
    }
    fn load(&self) -> HashMap<String, String> {
        std::fs::read_to_string(&self.path).ok().and_then(|s| serde_json::from_str(&s).ok()).unwrap_or_default()
    }
    fn save(&self, m: &HashMap<String, String>) -> Result<(), String> {
        if let Some(d) = self.path.parent() {
            std::fs::create_dir_all(d).map_err(|e| e.to_string())?;
        }
        std::fs::write(&self.path, serde_json::to_string(m).unwrap()).map_err(|e| e.to_string())
    }
}

impl TokenStore for FileStore {
    fn get(&self, user_id: &str) -> Result<Option<String>, String> {
        let _g = self.lock.lock().unwrap();
        Ok(self.load().get(user_id).cloned())
    }
    fn set(&self, user_id: &str, token: &str) -> Result<(), String> {
        let _g = self.lock.lock().unwrap();
        let mut m = self.load();
        m.insert(user_id.into(), token.into());
        self.save(&m)
    }
    fn delete(&self, user_id: &str) -> Result<(), String> {
        let _g = self.lock.lock().unwrap();
        let mut m = self.load();
        m.remove(user_id);
        self.save(&m)
    }
    fn kind(&self) -> &'static str {
        "file"
    }
}

/// В памяти (тесты).
#[derive(Default)]
pub struct MemoryStore(Mutex<HashMap<String, String>>);

impl TokenStore for MemoryStore {
    fn get(&self, user_id: &str) -> Result<Option<String>, String> {
        Ok(self.0.lock().unwrap().get(user_id).cloned())
    }
    fn set(&self, user_id: &str, token: &str) -> Result<(), String> {
        self.0.lock().unwrap().insert(user_id.into(), token.into());
        Ok(())
    }
    fn delete(&self, user_id: &str) -> Result<(), String> {
        self.0.lock().unwrap().remove(user_id);
        Ok(())
    }
    fn kind(&self) -> &'static str {
        "memory"
    }
}

pub fn default_store(_dir: &Path) -> Arc<dyn TokenStore> {
    #[cfg(windows)]
    {
        Arc::new(KeyringStore)
    }
    #[cfg(not(windows))]
    {
        Arc::new(FileStore::new(_dir))
    }
}
