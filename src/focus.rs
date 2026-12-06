//! Pure decision logic for "hotkey works only while the game has focus" (the Windows glue lives in platform.rs).

/// Windows virtual-key code for a key name produced by `parse_hotkey` (upper-case).
pub fn vk_for_key(key: &str) -> Option<i32> {
    let b = key.as_bytes();
    if b.len() == 1 && b[0].is_ascii_alphanumeric() {
        return Some(b[0].to_ascii_uppercase() as i32);
    }
    if let Some(n) = key.strip_prefix('F').and_then(|r| r.parse::<i32>().ok()) {
        if (1..=24).contains(&n) {
            return Some(0x6F + n);
        }
    }
    Some(match key {
        "SPACE" => 0x20,
        "TAB" => 0x09,
        "ENTER" => 0x0D,
        "ESCAPE" => 0x1B,
        "INSERT" => 0x2D,
        "DELETE" => 0x2E,
        "HOME" => 0x24,
        "END" => 0x23,
        "PAGEUP" => 0x21,
        "PAGEDOWN" => 0x22,
        _ => return None,
    })
}

/// The Valorant game window is titled "VALORANT" (sometimes padded or suffixed); our own window and
/// the Riot client are not the game.
pub fn is_game_title(title: &str) -> bool {
    let t = title.trim().to_lowercase();
    t.starts_with("valorant") && !t.contains("overlay") && !t.contains("inspector")
}

/// Executable of the game process (used when the title is not enough).
pub fn is_game_exe(path: &str) -> bool {
    let p = path.to_lowercase();
    p.ends_with("valorant-win64-shipping.exe")
}

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum Action {
    None,
    Show,
    Hide,
}

pub struct Input {
    pub pressed_edge: bool,
    pub visible: bool,
    pub game_focused: bool,
    pub overlay_focused: bool,
    /// ms since the panel was last shown
    pub since_show_ms: u128,
}

/// Grace period after showing: focus is still moving from the game to the panel.
const GRACE_MS: u128 = 800;

pub fn decide(i: &Input) -> Action {
    if i.pressed_edge {
        if i.visible {
            return Action::Hide;
        }
        if i.game_focused {
            return Action::Show;
        }
        return Action::None;
    }
    // user switched to another app: close the panel instead of leaving it floating over it
    if i.visible && !i.game_focused && !i.overlay_focused && i.since_show_ms > GRACE_MS {
        return Action::Hide;
    }
    Action::None
}

#[cfg(test)]
mod tests {
    use super::*;

    fn inp(edge: bool, visible: bool, game: bool, ours: bool, ms: u128) -> Input {
        Input { pressed_edge: edge, visible, game_focused: game, overlay_focused: ours, since_show_ms: ms }
    }

    #[test]
    fn vk_codes() {
        assert_eq!(vk_for_key("Z"), Some(0x5A));
        assert_eq!(vk_for_key("7"), Some(0x37));
        assert_eq!(vk_for_key("F1"), Some(0x70));
        assert_eq!(vk_for_key("F12"), Some(0x7B));
        assert_eq!(vk_for_key("F24"), Some(0x87));
        assert_eq!(vk_for_key("SPACE"), Some(0x20));
        assert_eq!(vk_for_key("F25"), None);
        assert_eq!(vk_for_key("??"), None);
    }

    #[test]
    fn game_title_detection() {
        assert!(is_game_title("VALORANT  "));
        assert!(is_game_title("Valorant"));
        assert!(!is_game_title("Valorant Overlay"));
        assert!(!is_game_title("Riot Client"));
        assert!(!is_game_title(""));
        assert!(is_game_title("VALORANT - something"));
        assert!(is_game_exe("C:\\Riot Games\\VALORANT\\live\\ShooterGame\\Binaries\\Win64\\VALORANT-Win64-Shipping.exe"));
        assert!(!is_game_exe("C:\\Windows\\explorer.exe"));
    }

    #[test]
    fn hotkey_opens_only_in_game() {
        assert_eq!(decide(&inp(true, false, true, false, 0)), Action::Show);
        assert_eq!(decide(&inp(true, false, false, false, 0)), Action::None);
    }

    #[test]
    fn hotkey_closes_from_game_or_panel() {
        assert_eq!(decide(&inp(true, true, true, false, 5000)), Action::Hide);
        assert_eq!(decide(&inp(true, true, false, true, 5000)), Action::Hide);
    }

    #[test]
    fn closes_when_user_leaves_after_grace() {
        assert_eq!(decide(&inp(false, true, false, false, 200)), Action::None);
        assert_eq!(decide(&inp(false, true, false, false, 2000)), Action::Hide);
        assert_eq!(decide(&inp(false, true, false, true, 2000)), Action::None);
        assert_eq!(decide(&inp(false, true, true, false, 2000)), Action::None);
        assert_eq!(decide(&inp(false, false, false, false, 2000)), Action::None);
    }
}
