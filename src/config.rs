use serde::{Deserialize, Serialize};
use std::path::Path;

#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
#[serde(default)]
pub struct Config {
    pub hotkey: String,
    /// UI zoom, 0.7..=1.8
    pub scale: f32,
    /// panel background opacity, 0.3..=1.0
    pub opacity: f32,
    pub show_peak: bool,
    pub show_party: bool,
    pub sort_by_rank: bool,
}

impl Default for Config {
    fn default() -> Self {
        Config {
            hotkey: "Alt+F".into(),
            scale: 1.0,
            opacity: 0.92,
            show_peak: true,
            show_party: true,
            sort_by_rank: true,
        }
    }
}

impl Config {
    pub fn clamped(mut self) -> Config {
        let d = Config::default();
        self.scale = if self.scale.is_finite() { self.scale.clamp(0.7, 1.8) } else { d.scale };
        self.opacity = if self.opacity.is_finite() { self.opacity.clamp(0.3, 1.0) } else { d.opacity };
        self
    }
}

#[derive(Debug, Clone, PartialEq, Default)]
pub struct Hotkey {
    pub alt: bool,
    pub ctrl: bool,
    pub shift: bool,
    pub win: bool,
    /// Uppercase key name: "Z", "F1", "TAB", "SPACE", "5"
    pub key: String,
}

impl Config {
    pub fn load(path: &Path) -> Config {
        std::fs::read_to_string(path)
            .ok()
            .and_then(|s| toml::from_str::<Config>(&s).ok())
            .unwrap_or_default()
            .clamped()
    }
    pub fn save(&self, path: &Path) -> std::io::Result<()> {
        let s = toml::to_string_pretty(self)
            .map_err(|e| std::io::Error::new(std::io::ErrorKind::Other, e))?;
        std::fs::write(path, s)
    }
}

pub fn parse_hotkey(s: &str) -> Option<Hotkey> {
    let mut hk = Hotkey::default();
    let mut key: Option<String> = None;
    for part in s.split('+') {
        let p = part.trim().to_uppercase();
        match p.as_str() {
            "ALT" => hk.alt = true,
            "CTRL" | "CONTROL" => hk.ctrl = true,
            "SHIFT" => hk.shift = true,
            "WIN" | "META" | "SUPER" => hk.win = true,
            "" => return None,
            _ => {
                if key.is_some() {
                    return None;
                }
                key = Some(p);
            }
        }
    }
    let key = key?;
    let valid = (key.len() == 1 && key.chars().all(|c| c.is_ascii_alphanumeric()))
        || (key.starts_with('F') && key[1..].parse::<u8>().map_or(false, |n| (1..=24).contains(&n)))
        || matches!(key.as_str(), "SPACE" | "TAB" | "ENTER" | "ESCAPE" | "INSERT" | "DELETE" | "HOME" | "END" | "PAGEUP" | "PAGEDOWN");
    if !valid {
        return None;
    }
    hk.key = key;
    Some(hk)
}

/// Maps a parsed key ("Z", "5", "F1", "SPACE") to the W3C code name used by global-hotkey.
pub fn code_name(key: &str) -> String {
    match key {
        k if k.len() == 1 && k.chars().all(|c| c.is_ascii_alphabetic()) => format!("Key{k}"),
        k if k.len() == 1 => format!("Digit{k}"),
        "SPACE" => "Space".into(),
        "TAB" => "Tab".into(),
        "ENTER" => "Enter".into(),
        "ESCAPE" => "Escape".into(),
        "INSERT" => "Insert".into(),
        "DELETE" => "Delete".into(),
        "HOME" => "Home".into(),
        "END" => "End".into(),
        "PAGEUP" => "PageUp".into(),
        "PAGEDOWN" => "PageDown".into(),
        k => k.to_string(), // F1..F24
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn old_config_with_only_hotkey_keeps_new_defaults() {
        let p = tmp("old.toml");
        std::fs::write(&p, "hotkey = \"Alt+X\"").unwrap();
        let c = Config::load(&p);
        assert_eq!(c.hotkey, "Alt+X");
        assert_eq!((c.scale, c.show_peak, c.show_party, c.sort_by_rank), (1.0, true, true, true));
    }

    #[test]
    fn removed_keys_from_older_versions_are_ignored() {
        let p = tmp("legacy.toml");
        std::fs::write(&p, "hotkey = \"H\"\ngrab_focus = true\npos_x = 10.0\npos_y = 20.0\nscale = 1.2").unwrap();
        let c = Config::load(&p);
        assert_eq!((c.hotkey.as_str(), c.scale), ("H", 1.2));
    }

    #[test]
    fn values_are_clamped() {
        let c = Config { scale: 9.0, opacity: -1.0, ..Config::default() }.clamped();
        assert_eq!((c.scale, c.opacity), (1.8, 0.3));
        let c = Config { scale: f32::NAN, opacity: f32::NAN, ..Config::default() }.clamped();
        assert_eq!((c.scale, c.opacity), (1.0, 0.92));
    }

    #[test]
    fn code_names() {
        assert_eq!(code_name("Z"), "KeyZ");
        assert_eq!(code_name("5"), "Digit5");
        assert_eq!(code_name("F12"), "F12");
        assert_eq!(code_name("PAGEUP"), "PageUp");
    }

    fn tmp(name: &str) -> std::path::PathBuf {
        let p = std::env::temp_dir().join(format!("ovl-{}-{}", std::process::id(), name));
        let _ = std::fs::remove_file(&p);
        p
    }

    #[test]
    fn default_hotkey_is_alt_f() {
        assert_eq!(Config::default().hotkey, "Alt+F");
        let hk = parse_hotkey("Alt+Z").unwrap();
        assert!(hk.alt && !hk.ctrl && !hk.shift && hk.key == "Z");
    }

    #[test]
    fn missing_file_gives_default() {
        assert_eq!(Config::load(&tmp("missing.toml")), Config::default());
    }

    #[test]
    fn invalid_toml_falls_back_to_default() {
        let p = tmp("bad.toml");
        std::fs::write(&p, "hotkey = [[[").unwrap();
        assert_eq!(Config::load(&p), Config::default());
    }

    #[test]
    fn parse_combo_and_garbage() {
        let hk = parse_hotkey("ctrl + shift+f1").unwrap();
        assert!(hk.ctrl && hk.shift && !hk.alt && hk.key == "F1");
        assert!(parse_hotkey("garbage").is_none());
        assert!(parse_hotkey("Alt+").is_none());
        assert_eq!(parse_hotkey("H").unwrap().key, "H", "a single key is allowed");
        assert!(parse_hotkey("Alt+Shift").is_none());
    }

    #[test]
    fn roundtrip_save_load() {
        let p = tmp("rt.toml");
        let c = Config { hotkey: "Ctrl+Shift+F2".into(), scale: 1.25, opacity: 0.8, show_peak: false, show_party: false, sort_by_rank: false };
        c.save(&p).unwrap();
        assert_eq!(Config::load(&p), c);
    }
}
