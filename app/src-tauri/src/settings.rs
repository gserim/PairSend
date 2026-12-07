//! User settings, stored as settings.json next to the device identity.

use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::{collections::BTreeSet, path::{Path, PathBuf}};

pub const DEFAULT_PORT: u16 = 53530;

#[derive(Serialize, Deserialize, Clone)]
#[serde(rename_all = "camelCase", default)]
pub struct Settings {
    /// "system", "light" or "dark".
    pub theme: String,
    pub color: String,
    /// "system", "en" or "tr".
    pub language: String,
    pub animations: bool,
    /// Announce this device on the network.
    pub visible: bool,
    pub always_on_top: bool,
    pub close_to_tray: bool,
    /// Accept files from every paired device without asking. Off: always ask.
    pub quick_save: bool,
    /// The same, only for devices marked as favorites.
    pub quick_save_favorites: bool,
    pub favorites: BTreeSet<String>,
    /// `None`: the system's Downloads folder.
    pub download_dir: Option<PathBuf>,
    pub auto_finish: bool,
    pub save_history: bool,
    pub device_name: Option<String>,
    pub port: u16,
}

impl Default for Settings {
    fn default() -> Self {
        Self {
            theme: "system".into(),
            color: "teal".into(),
            language: "system".into(),
            animations: true,
            visible: true,
            always_on_top: false,
            close_to_tray: false,
            quick_save: false,
            quick_save_favorites: false,
            favorites: BTreeSet::new(),
            download_dir: None,
            auto_finish: false,
            save_history: true,
            device_name: None,
            port: DEFAULT_PORT,
        }
    }
}

impl Settings {
    /// A damaged file falls back to the defaults, which are the cautious choices.
    pub fn load(file: &Path) -> Self {
        std::fs::read(file).ok().and_then(|b| serde_json::from_slice(&b).ok()).unwrap_or_default()
    }

    pub fn save(&self, file: &Path) -> std::io::Result<()> {
        write_atomic(file, &serde_json::to_vec_pretty(self)?)
    }

    pub fn auto_accepts(&self, fingerprint: &str) -> bool {
        self.quick_save || (self.quick_save_favorites && self.favorites.contains(fingerprint))
    }

    /// Changes one of the values the interface is allowed to set directly.
    /// The download folder is not among them: it only comes from the system's picker.
    pub fn set(&mut self, key: &str, value: Value) -> Result<(), String> {
        let invalid = || "invalid value".to_string();
        let flag = || value.as_bool().ok_or_else(invalid);
        let one_of = |allowed: &[&str]| {
            value.as_str().filter(|v| allowed.contains(v)).map(String::from).ok_or_else(invalid)
        };
        match key {
            "theme" => self.theme = one_of(&["system", "light", "dark"])?,
            "color" => self.color = one_of(&["teal", "blue", "purple", "orange", "green"])?,
            "language" => self.language = one_of(&["system", "en", "tr"])?,
            "animations" => self.animations = flag()?,
            "alwaysOnTop" => self.always_on_top = flag()?,
            "closeToTray" => self.close_to_tray = flag()?,
            "quickSave" => self.quick_save = flag()?,
            "quickSaveFavorites" => self.quick_save_favorites = flag()?,
            "autoFinish" => self.auto_finish = flag()?,
            "saveHistory" => self.save_history = flag()?,
            "deviceName" => {
                let name = value.as_str().ok_or_else(invalid)?.trim();
                self.device_name = (!name.is_empty()).then(|| name.chars().take(40).collect());
            }
            "port" => {
                self.port = value
                    .as_u64()
                    .and_then(|p| u16::try_from(p).ok())
                    .filter(|p| *p >= 1024)
                    .ok_or("The port must be a number from 1024 to 65535")?;
            }
            _ => return Err(invalid()),
        }
        Ok(())
    }
}

/// A crash while writing leaves the previous file in place. Only the owner can read
/// the file: the history holds previews of received pictures.
pub fn write_atomic(file: &Path, data: &[u8]) -> std::io::Result<()> {
    if let Some(dir) = file.parent() {
        std::fs::create_dir_all(dir)?;
    }
    let temp = file.with_extension("tmp");
    let _ = std::fs::remove_file(&temp);
    let mut options = std::fs::OpenOptions::new();
    options.write(true).create_new(true);
    #[cfg(unix)]
    {
        use std::os::unix::fs::OpenOptionsExt;
        options.mode(0o600);
    }
    std::io::Write::write_all(&mut options.open(&temp)?, data)?;
    std::fs::rename(&temp, file)
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn asks_before_receiving_unless_told_otherwise() {
        let mut s = Settings::default();
        assert!(!s.auto_accepts("abc"));
        s.set("quickSaveFavorites", json!(true)).unwrap();
        assert!(!s.auto_accepts("abc"));
        s.favorites.insert("abc".into());
        assert!(s.auto_accepts("abc"));
        assert!(!s.auto_accepts("other"));
        s.set("quickSaveFavorites", json!(false)).unwrap();
        assert!(!s.auto_accepts("abc"));
        s.set("quickSave", json!(true)).unwrap();
        assert!(s.auto_accepts("other"));
    }

    #[test]
    fn rejects_values_it_does_not_know() {
        let mut s = Settings::default();
        assert!(s.set("downloadDir", json!("/tmp")).is_err());
        assert!(s.set("theme", json!("pink")).is_err());
        assert!(s.set("port", json!(80)).is_err());
        assert!(s.set("port", json!(70000)).is_err());
        assert!(s.set("quickSave", json!("yes")).is_err());
        assert!(!s.quick_save);
    }
}
