//! Eşleştirilmiş (güvenilen) cihazların listesi.

use anyhow::{Context, Result};
use serde::{Deserialize, Serialize};
use std::{collections::BTreeMap, path::PathBuf, sync::Mutex};

#[derive(Clone, Serialize, Deserialize)]
pub struct Trusted {
    pub fingerprint: String,
    pub name: String,
}

pub struct TrustStore {
    path: PathBuf,
    map: Mutex<BTreeMap<String, String>>,
}

impl TrustStore {
    pub fn load(path: PathBuf) -> Result<Self> {
        let map = if path.exists() {
            serde_json::from_slice(&std::fs::read(&path)?).context("trusted.json is corrupted")?
        } else {
            BTreeMap::new()
        };
        Ok(Self { path, map: Mutex::new(map) })
    }

    pub fn name_of(&self, fp: &str) -> Option<String> {
        self.map.lock().unwrap().get(fp).cloned()
    }

    pub fn list(&self) -> Vec<Trusted> {
        self.map
            .lock()
            .unwrap()
            .iter()
            .map(|(f, n)| Trusted { fingerprint: f.clone(), name: n.clone() })
            .collect()
    }

    pub fn add(&self, fp: &str, name: &str) -> Result<()> {
        let mut map = self.map.lock().unwrap();
        map.insert(fp.into(), name.into());
        self.save(&map)
    }

    pub fn remove(&self, fp: &str) -> Result<()> {
        let mut map = self.map.lock().unwrap();
        map.remove(fp);
        self.save(&map)
    }

    fn save(&self, map: &BTreeMap<String, String>) -> Result<()> {
        crate::identity::write_private(&self.path, &serde_json::to_vec_pretty(map)?)
    }
}
