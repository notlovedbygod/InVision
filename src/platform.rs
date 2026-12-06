//! OS-specific glue: hotkey + digit keys, game-focus detection, tray icon, click-through window.
//! The overlay never takes focus or the mouse from the game: it is a read-only view driven by keys.
//! Real implementation is Windows-only; other OSes get inert stubs so the UI still builds.
use invision_core::config::Config;
use std::sync::{atomic::AtomicBool, Arc};

#[derive(Debug, PartialEq, Clone, Copy)]
pub enum TrayAction {
    None,
    Toggle,
    Quit,
}

#[cfg(not(windows))]
pub use stub::Platform;
#[cfg(windows)]
pub use win::Platform;

#[cfg(not(windows))]
mod stub {
    use super::*;
    pub struct Platform {
        active: String,
    }
    impl Platform {
        pub fn new(cfg: &Config, _: &eframe::egui::Context, _: Arc<AtomicBool>) -> Platform {
            Platform {
                active: cfg.hotkey.clone(),
            }
        }
        pub fn active_hotkey(&self) -> Option<String> {
            Some(self.active.clone())
        }
        pub fn hotkey_error(&self) -> Option<String> {
            None
        }
        pub fn sync_hotkey(&mut self, _: bool) {}
        pub fn take_digit(&self) -> Option<u8> {
            None
        }
        pub fn game_focused(&self) -> bool {
            true
        }
        pub fn poll_tray(&mut self) -> TrayAction {
            TrayAction::None
        }
        pub fn set_click_through(&self, _: isize) {}
    }
}

#[cfg(windows)]
mod win {
    use super::*;
    use global_hotkey::hotkey::{Code, HotKey, Modifiers};
    use global_hotkey::{GlobalHotKeyEvent, GlobalHotKeyManager, HotKeyState};
    use invision_core::config::{code_name, parse_hotkey};
    use invision_core::focus::{decide, is_game_exe, is_game_title, vk_for_key, Action, Input};
    use std::str::FromStr;
    use std::sync::atomic::{AtomicI32, AtomicIsize, AtomicU16, AtomicU8, Ordering};
    use std::sync::Mutex;
    use std::time::{Duration, Instant};
    use tray_icon::menu::{Menu, MenuEvent, MenuItem};
    use tray_icon::{Icon, TrayIcon, TrayIconBuilder};
    use windows_sys::Win32::Foundation::{CloseHandle, HWND, LPARAM, LRESULT, RECT, WPARAM};
    use windows_sys::Win32::Graphics::Gdi::{
        GetMonitorInfoW, MonitorFromWindow, MONITORINFO, MONITOR_DEFAULTTOPRIMARY,
    };
    use windows_sys::Win32::System::LibraryLoader::GetModuleHandleW;
    use windows_sys::Win32::System::Threading::{
        OpenProcess, QueryFullProcessImageNameW, PROCESS_QUERY_LIMITED_INFORMATION,
    };
    use windows_sys::Win32::UI::WindowsAndMessaging::{
        CallNextHookEx, GetForegroundWindow, GetMessageW, GetWindowLongPtrW, GetWindowRect,
        GetWindowTextW, GetWindowThreadProcessId, SetWindowLongPtrW, SetWindowPos,
        SetWindowsHookExW, GWL_EXSTYLE, HWND_TOPMOST, KBDLLHOOKSTRUCT, MSG, SWP_NOACTIVATE,
        SWP_NOOWNERZORDER, WH_KEYBOARD_LL, WM_KEYDOWN, WM_KEYUP, WM_SYSKEYDOWN, WM_SYSKEYUP,
        WS_EX_LAYERED, WS_EX_NOACTIVATE, WS_EX_TOOLWINDOW, WS_EX_TRANSPARENT,
    };

    const CHANNEL_URL: &str = "https://t.me/NotLovedByGod";

    /// Opens the Telegram channel in the default browser. The overlay runs as administrator; handing the URL to
    /// explorer.exe lets the already running (non-elevated) shell open it, so the browser does not start elevated.
    fn open_channel() {
        let _ = std::process::Command::new("explorer.exe").arg(CHANNEL_URL).spawn();
    }

    fn to_hotkey(s: &str) -> Option<HotKey> {
        let hk = parse_hotkey(s)?;
        let mut m = Modifiers::empty();
        if hk.alt {
            m |= Modifiers::ALT;
        }
        if hk.ctrl {
            m |= Modifiers::CONTROL;
        }
        if hk.shift {
            m |= Modifiers::SHIFT;
        }
        if hk.win {
            m |= Modifiers::SUPER;
        }
        let code = Code::from_str(&code_name(&hk.key)).ok()?;
        Some(HotKey::new(if m.is_empty() { None } else { Some(m) }, code))
    }

    // ---- low-level keyboard hook (own process, no injection). Sees the toggle hotkey and, while the panel
    // is open, swallows digit keys so the game does not switch weapons. State lives in statics because the
    // callback has no context.
    static HK_PRESSED: AtomicBool = AtomicBool::new(false);
    static HK_VK: AtomicI32 = AtomicI32::new(0);
    static HK_MODS: AtomicU8 = AtomicU8::new(0);
    static MODS: AtomicU8 = AtomicU8::new(0);
    static PANEL_OPEN: AtomicBool = AtomicBool::new(false);
    /// last digit pressed (-1 = none)
    static PENDING_DIGIT: AtomicI32 = AtomicI32::new(-1);
    static DIGITS_DOWN: AtomicU16 = AtomicU16::new(0);

    unsafe extern "system" fn ll_proc(code: i32, wparam: WPARAM, lparam: LPARAM) -> LRESULT {
        if code >= 0 {
            let k = &*(lparam as *const KBDLLHOOKSTRUCT);
            let vk = k.vkCode as i32;
            let m = wparam as u32;
            let is_down = m == WM_KEYDOWN || m == WM_SYSKEYDOWN;
            let is_up = m == WM_KEYUP || m == WM_SYSKEYUP;
            let bit = match vk {
                0x12 | 0xA4 | 0xA5 => 1u8,
                0x11 | 0xA2 | 0xA3 => 2,
                0x10 | 0xA0 | 0xA1 => 4,
                0x5B | 0x5C => 8,
                _ => 0,
            };
            if (0x30..=0x39).contains(&vk)
                && PANEL_OPEN.load(Ordering::SeqCst)
                && MODS.load(Ordering::SeqCst) == 0
            {
                let mask = 1u16 << (vk - 0x30);
                if is_down {
                    // ignore auto-repeat while the key is held
                    if DIGITS_DOWN.fetch_or(mask, Ordering::SeqCst) & mask == 0 {
                        PENDING_DIGIT.store(vk - 0x30, Ordering::SeqCst);
                    }
                } else if is_up {
                    DIGITS_DOWN.fetch_and(!mask, Ordering::SeqCst);
                }
                return 1;
            }
            if bit != 0 {
                if is_down {
                    MODS.fetch_or(bit, Ordering::SeqCst);
                } else if is_up {
                    MODS.fetch_and(!bit, Ordering::SeqCst);
                }
            } else if is_down
                && vk == HK_VK.load(Ordering::SeqCst)
                && MODS.load(Ordering::SeqCst) == HK_MODS.load(Ordering::SeqCst)
            {
                HK_PRESSED.store(true, Ordering::SeqCst);
            }
        }
        CallNextHookEx(std::ptr::null_mut(), code, wparam, lparam)
    }

    fn start_keyboard_hook() {
        std::thread::spawn(|| unsafe {
            let hmod = GetModuleHandleW(std::ptr::null());
            let h = SetWindowsHookExW(WH_KEYBOARD_LL, Some(ll_proc), hmod, 0);
            log(&format!("keyboard hook installed: {}", !h.is_null()));
            if h.is_null() {
                return;
            }
            let mut msg: MSG = std::mem::zeroed();
            while GetMessageW(&mut msg, std::ptr::null_mut(), 0, 0) > 0 {}
        });
    }

    fn title_of(h: isize) -> String {
        let mut buf = [0u16; 128];
        let n = unsafe { GetWindowTextW(h as HWND, buf.as_mut_ptr(), buf.len() as i32) };
        if n <= 0 {
            return String::new();
        }
        String::from_utf16_lossy(&buf[..n as usize])
    }

    fn exe_of(h: isize) -> String {
        unsafe {
            let mut pid = 0u32;
            GetWindowThreadProcessId(h as HWND, &mut pid);
            if pid == 0 {
                return String::new();
            }
            let proc = OpenProcess(PROCESS_QUERY_LIMITED_INFORMATION, 0, pid);
            if proc.is_null() {
                return String::new();
            }
            let mut buf = [0u16; 520];
            let mut len = buf.len() as u32;
            let ok = QueryFullProcessImageNameW(proc, 0, buf.as_mut_ptr(), &mut len);
            CloseHandle(proc);
            if ok == 0 {
                return String::new();
            }
            String::from_utf16_lossy(&buf[..len as usize])
        }
    }

    fn log(line: &str) {
        use std::io::Write;
        if let Some(dir) = std::env::current_exe()
            .ok()
            .and_then(|p| p.parent().map(|d| d.to_path_buf()))
        {
            if let Ok(mut f) = std::fs::OpenOptions::new()
                .create(true)
                .append(true)
                .open(dir.join("invision-debug.log"))
            {
                let _ = writeln!(f, "{line}");
            }
        }
    }

    /// Click-through, never activates, hidden from Alt+Tab. Re-applied periodically because winit may rewrite it.
    fn enforce_style(me: isize) {
        unsafe {
            let h = me as HWND;
            let cur = GetWindowLongPtrW(h, GWL_EXSTYLE) as u32;
            let want =
                cur | WS_EX_TOOLWINDOW | WS_EX_LAYERED | WS_EX_NOACTIVATE | WS_EX_TRANSPARENT;
            if cur != want {
                SetWindowLongPtrW(h, GWL_EXSTYLE, want as isize);
            }
        }
    }

    /// Covers the whole monitor that `target` is on (transparent, so only the drawn panel is visible).
    /// The window is never moved or resized by egui, so it is never activated and never steals focus.
    fn fit_to_monitor(me: isize, target: isize) {
        unsafe {
            let mon = MonitorFromWindow(target as HWND, MONITOR_DEFAULTTOPRIMARY);
            let mut mi: MONITORINFO = std::mem::zeroed();
            mi.cbSize = std::mem::size_of::<MONITORINFO>() as u32;
            if GetMonitorInfoW(mon, &mut mi) == 0 {
                return;
            }
            let m = mi.rcMonitor;
            let mut r = RECT {
                left: 0,
                top: 0,
                right: 0,
                bottom: 0,
            };
            GetWindowRect(me as HWND, &mut r);
            if (r.left, r.top, r.right, r.bottom) != (m.left, m.top, m.right, m.bottom) {
                SetWindowPos(
                    me as HWND,
                    HWND_TOPMOST,
                    m.left,
                    m.top,
                    m.right - m.left,
                    m.bottom - m.top,
                    SWP_NOACTIVATE | SWP_NOOWNERZORDER,
                );
            }
        }
    }

    pub struct Platform {
        manager: Option<GlobalHotKeyManager>,
        wanted: Option<HotKey>,
        registered: bool,
        pressed: Arc<AtomicBool>,
        digit_ids: Arc<Mutex<Vec<(u32, i32)>>>,
        digit_keys: Vec<HotKey>,
        last_digit: Mutex<(i32, Instant)>,
        hwnd: Arc<AtomicIsize>,
        game_focus: Arc<AtomicBool>,
        _tray: Option<TrayIcon>,
        toggle_id: Option<tray_icon::menu::MenuId>,
        channel_id: Option<tray_icon::menu::MenuId>,
        quit_id: Option<tray_icon::menu::MenuId>,
        active: Option<String>,
        error: Option<String>,
    }

    impl Platform {
        pub fn new(
            cfg: &Config,
            ctx: &eframe::egui::Context,
            visible: Arc<AtomicBool>,
        ) -> Platform {
            let mut p = Platform {
                manager: GlobalHotKeyManager::new().ok(),
                wanted: None,
                registered: false,
                pressed: Arc::new(AtomicBool::new(false)),
                digit_ids: Arc::new(Mutex::new(Vec::new())),
                digit_keys: Vec::new(),
                last_digit: Mutex::new((-1, Instant::now())),
                hwnd: Arc::new(AtomicIsize::new(0)),
                game_focus: Arc::new(AtomicBool::new(false)),
                _tray: None,
                toggle_id: None,
                channel_id: None,
                quit_id: None,
                active: None,
                error: None,
            };
            if let Err(e) = p.rebind(&cfg.hotkey) {
                let default = Config::default().hotkey;
                p.error = Some(match p.rebind(&default) {
                    Ok(()) => format!("{e}. Используется {default}"),
                    Err(e2) => format!("{e}. {e2}"),
                });
            }

            start_keyboard_hook();
            // System hotkey events only raise flags; the poll thread below decides what to do with them.
            let (flag, ctx3, ids) = (p.pressed.clone(), ctx.clone(), p.digit_ids.clone());
            std::thread::spawn(move || {
                while let Ok(ev) = GlobalHotKeyEvent::receiver().recv() {
                    if ev.state == HotKeyState::Pressed {
                        let digit = ids
                            .lock()
                            .unwrap()
                            .iter()
                            .find(|(id, _)| *id == ev.id)
                            .map(|(_, d)| *d);
                        match digit {
                            Some(d) => PENDING_DIGIT.store(d, Ordering::SeqCst),
                            None => flag.store(true, Ordering::SeqCst),
                        }
                        ctx3.request_repaint();
                    }
                }
            });

            // Focus polling: the panel opens only while the game window is focused and closes when the user
            // switches to another program.
            let (pressed, hwnd, game_focus, ctx2) = (
                p.pressed.clone(),
                p.hwnd.clone(),
                p.game_focus.clone(),
                ctx.clone(),
            );
            std::thread::spawn(move || {
                let mut last_fg = 0isize;
                let mut last_fire = Instant::now() - Duration::from_secs(5);
                let mut shown_at = Instant::now();
                let mut was_game = false;
                let mut last_game = 0isize;
                let mut tick = 0u32;
                loop {
                    tick = tick.wrapping_add(1);
                    std::thread::sleep(Duration::from_millis(20));
                    let fg = unsafe { GetForegroundWindow() } as isize;
                    let me = hwnd.load(Ordering::SeqCst);
                    let (title, exe) = if fg != 0 && fg != me {
                        (title_of(fg), exe_of(fg))
                    } else {
                        (String::new(), String::new())
                    };
                    let game_focused =
                        fg != 0 && fg != me && (is_game_title(&title) || is_game_exe(&exe));
                    if fg != last_fg {
                        last_fg = fg;
                        log(&format!(
                            "focus: title={title:?} exe={exe:?} game={game_focused}"
                        ));
                    }
                    game_focus.store(game_focused, Ordering::SeqCst);
                    if game_focused {
                        last_game = fg;
                    }
                    if me != 0 && tick % 25 == 0 {
                        enforce_style(me);
                        fit_to_monitor(me, if last_game != 0 { last_game } else { me });
                    }
                    if game_focused != was_game {
                        was_game = game_focused;
                        ctx2.request_repaint(); // show/hide the status badge
                    }
                    if PENDING_DIGIT.load(Ordering::SeqCst) >= 0 {
                        ctx2.request_repaint();
                    }
                    let raw = pressed.swap(false, Ordering::SeqCst)
                        | HK_PRESSED.swap(false, Ordering::SeqCst);
                    // both paths may report the same keypress: act once per 400 ms
                    let edge = raw && last_fire.elapsed() > Duration::from_millis(400);
                    if edge {
                        last_fire = Instant::now();
                    }
                    let vis = visible.load(Ordering::SeqCst);
                    let input = Input {
                        pressed_edge: edge,
                        visible: vis,
                        game_focused,
                        overlay_focused: fg != 0 && fg == me,
                        since_show_ms: shown_at.elapsed().as_millis(),
                    };
                    match decide(&input) {
                        Action::Show => {
                            shown_at = Instant::now();
                            visible.store(true, Ordering::SeqCst);
                            ctx2.request_repaint();
                        }
                        Action::Hide => {
                            visible.store(false, Ordering::SeqCst);
                            ctx2.request_repaint();
                        }
                        Action::None => {}
                    }
                }
            });

            let menu = Menu::new();
            let toggle = MenuItem::new("Показать / скрыть", true, None);
            let channel = MenuItem::new("Телеграм-канал", true, None);
            let quit = MenuItem::new("Выход", true, None);
            let _ = menu.append(&toggle);
            let _ = menu.append(&channel);
            let _ = menu.append(&quit);
            let rgba = include_bytes!("../assets/tray32.rgba").to_vec();
            if let Ok(icon) = Icon::from_rgba(rgba, 32, 32) {
                p._tray = TrayIconBuilder::new()
                    .with_menu(Box::new(menu))
                    .with_tooltip("InVision")
                    .with_icon(icon)
                    .build()
                    .ok();
            }
            p.toggle_id = Some(toggle.id().clone());
            p.channel_id = Some(channel.id().clone());
            p.quit_id = Some(quit.id().clone());
            p
        }

        fn rebind(&mut self, s: &str) -> Result<(), String> {
            let new = to_hotkey(s).ok_or_else(|| format!("Неверное сочетание: {s}"))?;
            if self.manager.is_none() {
                return Err("Глобальные хоткеи недоступны".into());
            }
            if let Some(hk) = parse_hotkey(s) {
                HK_VK.store(vk_for_key(&hk.key).unwrap_or(0), Ordering::SeqCst);
                let mods = (hk.alt as u8)
                    | ((hk.ctrl as u8) << 1)
                    | ((hk.shift as u8) << 2)
                    | ((hk.win as u8) << 3);
                HK_MODS.store(mods, Ordering::SeqCst);
            }
            self.wanted = Some(new);
            self.active = Some(s.to_string());
            self.error = None;
            Ok(())
        }

        pub fn active_hotkey(&self) -> Option<String> {
            self.active.clone()
        }

        pub fn hotkey_error(&self) -> Option<String> {
            self.error.clone()
        }

        /// True while the VALORANT window is the foreground window.
        pub fn game_focused(&self) -> bool {
            self.game_focus.load(Ordering::SeqCst)
        }

        /// Digit (0-9) pressed since the last call. The hook and the system hotkey may both report one
        /// keypress, so the same digit within 250 ms counts once.
        pub fn take_digit(&self) -> Option<u8> {
            let d = PENDING_DIGIT.swap(-1, Ordering::SeqCst);
            if d < 0 {
                return None;
            }
            let mut last = self.last_digit.lock().unwrap();
            if last.0 == d && last.1.elapsed() < Duration::from_millis(250) {
                return None;
            }
            *last = (d, Instant::now());
            Some(d as u8)
        }

        /// The toggle hotkey is registered only while the game is focused or the panel is open, so the
        /// combination still works normally in other programs. Digits are captured only while the panel is open.
        pub fn sync_hotkey(&mut self, panel_visible: bool) {
            PANEL_OPEN.store(panel_visible, Ordering::SeqCst);
            let Some(m) = self.manager.as_ref() else {
                return;
            };
            if panel_visible && self.digit_keys.is_empty() {
                for d in 0..=9 {
                    if let Ok(c) = Code::from_str(&format!("Digit{d}")) {
                        let hk = HotKey::new(None, c);
                        if m.register(hk).is_ok() {
                            self.digit_ids.lock().unwrap().push((hk.id(), d));
                            self.digit_keys.push(hk);
                        }
                    }
                }
            } else if !panel_visible && !self.digit_keys.is_empty() {
                for hk in self.digit_keys.drain(..) {
                    let _ = m.unregister(hk);
                }
                self.digit_ids.lock().unwrap().clear();
            }
            let want = panel_visible || self.game_focus.load(Ordering::SeqCst);
            let Some(hk) = self.wanted else { return };
            if want && !self.registered {
                match m.register(hk) {
                    Ok(()) => {
                        self.registered = true;
                        self.error = None;
                    }
                    Err(e) => {
                        log(&format!("RegisterHotKey failed: {e}"));
                        self.error = Some(format!(
                            "Не удалось занять {}: {e}",
                            self.active.clone().unwrap_or_default()
                        ));
                    }
                }
            } else if !want && self.registered {
                let _ = m.unregister(hk);
                self.registered = false;
            }
        }

        pub fn poll_tray(&mut self) -> TrayAction {
            while let Ok(ev) = MenuEvent::receiver().try_recv() {
                if Some(&ev.id) == self.quit_id.as_ref() {
                    return TrayAction::Quit;
                }
                if Some(&ev.id) == self.toggle_id.as_ref() {
                    return TrayAction::Toggle;
                }
                if Some(&ev.id) == self.channel_id.as_ref() {
                    open_channel();
                }
            }
            TrayAction::None
        }

        /// Makes the window permanently click-through and non-activating and stretches it over the monitor:
        /// it never takes focus or the mouse from the game.
        pub fn set_click_through(&self, hwnd: isize) {
            self.hwnd.store(hwnd, Ordering::SeqCst);
            enforce_style(hwnd);
            fit_to_monitor(hwnd, hwnd);
        }
    }
}
