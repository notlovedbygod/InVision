#![cfg_attr(all(windows, not(debug_assertions)), windows_subsystem = "windows")]

mod platform;
mod ui;

use invision_core::assets::Assets;
use invision_core::config::Config;
use invision_core::kd::{fetch_kd, KdStore};
use invision_core::model::Snapshot;
use invision_core::riot;
use std::sync::atomic::AtomicBool;
use std::sync::{Arc, Mutex, OnceLock};

fn config_path() -> std::path::PathBuf {
    std::env::current_exe()
        .ok()
        .and_then(|p| p.parent().map(|d| d.join("config.toml")))
        .unwrap_or_else(|| "config.toml".into())
}

fn main() -> eframe::Result<()> {
    let cfg_path = config_path();
    let cfg = Config::load(&cfg_path);
    let state = Arc::new(Mutex::new(Snapshot::offline(
        "Загрузка данных valorant-api…",
    )));
    let visible = Arc::new(AtomicBool::new(false));

    let options = eframe::NativeOptions {
        viewport: eframe::egui::ViewportBuilder::default()
            .with_inner_size([400.0, 300.0])
            .with_transparent(true)
            .with_decorations(false)
            .with_always_on_top()
            .with_taskbar(false)
            .with_active(false),
        ..Default::default()
    };

    eframe::run_native(
        "InVision",
        options,
        Box::new(move |cc| {
            egui_extras::install_image_loaders(&cc.egui_ctx);
            let platform = platform::Platform::new(&cfg, &cc.egui_ctx, visible.clone());

            #[cfg(windows)]
            {
                use raw_window_handle::{HasWindowHandle, RawWindowHandle};
                if let Ok(h) = cc.window_handle() {
                    if let RawWindowHandle::Win32(w) = h.as_raw() {
                        platform.set_click_through(w.hwnd.get());
                    }
                }
            }

            // no working hotkey -> start visible so the user can still see the error and use the tray
            if platform.active_hotkey().is_none() {
                visible.store(true, std::sync::atomic::Ordering::SeqCst);
            }

            // K/D is loaded on demand when a player's card is opened; it needs the client version from assets
            let version: Arc<OnceLock<String>> = Arc::new(OnceLock::new());
            let ver = version.clone();
            let kd = KdStore::new(Arc::new(move |puuid: &str| {
                let v = ver.get().ok_or("данные ещё загружаются")?;
                let lock = riot::read_lockfile(&riot::default_lockfile_path())
                    .ok_or("игра не запущена")?;
                let s = riot::local_session(&riot::ReqwestHttp::new(true), &lock, v)?;
                fetch_kd(&riot::ReqwestHttp::new(false), &s, puuid, 5)
            }));

            let st = state.clone();
            let ctx = cc.egui_ctx.clone();
            std::thread::spawn(move || {
                let assets = loop {
                    match Assets::fetch() {
                        Ok(a) => {
                            let _ = version.set(a.version.clone());
                            break Arc::new(a);
                        }
                        Err(e) => {
                            *st.lock().unwrap() = Snapshot::offline(&format!(
                                "Не удалось загрузить valorant-api: {e}. Повтор…"
                            ));
                            std::thread::sleep(std::time::Duration::from_secs(5));
                        }
                    }
                };
                let c2 = ctx.clone();
                let _h =
                    invision_core::poller::spawn(assets, st, Box::new(move || c2.request_repaint()));
                loop {
                    std::thread::park();
                }
            });

            Ok(Box::new(ui::OverlayApp::new(
                state, visible, cfg, platform, kd,
            )))
        }),
    )
}
