use orbit_serve::durable;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};

const ROLE: &str = "state";

#[derive(Serialize, Deserialize, Default, Clone, PartialEq, Eq)]
pub struct Vault {
    pub blob: Option<String>,
    #[serde(default)]
    pub gen: u64,
}

pub struct Store {
    path: PathBuf,
    key: [u8; 32],
}

impl Store {
    pub fn new(dir: &Path, key: [u8; 32]) -> Store {
        Store { path: dir.join("state.json"), key }
    }

    pub fn load(&self) -> Result<Vault, String> {
        let raw = match std::fs::read(&self.path) {
            Ok(raw) => raw,
            Err(e) if e.kind() == std::io::ErrorKind::NotFound => return Ok(Vault::default()),
            Err(e) => return Err(format!("state.json: {e}")),
        };
        let plain = durable::open_with(&self.key, ROLE, &raw).ok_or("state.json cannot be read with this data key")?;
        serde_json::from_slice(&plain).map_err(|_| "state.json does not hold a vault".to_string())
    }

    pub fn save(&self, vault: &Vault) -> std::io::Result<()> {
        let text = serde_json::to_vec(vault).map_err(std::io::Error::other)?;
        durable::write_with(&self.key, &self.path, ROLE, &text, false)
    }
}
