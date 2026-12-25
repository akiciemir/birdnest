use std::path::{Path, PathBuf};
use std::{env, fs, io};

use serde::{Deserialize, Serialize};

use crate::i18n::Lang;

const FILE: &str = "settings.json";

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Theme {
    #[default]
    System,
    Light,
    Dark,
}

/// Readable without a password, so nothing personal belongs here.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub language: Lang,
    pub theme: Theme,
    /// Whether people far away are reached. A Secret account does it either way.
    pub tor: bool,
    pub bluetooth: bool,
    /// Width and height of the window.
    pub window: [f32; 2],
}

impl Default for Config {
    fn default() -> Self {
        Config {
            language: Lang::of_windows(),
            theme: Theme::default(),
            tor: true,
            bluetooth: false,
            window: [1040.0, 680.0],
        }
    }
}

impl Config {
    /// A missing or damaged file gives the defaults.
    pub fn load(dir: &Path) -> Config {
        let bytes = fs::read(dir.join(FILE)).unwrap_or_default();
        serde_json::from_slice(&bytes).unwrap_or_default()
    }

    pub fn save(&self, dir: &Path) -> io::Result<()> {
        fs::write(dir.join(FILE), serde_json::to_vec_pretty(self)?)
    }
}

/// The folder of `BIRDNEST_DIR` if there is one. `None` stands for the usual folder.
pub fn chosen_dir() -> Option<PathBuf> {
    env::var_os("BIRDNEST_DIR")
        .filter(|dir| !dir.is_empty())
        .map(PathBuf::from)
}

/// # Panics
/// Without `USERPROFILE`, which Windows always sets.
pub fn usual_dir() -> PathBuf {
    let home = env::var_os("USERPROFILE").expect("USERPROFILE is not set");
    PathBuf::from(home).join(".config/aea/.birdnest")
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_settings_and_survives_a_damaged_file() {
        let dir = tempfile::tempdir().unwrap();
        assert_eq!(Config::load(dir.path()), Config::default());
        for language in [Lang::En, Lang::Tr] {
            let config = Config {
                language,
                theme: Theme::Dark,
                tor: false,
                bluetooth: true,
                window: [800.0, 600.5],
            };
            config.save(dir.path()).unwrap();
            assert_eq!(Config::load(dir.path()), config);
        }
        fs::write(dir.path().join(FILE), "{broken").unwrap();
        assert_eq!(Config::load(dir.path()), Config::default());
    }
}
