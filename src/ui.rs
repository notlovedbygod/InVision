//! Read-only overlay UI: player list (layout A) and a player card opened with digit keys.
use crate::platform::{Platform, TrayAction};
use eframe::egui::{self, Align2, Color32, FontId, Rect, RichText, Stroke, Vec2};
use invision_core::config::Config;
use invision_core::kd::{KdState, KdStore};
use invision_core::model::{Snapshot, Status, WeaponSkin};
use invision_core::viewmodel::{
    collection, digit_label, party_mates, rows, select_by_digit, skin_label, RowVm,
};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};
use std::time::Duration;

const PALETTE: [Color32; 6] = [
    Color32::from_rgb(255, 99, 132),
    Color32::from_rgb(54, 162, 235),
    Color32::from_rgb(255, 206, 86),
    Color32::from_rgb(75, 192, 192),
    Color32::from_rgb(153, 102, 255),
    Color32::from_rgb(255, 159, 64),
];
const COL_W: f32 = 330.0;
const GAP: f32 = 14.0;
/// content width of the panel (list and card use the same width so the panel does not jump)
const PANEL_W: f32 = 2.0 * COL_W + GAP;
const MARGIN: f32 = 12.0;
const ACCENT: Color32 = Color32::from_rgb(255, 70, 85);
const ALLY: Color32 = Color32::from_rgb(110, 200, 255);
const ENEMY: Color32 = Color32::from_rgb(255, 120, 120);
const MUTED: Color32 = Color32::from_gray(150);
const BOX: Color32 = Color32::from_rgba_premultiplied(12, 12, 12, 12);
const SLOT_GAP: f32 = 10.0;
const SLOT_H: f32 = 58.0;
const PROMO: &str = "тгк: t.me/NotLovedByGod";

pub struct OverlayApp {
    state: Arc<Mutex<Snapshot>>,
    visible: Arc<AtomicBool>,
    last_visible: bool,
    cfg: Config,
    platform: Platform,
    kd: KdStore,
    /// puuid of the player whose card is open
    selected: Option<String>,
    applied_scale: f32,
}

impl OverlayApp {
    pub fn new(
        state: Arc<Mutex<Snapshot>>,
        visible: Arc<AtomicBool>,
        cfg: Config,
        platform: Platform,
        kd: KdStore,
    ) -> Self {
        OverlayApp {
            state,
            visible,
            last_visible: false,
            cfg,
            platform,
            kd,
            selected: None,
            applied_scale: 0.0,
        }
    }

    fn digit_badge(ui: &mut egui::Ui, c: char) {
        let (r, _) = ui.allocate_exact_size(Vec2::splat(18.0), egui::Sense::hover());
        ui.painter()
            .rect_filled(r, 4.0, Color32::from_white_alpha(28));
        ui.painter().text(
            r.center(),
            Align2::CENTER_CENTER,
            c,
            FontId::proportional(12.0),
            Color32::from_gray(220),
        );
    }

    fn icon(ui: &mut egui::Ui, url: &Option<String>, size: f32, rounding: f32) {
        match url {
            Some(u) => {
                ui.add(
                    egui::Image::new(u.as_str())
                        .fit_to_exact_size(Vec2::splat(size))
                        .rounding(rounding),
                );
            }
            None => {
                ui.add_space(size);
            }
        }
    }

    fn row_ui(ui: &mut egui::Ui, r: &RowVm, digit: Option<char>) {
        egui::Frame::none()
            .fill(Color32::from_white_alpha(9))
            .rounding(6.0)
            .inner_margin(egui::Margin::symmetric(7.0, 5.0))
            .show(ui, |ui| {
                ui.set_width(COL_W - 14.0);
                ui.horizontal(|ui| {
                    ui.spacing_mut().item_spacing.x = 8.0;
                    if let Some(c) = digit {
                        Self::digit_badge(ui, c);
                    }
                    let (stripe, _) =
                        ui.allocate_exact_size(Vec2::new(3.0, 34.0), egui::Sense::hover());
                    if let Some(c) = r.party_color {
                        ui.painter()
                            .rect_filled(stripe, 2.0, PALETTE[c % PALETTE.len()]);
                    }
                    Self::icon(ui, &r.agent_icon, 34.0, 5.0);
                    ui.allocate_ui(Vec2::new(118.0, 34.0), |ui| {
                        ui.vertical(|ui| {
                            ui.spacing_mut().item_spacing.y = 1.0;
                            let col = if r.is_me {
                                Color32::from_rgb(120, 230, 150)
                            } else {
                                Color32::WHITE
                            };
                            ui.add(
                                egui::Label::new(
                                    RichText::new(&r.name).size(14.0).strong().color(col),
                                )
                                .truncate(),
                            );
                            ui.label(RichText::new(&r.agent_name).size(11.5).color(MUTED));
                        });
                    });
                    ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                        ui.spacing_mut().item_spacing.x = 7.0;
                        ui.allocate_ui(Vec2::new(84.0, 34.0), |ui| {
                            ui.vertical(|ui| {
                                ui.spacing_mut().item_spacing.y = 1.0;
                                ui.label(
                                    RichText::new(&r.rank_name)
                                        .size(13.0)
                                        .strong()
                                        .color(Color32::WHITE),
                                );
                                if !r.rr_text.is_empty() {
                                    ui.label(RichText::new(&r.rr_text).size(11.5).color(MUTED));
                                }
                            });
                        });
                        Self::icon(ui, &r.rank_icon, 32.0, 0.0);
                    });
                });
            });
    }

    fn team_column(ui: &mut egui::Ui, team: &[RowVm], ally: bool) {
        ui.vertical(|ui| {
            ui.set_width(COL_W);
            let (line, _) = ui.allocate_exact_size(Vec2::new(COL_W, 2.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(line, 1.0, if ally { ALLY } else { ENEMY });
            ui.add_space(2.0);
            for (i, r) in team.iter().enumerate() {
                Self::row_ui(ui, r, digit_label(ally, i));
            }
        });
    }

    fn stat_box(ui: &mut egui::Ui, w: f32, add: impl FnOnce(&mut egui::Ui)) {
        egui::Frame::none()
            .fill(BOX)
            .rounding(8.0)
            .inner_margin(egui::Margin::symmetric(10.0, 7.0))
            .show(ui, |ui| {
                ui.set_width(w - 20.0);
                ui.set_height(38.0);
                add(ui);
            });
    }

    fn card_ui(&self, ui: &mut egui::Ui, r: &RowVm, ally: bool, mates: &[char]) {
        // header: team colour edge, agent, name, level, party mates
        ui.horizontal(|ui| {
            let (edge, _) = ui.allocate_exact_size(Vec2::new(3.0, 48.0), egui::Sense::hover());
            ui.painter()
                .rect_filled(edge, 1.0, if ally { ALLY } else { ENEMY });
            Self::icon(ui, &r.agent_icon, 48.0, 6.0);
            ui.vertical(|ui| {
                ui.spacing_mut().item_spacing.y = 2.0;
                let col = if r.is_me {
                    Color32::from_rgb(120, 230, 150)
                } else {
                    Color32::WHITE
                };
                ui.label(RichText::new(&r.name).size(18.0).strong().color(col));
                ui.label(
                    RichText::new(format!("{} · {} ур.", r.agent_name, r.level))
                        .size(12.5)
                        .color(MUTED),
                );
            });
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                ui.spacing_mut().item_spacing.x = 4.0;
                for c in mates.iter().rev() {
                    Self::digit_badge(ui, *c);
                }
            });
        });
        ui.add_space(4.0);

        // stats: rank | peak | K/D
        let w = (PANEL_W - 2.0 * 8.0) / 3.0;
        ui.horizontal(|ui| {
            ui.spacing_mut().item_spacing.x = 8.0;
            Self::stat_box(ui, w, |ui| {
                ui.horizontal(|ui| {
                    Self::icon(ui, &r.rank_icon, 36.0, 0.0);
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(
                            RichText::new(&r.rank_name)
                                .size(15.0)
                                .strong()
                                .color(Color32::WHITE),
                        );
                        if !r.rr_text.is_empty() {
                            ui.label(RichText::new(&r.rr_text).size(12.0).color(MUTED));
                        }
                    });
                });
            });
            Self::stat_box(ui, w, |ui| {
                ui.horizontal(|ui| {
                    if !r.peak_name.is_empty() {
                        Self::icon(ui, &r.peak_icon, 36.0, 0.0);
                    }
                    ui.vertical(|ui| {
                        ui.spacing_mut().item_spacing.y = 1.0;
                        ui.label(RichText::new("Пик").size(12.0).color(MUTED));
                        let peak = if r.peak_name.is_empty() {
                            "—"
                        } else {
                            r.peak_name.as_str()
                        };
                        ui.label(
                            RichText::new(peak)
                                .size(15.0)
                                .strong()
                                .color(Color32::WHITE),
                        );
                    });
                });
            });
            let kd = match self.kd.get(&r.puuid) {
                Some(KdState::Done(k)) => k.short(),
                Some(KdState::Failed(_)) => "—".to_string(),
                Some(KdState::Loading) | None => "…".to_string(),
            };
            Self::stat_box(ui, w, |ui| {
                ui.vertical(|ui| {
                    ui.spacing_mut().item_spacing.y = 1.0;
                    ui.label(RichText::new("K/D").size(12.0).color(MUTED));
                    ui.label(RichText::new(kd).size(15.0).strong().color(Color32::WHITE));
                });
            });
        });
        ui.add_space(6.0);

        // inventory laid out like Valorant's collection screen
        let cols = collection(&r.inventory);
        if cols.iter().all(|c| c.is_empty()) {
            return;
        }
        let slot_w = (PANEL_W - 3.0 * SLOT_GAP) / 4.0;
        ui.horizontal_top(|ui| {
            ui.spacing_mut().item_spacing.x = SLOT_GAP;
            for col in &cols {
                ui.vertical(|ui| {
                    ui.set_width(slot_w);
                    ui.spacing_mut().item_spacing.y = 5.0;
                    for (title, weapons) in col {
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new(*title)
                                    .size(11.0)
                                    .strong()
                                    .color(Color32::from_gray(225)),
                            );
                        });
                        for w in weapons {
                            Self::slot(ui, w, slot_w);
                        }
                        ui.add_space(4.0);
                    }
                });
            }
        });
    }

    fn slot(ui: &mut egui::Ui, w: &WeaponSkin, width: f32) {
        let (rect, _) = ui.allocate_exact_size(Vec2::new(width, SLOT_H), egui::Sense::hover());
        let p = ui.painter_at(rect);
        p.rect_filled(rect, 0.0, Color32::from_white_alpha(8));
        p.rect_stroke(
            rect,
            0.0,
            Stroke::new(1.0_f32, Color32::from_white_alpha(55)),
        );
        if let Some(url) = &w.icon {
            let img = Rect::from_center_size(
                rect.center() - Vec2::new(0.0, 7.0),
                Vec2::new(width - 24.0, 30.0),
            );
            egui::Image::new(url.as_str())
                .fit_to_exact_size(img.size())
                .paint_at(ui, img);
        }
        let font = FontId::proportional(9.5);
        let name_col = Color32::from_gray(215);
        p.text(
            rect.left_bottom() + Vec2::new(5.0, -3.0),
            Align2::LEFT_BOTTOM,
            w.weapon.to_uppercase(),
            font.clone(),
            name_col,
        );
        let label = skin_label(w);
        if !label.is_empty() {
            // the skin name sits bottom-right in the same muted style, shortened to the free space
            let name_w = p
                .layout_no_wrap(w.weapon.to_uppercase(), font.clone(), name_col)
                .size()
                .x;
            let room = width - name_w - 16.0;
            let fits = |t: &str| {
                p.layout_no_wrap(t.to_string(), font.clone(), MUTED)
                    .size()
                    .x
                    <= room
            };
            let mut text = label.to_string();
            let mut chars: Vec<char> = label.chars().collect();
            while !fits(&text) && !chars.is_empty() {
                chars.pop();
                text = chars.iter().collect::<String>().trim_end().to_string() + "…";
            }
            p.text(
                rect.right_bottom() + Vec2::new(-5.0, -3.0),
                Align2::RIGHT_BOTTOM,
                text,
                font,
                MUTED,
            );
        }
    }

    fn badge(ctx: &egui::Context, snap: &Snapshot) {
        let ok = !matches!(snap.status, Status::Offline(_)) && !snap.stale;
        let dot = if ok {
            Color32::from_rgb(70, 220, 110)
        } else {
            Color32::from_rgb(255, 180, 60)
        };
        egui::Area::new(egui::Id::new("badge"))
            .anchor(Align2::LEFT_TOP, [10.0, 10.0])
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(Color32::from_black_alpha(150))
                    .rounding(6.0)
                    .inner_margin(egui::Margin::symmetric(8.0, 4.0))
                    .show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.spacing_mut().item_spacing.x = 6.0;
                            let (rect, _) =
                                ui.allocate_exact_size(Vec2::splat(9.0), egui::Sense::hover());
                            ui.painter().circle_filled(rect.center(), 4.5, dot);
                            ui.label(
                                RichText::new("InVision")
                                    .size(12.0)
                                    .strong()
                                    .color(Color32::WHITE),
                            );
                        });
                    });
            });
    }
}

impl eframe::App for OverlayApp {
    fn clear_color(&self, _: &egui::Visuals) -> [f32; 4] {
        [0.0, 0.0, 0.0, 0.0]
    }

    fn update(&mut self, ctx: &egui::Context, _: &mut eframe::Frame) {
        match self.platform.poll_tray() {
            TrayAction::Toggle => {
                self.visible.fetch_xor(true, Ordering::SeqCst);
            }
            TrayAction::Quit => std::process::exit(0),
            TrayAction::None => {}
        }
        if (self.applied_scale - self.cfg.scale).abs() > f32::EPSILON {
            self.applied_scale = self.cfg.scale;
            ctx.set_zoom_factor(self.cfg.scale);
        }
        ctx.request_repaint_after(Duration::from_millis(250));

        let visible = self.visible.load(Ordering::SeqCst);
        self.platform.sync_hotkey(visible);
        let digit = self.platform.take_digit();
        if visible != self.last_visible {
            self.last_visible = visible;
            self.selected = None;
            ctx.request_repaint(); // the centred area needs one more frame to know its size
        }
        // the window covers the whole monitor and is fully transparent; only the areas below are drawn
        egui::CentralPanel::default()
            .frame(egui::Frame::none())
            .show(ctx, |_| {});

        let snap = self.state.lock().unwrap().clone();
        if !visible {
            if self.platform.game_focused() {
                Self::badge(ctx, &snap);
            }
            return;
        }

        self.kd.set_match(&snap.match_id);
        let in_match = matches!(snap.status, Status::PreGame | Status::InGame);
        let (allies, enemies) = if in_match {
            rows(
                &snap.players,
                PALETTE.len(),
                self.cfg.sort_by_rank,
                self.cfg.show_party,
            )
        } else {
            (vec![], vec![])
        };
        if let Some(d) = digit {
            if let Some(r) = select_by_digit(d, &allies, &enemies) {
                if self.selected.as_deref() == Some(r.puuid.as_str()) {
                    self.selected = None;
                    ctx.request_repaint();
                } else {
                    self.selected = Some(r.puuid.clone());
                    ctx.request_repaint();
                    let c = ctx.clone();
                    self.kd
                        .request(&r.puuid, Box::new(move || c.request_repaint()));
                }
            }
        }
        let card = self.selected.as_ref().and_then(|id| {
            allies
                .iter()
                .map(|r| (r, true))
                .chain(enemies.iter().map(|r| (r, false)))
                .find(|(r, _)| &r.puuid == id)
        });
        if card.is_none() {
            self.selected = None;
        }

        let bg = Color32::from_rgba_unmultiplied(14, 17, 24, (self.cfg.opacity * 255.0) as u8);
        egui::Area::new(egui::Id::new("panel"))
            .anchor(Align2::CENTER_CENTER, [0.0, 0.0])
            .interactable(false)
            .show(ctx, |ui| {
                egui::Frame::none()
                    .fill(bg)
                    .rounding(10.0)
                    .inner_margin(MARGIN)
                    .show(ui, |ui| {
                        ui.spacing_mut().item_spacing = Vec2::new(8.0, 6.0);
                        ui.set_width(PANEL_W);
                        ui.horizontal(|ui| {
                            ui.label(RichText::new("INVISION").size(14.0).strong().color(ACCENT));
                            ui.label(
                                RichText::new(&snap.map)
                                    .size(13.0)
                                    .color(Color32::LIGHT_GRAY),
                            );
                            if snap.stale {
                                ui.label(
                                    RichText::new("⚠")
                                        .size(13.0)
                                        .color(Color32::from_rgb(255, 180, 60)),
                                );
                            }
                        });
                        if let Some(e) = self.platform.hotkey_error() {
                            ui.label(
                                RichText::new(e)
                                    .size(12.0)
                                    .color(Color32::from_rgb(255, 180, 60)),
                            );
                        }
                        match (&snap.status, card) {
                            (Status::Offline(msg), _) => {
                                ui.add(
                                    egui::Label::new(RichText::new(msg).size(13.0).color(MUTED))
                                        .wrap(),
                                );
                            }
                            (Status::Lobby, _) => {
                                ui.label(RichText::new("Ожидание матча").size(13.0).color(MUTED));
                            }
                            (_, Some((r, ally))) => {
                                let mates = party_mates(&allies, &enemies, &r.puuid);
                                self.card_ui(ui, r, ally, &mates);
                            }
                            _ => {
                                ui.horizontal_top(|ui| {
                                    ui.spacing_mut().item_spacing.x = GAP;
                                    Self::team_column(ui, &allies, true);
                                    if !enemies.is_empty() {
                                        Self::team_column(ui, &enemies, false);
                                    }
                                });
                            }
                        }
                        ui.vertical_centered(|ui| {
                            ui.label(RichText::new(PROMO).size(10.0).color(MUTED));
                        });
                    });
            });
    }
}
