use serde::de::DeserializeOwned;
use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use std::sync::OnceLock;

use crate::{DEFAULT_FONT_SIZE, DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH};

const APP_DIR_NAME: &str = "notepad";
const PREFS_FILE: &str = "preferences.json";
const SESSION_FILE: &str = "session.json";

/// Picks the per-user config directory from the environment, falling back to
/// `legacy` when nothing usable is set. Pure, so it can be tested.
fn config_dir(env: impl Fn(&str) -> Option<PathBuf>, legacy: PathBuf) -> PathBuf {
    let base = if cfg!(windows) {
        env("APPDATA")
    } else {
        env("XDG_CONFIG_HOME")
            .filter(|p| p.is_absolute())
            .or_else(|| env("HOME").map(|home| home.join(".config")))
    };
    base.map(|base| base.join(APP_DIR_NAME)).unwrap_or(legacy)
}

/// Where settings used to live: next to the executable. Still read so an
/// existing install keeps its settings, but never written to again — it fails
/// under `Program Files`, which silently discarded every preference change.
fn legacy_dir() -> PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        .unwrap_or_else(|| PathBuf::from("."))
}

fn dir() -> &'static Path {
    static DIR: OnceLock<PathBuf> = OnceLock::new();
    DIR.get_or_init(|| {
        let dir = config_dir(
            |key| std::env::var_os(key).map(PathBuf::from),
            legacy_dir(),
        );
        let _ = std::fs::create_dir_all(&dir);
        dir
    })
}

/// Reads `primary`, falling back to the pre-%APPDATA% location.
fn load_json<T: Default + DeserializeOwned>(primary: &Path, legacy: &Path) -> T {
    let path = if primary.exists() { primary } else { legacy };
    std::fs::read_to_string(path)
        .ok()
        .and_then(|s| serde_json::from_str(&s).ok())
        .unwrap_or_default()
}

// --- User preferences ---

#[derive(Serialize, Deserialize)]
#[serde(default)]
pub struct UserPreferences {
    pub font_size: f32,
    pub font_family: String,
    pub dark_mode: bool,
    pub word_wrap: bool,
    pub window_width: f32,
    pub window_height: f32,
    pub restore_session: bool,
    pub show_line_numbers: bool,
    pub show_line_count: bool,
}

impl Default for UserPreferences {
    fn default() -> Self {
        Self {
            font_size: DEFAULT_FONT_SIZE,
            font_family: crate::DEFAULT_FONT_FAMILY.to_string(),
            dark_mode: false,
            word_wrap: true,
            window_width: DEFAULT_WINDOW_WIDTH,
            window_height: DEFAULT_WINDOW_HEIGHT,
            restore_session: true,
            show_line_numbers: true,
            show_line_count: true,
        }
    }
}

impl UserPreferences {
    pub fn path() -> PathBuf {
        dir().join(PREFS_FILE)
    }

    pub fn load() -> Self {
        load_json(&Self::path(), &legacy_dir().join(PREFS_FILE))
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), json);
        }
    }
}

// --- Session data ---

#[derive(Serialize, Deserialize, Clone, Debug)]
pub struct SessionTab {
    pub file_path: Option<PathBuf>,
    pub unsaved_content: Option<String>,
    pub is_modified: bool,
}

#[derive(Serialize, Deserialize, Default, Clone, Debug)]
pub struct SessionData {
    pub tabs: Vec<SessionTab>,
    pub active_tab: usize,
}

impl SessionData {
    pub fn path() -> PathBuf {
        dir().join(SESSION_FILE)
    }

    pub fn load() -> Self {
        load_json(&Self::path(), &legacy_dir().join(SESSION_FILE))
    }

    pub fn save(&self) {
        if let Ok(json) = serde_json::to_string_pretty(self) {
            let _ = std::fs::write(Self::path(), json);
        }
    }

    pub fn clear() {
        let _ = std::fs::remove_file(Self::path());
        // Also drop the pre-%APPDATA% copy, or it would be restored again on
        // every launch until a new session happens to be saved over it.
        let _ = std::fs::remove_file(legacy_dir().join(SESSION_FILE));
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::{DEFAULT_FONT_SIZE, DEFAULT_WINDOW_HEIGHT, DEFAULT_WINDOW_WIDTH};

    #[test]
    fn default_values() {
        let prefs = UserPreferences::default();
        assert_eq!(prefs.font_size, DEFAULT_FONT_SIZE);
        assert!(!prefs.dark_mode);
        assert!(prefs.word_wrap);
        assert_eq!(prefs.window_width, DEFAULT_WINDOW_WIDTH);
        assert_eq!(prefs.window_height, DEFAULT_WINDOW_HEIGHT);
        assert!(prefs.restore_session);
        assert!(prefs.show_line_numbers);
        assert!(prefs.show_line_count);
    }

    #[test]
    fn serde_round_trip() {
        let prefs = UserPreferences {
            font_size: 18.0,
            font_family: "Courier New".to_string(),
            dark_mode: true,
            word_wrap: false,
            window_width: 1024.0,
            window_height: 768.0,
            restore_session: false,
            show_line_numbers: false,
            show_line_count: false,
        };
        let json = serde_json::to_string(&prefs).unwrap();
        let restored: UserPreferences = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.font_size, 18.0);
        assert!(restored.dark_mode);
        assert!(!restored.word_wrap);
        assert_eq!(restored.window_width, 1024.0);
        assert_eq!(restored.window_height, 768.0);
        assert!(!restored.restore_session);
        assert!(!restored.show_line_numbers);
        assert!(!restored.show_line_count);
    }

    #[test]
    fn serde_backwards_compat() {
        // Old preferences.json without the newer keys deserializes with defaults
        let json = r#"{"font_size":14.0,"dark_mode":false,"word_wrap":true,"window_width":800.0,"window_height":600.0}"#;
        let prefs: UserPreferences = serde_json::from_str(json).unwrap();
        assert!(prefs.restore_session);
        assert!(prefs.show_line_numbers, "gutter stays on for existing users");
        assert!(prefs.show_line_count, "counter stays on for existing users");
    }

    // --- config_dir ---

    #[cfg(windows)]
    #[test]
    fn config_dir_uses_appdata() {
        let dir = config_dir(
            |key| (key == "APPDATA").then(|| PathBuf::from(r"C:\Users\x\AppData\Roaming")),
            PathBuf::from("legacy"),
        );
        assert_eq!(dir, PathBuf::from(r"C:\Users\x\AppData\Roaming\notepad"));
    }

    #[cfg(not(windows))]
    #[test]
    fn config_dir_uses_xdg_config_home() {
        let dir = config_dir(
            |key| (key == "XDG_CONFIG_HOME").then(|| PathBuf::from("/home/x/.config")),
            PathBuf::from("legacy"),
        );
        assert_eq!(dir, PathBuf::from("/home/x/.config/notepad"));
    }

    #[cfg(not(windows))]
    #[test]
    fn config_dir_falls_back_to_home() {
        let dir = config_dir(
            |key| (key == "HOME").then(|| PathBuf::from("/home/x")),
            PathBuf::from("legacy"),
        );
        assert_eq!(dir, PathBuf::from("/home/x/.config/notepad"));
    }

    #[cfg(not(windows))]
    #[test]
    fn config_dir_ignores_relative_xdg() {
        let dir = config_dir(
            |key| match key {
                "XDG_CONFIG_HOME" => Some(PathBuf::from("relative/path")),
                "HOME" => Some(PathBuf::from("/home/x")),
                _ => None,
            },
            PathBuf::from("legacy"),
        );
        assert_eq!(dir, PathBuf::from("/home/x/.config/notepad"));
    }

    #[test]
    fn config_dir_falls_back_to_legacy_when_unset() {
        let dir = config_dir(|_| None, PathBuf::from("legacy"));
        assert_eq!(dir, PathBuf::from("legacy"));
    }

    #[test]
    fn config_path_ends_in_app_dir() {
        assert!(UserPreferences::path().ends_with("notepad/preferences.json"));
        assert!(SessionData::path().ends_with("notepad/session.json"));
    }

    // --- load_json migration ---

    fn tmp(tag: &str) -> PathBuf {
        std::env::temp_dir().join(format!("notepad_prefs_{}_{tag}.json", std::process::id()))
    }

    #[test]
    fn load_json_prefers_primary() {
        let primary = tmp("primary");
        let legacy = tmp("primary_legacy");
        std::fs::write(&primary, r#"{"font_size":20.0}"#).unwrap();
        std::fs::write(&legacy, r#"{"font_size":9.0}"#).unwrap();

        let prefs: UserPreferences = load_json(&primary, &legacy);
        assert_eq!(prefs.font_size, 20.0);

        let _ = std::fs::remove_file(&primary);
        let _ = std::fs::remove_file(&legacy);
    }

    #[test]
    fn load_json_migrates_from_legacy() {
        let primary = tmp("absent_primary");
        let legacy = tmp("migrate_legacy");
        let _ = std::fs::remove_file(&primary);
        std::fs::write(&legacy, r#"{"font_size":22.0,"dark_mode":true}"#).unwrap();

        let prefs: UserPreferences = load_json(&primary, &legacy);
        assert_eq!(prefs.font_size, 22.0);
        assert!(prefs.dark_mode);

        let _ = std::fs::remove_file(&legacy);
    }

    #[test]
    fn load_json_defaults_when_neither_exists() {
        let missing = tmp("nothing_here");
        let _ = std::fs::remove_file(&missing);

        let prefs: UserPreferences = load_json(&missing, &missing);
        assert_eq!(prefs.font_size, DEFAULT_FONT_SIZE);
        assert!(prefs.restore_session);
    }

    #[test]
    fn session_data_round_trip() {
        let session = SessionData {
            tabs: vec![
                SessionTab {
                    file_path: Some(PathBuf::from("/tmp/test.txt")),
                    unsaved_content: None,
                    is_modified: false,
                },
                SessionTab {
                    file_path: None,
                    unsaved_content: Some("hello world".to_string()),
                    is_modified: true,
                },
            ],
            active_tab: 1,
        };
        let json = serde_json::to_string(&session).unwrap();
        let restored: SessionData = serde_json::from_str(&json).unwrap();
        assert_eq!(restored.tabs.len(), 2);
        assert_eq!(
            restored.tabs[0].file_path,
            Some(PathBuf::from("/tmp/test.txt"))
        );
        assert!(restored.tabs[0].unsaved_content.is_none());
        assert!(!restored.tabs[0].is_modified);
        assert!(restored.tabs[1].file_path.is_none());
        assert_eq!(
            restored.tabs[1].unsaved_content.as_deref(),
            Some("hello world")
        );
        assert!(restored.tabs[1].is_modified);
        assert_eq!(restored.active_tab, 1);
    }

    #[test]
    fn session_data_default_empty() {
        let session = SessionData::default();
        assert!(session.tabs.is_empty());
        assert_eq!(session.active_tab, 0);
    }
}
