use crate::config::{AppConfig, ButtonId, TriggerConfig, TriggerPreset};
use crate::hid::{build_trigger_report, send_trigger_report};
use crate::installer::install_or_update_mod;
use eframe::egui::{self, Color32, CornerRadius, Margin, RichText, Stroke, Vec2};

const CANVAS_BG: Color32 = Color32::from_rgb(245, 245, 247); // #F5F5F7
const CARD_BG: Color32 = Color32::from_rgb(255, 255, 255); // #FFFFFF
const HAIRLINE: Color32 = Color32::from_rgb(229, 229, 234); // #E5E5EA
const TEXT_PRIMARY: Color32 = Color32::from_rgb(29, 29, 31); // #1D1D1F
const TEXT_SECONDARY: Color32 = Color32::from_rgb(110, 110, 115); // #6E6E73
const ACCENT_BLUE: Color32 = Color32::from_rgb(0, 122, 255); // #007AFF
const SEGMENT_BG: Color32 = Color32::from_rgb(235, 235, 240);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
enum ActiveTab {
    Remap,
    Triggers,
}

use std::collections::HashMap;
use std::path::PathBuf;

pub struct TbodApp {
    config: AppConfig,
    game_dir_input: String,
    active_tab: ActiveTab,
    status_message: Option<(String, bool)>, // (text, is_error)
    glyph_textures: HashMap<GlyphId, egui::TextureHandle>,
}

impl TbodApp {
    pub fn new(cc: &eframe::CreationContext<'_>) -> Self {
        apply_apple_light_theme(&cc.egui_ctx);
        let config = AppConfig::load_from_disk();
        let game_dir_input = config.game_dir.clone().unwrap_or_default();
        let glyph_textures = load_steam_glyphs(&cc.egui_ctx);
        Self {
            config,
            game_dir_input,
            active_tab: ActiveTab::Remap,
            status_message: None,
            glyph_textures,
        }
    }

    fn sync_game_dir(&mut self) {
        let trimmed = self.game_dir_input.trim();
        self.config.game_dir = if trimmed.is_empty() {
            None
        } else {
            Some(trimmed.to_string())
        };
    }

    fn set_status(&mut self, msg: String, is_error: bool) {
        self.status_message = Some((msg, is_error));
    }
}

fn apply_apple_light_theme(ctx: &egui::Context) {
    let mut visuals = egui::Visuals::light();
    visuals.panel_fill = CANVAS_BG;
    visuals.window_fill = CARD_BG;
    visuals.extreme_bg_color = Color32::from_rgb(248, 248, 250);
    visuals.widgets.noninteractive.bg_fill = CARD_BG;
    visuals.widgets.noninteractive.bg_stroke = Stroke::new(1.0_f32, HAIRLINE);
    visuals.widgets.noninteractive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.inactive.bg_fill = Color32::from_rgb(242, 242, 247);
    visuals.widgets.inactive.bg_stroke = Stroke::new(1.0_f32, HAIRLINE);
    visuals.widgets.inactive.fg_stroke = Stroke::new(1.0_f32, TEXT_PRIMARY);
    visuals.widgets.hovered.bg_fill = Color32::from_rgb(232, 232, 237);
    visuals.widgets.hovered.bg_stroke = Stroke::new(1.0_f32, Color32::from_rgb(199, 199, 204));
    visuals.widgets.active.bg_fill = ACCENT_BLUE;
    visuals.widgets.active.fg_stroke = Stroke::new(1.0_f32, Color32::WHITE);
    visuals.selection.bg_fill = ACCENT_BLUE.linear_multiply(0.16);
    visuals.selection.stroke = Stroke::new(1.0_f32, ACCENT_BLUE);
    ctx.set_visuals(visuals);

    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(10.0, 10.0);
    style.spacing.button_padding = Vec2::new(12.0, 6.0);
    ctx.set_style(style);
}

fn card_frame() -> egui::Frame {
    egui::Frame::new()
        .fill(CARD_BG)
        .stroke(Stroke::new(1.0_f32, HAIRLINE))
        .corner_radius(CornerRadius::same(12))
        .inner_margin(Margin::same(16))
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum GlyphId {
    L1,
    L2,
    R1,
    R2,
    Triangle,
    Square,
    Circle,
    Cross,
    DPadUp,
    DPadDown,
    DPadLeft,
    DPadRight,
    L3,
    R3,
    LStick,
    RStick,
}

impl From<ButtonId> for GlyphId {
    fn from(btn: ButtonId) -> Self {
        match btn {
            ButtonId::L1 => GlyphId::L1,
            ButtonId::L2 => GlyphId::L2,
            ButtonId::R1 => GlyphId::R1,
            ButtonId::R2 => GlyphId::R2,
            ButtonId::Triangle => GlyphId::Triangle,
            ButtonId::Square => GlyphId::Square,
            ButtonId::Circle => GlyphId::Circle,
            ButtonId::Cross => GlyphId::Cross,
            ButtonId::DPadUp => GlyphId::DPadUp,
            ButtonId::DPadDown => GlyphId::DPadDown,
            ButtonId::DPadLeft => GlyphId::DPadLeft,
            ButtonId::DPadRight => GlyphId::DPadRight,
            ButtonId::L3 => GlyphId::L3,
            ButtonId::R3 => GlyphId::R3,
        }
    }
}

impl GlyphId {
    const ALL: [GlyphId; 16] = [
        GlyphId::L1,
        GlyphId::L2,
        GlyphId::R1,
        GlyphId::R2,
        GlyphId::Triangle,
        GlyphId::Square,
        GlyphId::Circle,
        GlyphId::Cross,
        GlyphId::DPadUp,
        GlyphId::DPadDown,
        GlyphId::DPadLeft,
        GlyphId::DPadRight,
        GlyphId::L3,
        GlyphId::R3,
        GlyphId::LStick,
        GlyphId::RStick,
    ];

    fn steam_filename(self) -> &'static str {
        match self {
            GlyphId::L1 => "ps5_l1_md.png",
            GlyphId::L2 => "ps5_l2_md.png",
            GlyphId::R1 => "ps5_r1_md.png",
            GlyphId::R2 => "ps5_r2_md.png",
            GlyphId::Triangle => "ps_button_triangle_md.png",
            GlyphId::Square => "ps_button_square_md.png",
            GlyphId::Circle => "ps_button_circle_md.png",
            GlyphId::Cross => "ps_button_x_md.png",
            GlyphId::DPadUp => "ps_dpad_up_md.png",
            GlyphId::DPadDown => "ps_dpad_down_md.png",
            GlyphId::DPadLeft => "ps_dpad_left_md.png",
            GlyphId::DPadRight => "ps_dpad_right_md.png",
            GlyphId::L3 => "shared_l3_md.png",
            GlyphId::R3 => "shared_r3_md.png",
            GlyphId::LStick => "shared_lstick_md.png",
            GlyphId::RStick => "shared_rstick_md.png",
        }
    }

    fn fallback_label(self) -> &'static str {
        match self {
            GlyphId::L1 => "L1",
            GlyphId::L2 => "L2",
            GlyphId::R1 => "R1",
            GlyphId::R2 => "R2",
            GlyphId::L3 => "L3",
            GlyphId::R3 => "R3",
            GlyphId::LStick => "L",
            GlyphId::RStick => "R",
            _ => "",
        }
    }
}

fn find_steam_glyph_dir() -> Option<PathBuf> {
    let home = PathBuf::from(std::env::var_os("HOME")?);
    let candidates = [
        home.join(".local/share/Steam/controller_base/images/api/dark"),
        home.join(".steam/steam/controller_base/images/api/dark"),
        home.join(".var/app/com.valvesoftware.Steam/.local/share/Steam/controller_base/images/api/dark"),
    ];
    candidates.into_iter().find(|p| p.is_dir())
}

fn load_steam_glyphs(ctx: &egui::Context) -> HashMap<GlyphId, egui::TextureHandle> {
    let mut textures = HashMap::new();
    let Some(dir) = find_steam_glyph_dir() else {
        return textures;
    };

    for glyph in GlyphId::ALL {
        let path = dir.join(glyph.steam_filename());
        let Ok(bytes) = std::fs::read(&path) else {
            continue;
        };
        let Ok(img) = image::load_from_memory(&bytes) else {
            continue;
        };
        let rgba = img.to_rgba8();
        let size = [rgba.width() as usize, rgba.height() as usize];
        let color_image = egui::ColorImage::from_rgba_unmultiplied(size, rgba.as_raw());
        let handle = ctx.load_texture(
            format!("steam_glyph_{}", glyph.steam_filename()),
            color_image,
            egui::TextureOptions::LINEAR,
        );
        textures.insert(glyph, handle);
    }

    textures
}

fn draw_fallback_glyph(ui: &mut egui::Ui, glyph: GlyphId, size: f32) {
    let (rect, _) = ui.allocate_exact_size(egui::vec2(size, size), egui::Sense::hover());
    let painter = ui.painter_at(rect);
    let fg = Color32::from_rgb(56, 56, 62);
    let center = rect.center();
    let r = size * 0.42;
    let stroke = Stroke::new((size * 0.08).max(1.2), fg);

    match glyph {
        GlyphId::Circle => {
            painter.circle_stroke(center, r, stroke);
            painter.circle_stroke(center, r * 0.52, stroke);
        }
        GlyphId::Cross => {
            painter.circle_stroke(center, r, stroke);
            let d = r * 0.45;
            painter.line_segment([center - egui::vec2(d, d), center + egui::vec2(d, d)], stroke);
            painter.line_segment([center + egui::vec2(d, -d), center + egui::vec2(-d, d)], stroke);
        }
        GlyphId::Square => {
            painter.circle_stroke(center, r, stroke);
            let s = r * 0.45;
            painter.rect_stroke(
                egui::Rect::from_center_size(center, egui::vec2(s * 2.0, s * 2.0)),
                CornerRadius::ZERO,
                stroke,
                egui::StrokeKind::Middle,
            );
        }
        GlyphId::Triangle => {
            painter.circle_stroke(center, r, stroke);
            let d = r * 0.5;
            let pts = vec![
                center + egui::vec2(0.0, -d),
                center + egui::vec2(d * 0.87, d * 0.65),
                center + egui::vec2(-d * 0.87, d * 0.65),
            ];
            painter.add(egui::Shape::closed_line(pts, stroke));
        }
        GlyphId::DPadUp | GlyphId::DPadDown | GlyphId::DPadLeft | GlyphId::DPadRight => {
            let d = r * 0.65;
            let pts = match glyph {
                GlyphId::DPadUp => vec![
                    center + egui::vec2(0.0, -d),
                    center + egui::vec2(d * 0.85, d * 0.65),
                    center + egui::vec2(-d * 0.85, d * 0.65),
                ],
                GlyphId::DPadDown => vec![
                    center + egui::vec2(0.0, d),
                    center + egui::vec2(d * 0.85, -d * 0.65),
                    center + egui::vec2(-d * 0.85, -d * 0.65),
                ],
                GlyphId::DPadLeft => vec![
                    center + egui::vec2(-d, 0.0),
                    center + egui::vec2(d * 0.65, -d * 0.85),
                    center + egui::vec2(d * 0.65, d * 0.85),
                ],
                _ => vec![
                    center + egui::vec2(d, 0.0),
                    center + egui::vec2(-d * 0.65, -d * 0.85),
                    center + egui::vec2(-d * 0.65, d * 0.85),
                ],
            };
            painter.add(egui::Shape::convex_polygon(pts, fg, Stroke::NONE));
        }
        _ => {
            painter.rect_stroke(
                rect.shrink(size * 0.08),
                CornerRadius::same((size * 0.22) as u8),
                stroke,
                egui::StrokeKind::Middle,
            );
            painter.text(
                center,
                egui::Align2::CENTER_CENTER,
                glyph.fallback_label(),
                egui::FontId::proportional((size * 0.42).max(8.0)),
                fg,
            );
        }
    }
}

fn draw_glyph_icon(
    ui: &mut egui::Ui,
    textures: &HashMap<GlyphId, egui::TextureHandle>,
    glyph: GlyphId,
    size: f32,
) {
    if let Some(tex) = textures.get(&glyph) {
        ui.add(egui::Image::new((tex.id(), egui::vec2(size, size))));
    } else {
        draw_fallback_glyph(ui, glyph, size);
    }
}

impl eframe::App for TbodApp {
    fn update(&mut self, ctx: &egui::Context, _frame: &mut eframe::Frame) {
        egui::CentralPanel::default()
            .frame(egui::Frame::new().fill(CANVAS_BG).inner_margin(Margin::same(20)))
            .show(ctx, |ui| {
                egui::ScrollArea::vertical().show(ui, |ui| {
                    // Header bar
                    ui.horizontal(|ui| {
                        ui.vertical(|ui| {
                            ui.label(
                                RichText::new("The Blood of Dawnwalker — DualSense Configurer")
                                    .size(20.0)
                                    .strong()
                                    .color(TEXT_PRIMARY),
                            );
                            ui.label(
                                RichText::new("DualSense Controller • Default Preset • Linux & UE4SS")
                                    .size(12.5)
                                    .color(TEXT_SECONDARY),
                            );
                        });

                        ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                            let apply_btn = egui::Button::new(
                                RichText::new("Apply / Save").color(Color32::WHITE).strong(),
                            )
                            .fill(ACCENT_BLUE)
                            .corner_radius(CornerRadius::same(8));
                            if ui.add(apply_btn).clicked() {
                                self.sync_game_dir();
                                match self.config.save_to_disk() {
                                    Ok(msg) => self.set_status(msg, false),
                                    Err(err) => self.set_status(err, true),
                                }
                            }

                            if ui.button("Install / Update UE4SS Mod").clicked() {
                                self.sync_game_dir();
                                if let Some(dir) = self.config.game_dir.clone() {
                                    match install_or_update_mod(&dir) {
                                        Ok(msg) => self.set_status(msg, false),
                                        Err(err) => self.set_status(err, true),
                                    }
                                } else {
                                    self.set_status(
                                        "Set a valid Game Directory before installing the mod."
                                            .to_string(),
                                        true,
                                    );
                                }
                            }

                            if ui.button("Reset to Default").clicked() {
                                self.config.reset_to_default();
                                self.set_status(
                                    "Restored Default Preset (click Apply / Save to write)."
                                        .to_string(),
                                    false,
                                );
                            }
                        });
                    });

                    ui.add_space(12.0);

                    // Game directory bar
                    card_frame().show(ui, |ui| {
                        ui.horizontal(|ui| {
                            ui.label(
                                RichText::new("Game Directory")
                                    .strong()
                                    .size(13.0)
                                    .color(TEXT_PRIMARY),
                            );
                            ui.add(
                                egui::TextEdit::singleline(&mut self.game_dir_input)
                                    .desired_width(ui.available_width() - 90.0)
                                    .hint_text("/mnt/nvme-games/SteamLibrary/steamapps/common/The Blood of Dawnwalker"),
                            );
                            if ui.button("Auto-Detect").clicked() {
                                if let Some(found) = crate::installer::auto_detect_game_dir() {
                                    self.game_dir_input = found;
                                    self.sync_game_dir();
                                    self.set_status("Detected game directory.".to_string(), false);
                                } else {
                                    self.set_status(
                                        "Game directory not found in default Steam paths."
                                            .to_string(),
                                        true,
                                    );
                                }
                            }
                        });
                    });

                    ui.add_space(10.0);

                    // Segmented Tab Control
                    egui::Frame::new()
                        .fill(SEGMENT_BG)
                        .corner_radius(CornerRadius::same(10))
                        .inner_margin(Margin::same(4))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                for (tab, label) in [
                                    (ActiveTab::Remap, "Controller Remap"),
                                    (ActiveTab::Triggers, "Triggers & Haptics"),
                                ] {
                                    let selected = self.active_tab == tab;
                                    let btn = egui::Button::new(
                                        RichText::new(label)
                                            .size(13.5)
                                            .strong()
                                            .color(if selected { TEXT_PRIMARY } else { TEXT_SECONDARY }),
                                    )
                                    .fill(if selected { CARD_BG } else { Color32::TRANSPARENT })
                                    .stroke(if selected {
                                        Stroke::new(1.0_f32, HAIRLINE)
                                    } else {
                                        Stroke::NONE
                                    })
                                    .corner_radius(CornerRadius::same(7));
                                    if ui.add(btn).clicked() {
                                        self.active_tab = tab;
                                    }
                                }
                            });
                        });

                    ui.add_space(10.0);

                    if let Some((ref msg, is_err)) = self.status_message {
                        let (bg, fg) = if is_err {
                            (Color32::from_rgb(255, 236, 236), Color32::from_rgb(185, 28, 28))
                        } else {
                            (Color32::from_rgb(235, 245, 255), Color32::from_rgb(0, 90, 190))
                        };
                        egui::Frame::new()
                            .fill(bg)
                            .stroke(Stroke::new(1.0_f32, fg.linear_multiply(0.25)))
                            .corner_radius(CornerRadius::same(8))
                            .inner_margin(Margin::symmetric(12, 8))
                            .show(ui, |ui| {
                                ui.label(RichText::new(msg).size(12.5).color(fg));
                            });
                        ui.add_space(10.0);
                    }

                    match self.active_tab {
                        ActiveTab::Remap => self.render_remap_tab(ui),
                        ActiveTab::Triggers => self.render_triggers_tab(ui),
                    }

                    ui.add_space(12.0);
                    self.render_steam_launch_panel(ui);
                });
            });
    }
}

impl TbodApp {
    fn render_remap_row(&mut self, ui: &mut egui::Ui, slot: ButtonId) {
        let assigned = self.config.assigned_button(slot);
        ui.horizontal(|ui| {
            draw_glyph_icon(ui, &self.glyph_textures, assigned.into(), 24.0);
            ui.label(
                RichText::new(slot.default_action())
                    .size(13.5)
                    .strong()
                    .color(TEXT_PRIMARY),
            );
            ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                egui::ComboBox::from_id_salt(slot.ue_key_name())
                    .selected_text(assigned.symbol())
                    .width(108.0)
                    .show_ui(ui, |ui| {
                        for candidate in ButtonId::ALL {
                            ui.horizontal(|ui| {
                                draw_glyph_icon(ui, &self.glyph_textures, candidate.into(), 18.0);
                                let label = format!(
                                    "{} ({})",
                                    candidate.symbol(),
                                    candidate.default_action()
                                );
                                if ui
                                    .selectable_label(assigned == candidate, label)
                                    .clicked()
                                {
                                    self.config.assign_button(slot, candidate);
                                }
                            });
                        }
                    });
            });
        });
    }

    fn render_remap_tab(&mut self, ui: &mut egui::Ui) {
        // Top Shoulders: L1/L2 (left) and R1/R2 (right)
        ui.columns(2, |cols| {
            card_frame().show(&mut cols[0], |ui| {
                ui.label(RichText::new("Left Shoulders").strong().size(13.0).color(TEXT_SECONDARY));
                ui.add_space(6.0);
                self.render_remap_row(ui, ButtonId::L1);
                self.render_remap_row(ui, ButtonId::L2);
            });
            card_frame().show(&mut cols[1], |ui| {
                ui.label(RichText::new("Right Shoulders").strong().size(13.0).color(TEXT_SECONDARY));
                ui.add_space(6.0);
                self.render_remap_row(ui, ButtonId::R1);
                self.render_remap_row(ui, ButtonId::R2);
            });
        });

        ui.add_space(10.0);

        // Middle: D-Pad Quickslots | DualSense Reference | Face Buttons
        ui.columns(3, |cols| {
            card_frame().show(&mut cols[0], |ui| {
                ui.label(RichText::new("D-Pad Quickslots").strong().size(13.0).color(TEXT_SECONDARY));
                ui.add_space(6.0);
                self.render_remap_row(ui, ButtonId::DPadUp);
                self.render_remap_row(ui, ButtonId::DPadLeft);
                self.render_remap_row(ui, ButtonId::DPadRight);
                self.render_remap_row(ui, ButtonId::DPadDown);
            });

            card_frame().show(&mut cols[1], |ui| {
                ui.vertical_centered(|ui| {
                    ui.add_space(6.0);
                    ui.label(RichText::new("DualSense").strong().size(16.0).color(TEXT_PRIMARY));
                    ui.label(
                        RichText::new("Default Preset • Auto-Swap Enabled")
                            .size(12.0)
                            .color(TEXT_SECONDARY),
                    );
                    ui.add_space(14.0);
                    ui.label(
                        RichText::new("Non-Remappable Axes")
                            .strong()
                            .size(12.0)
                            .color(TEXT_SECONDARY),
                    );
                    ui.add_space(6.0);
                    ui.horizontal(|ui| {
                        draw_glyph_icon(ui, &self.glyph_textures, GlyphId::LStick, 22.0);
                        ui.label(RichText::new("L Stick  ->  Movement").size(13.0).color(TEXT_PRIMARY));
                    });
                    ui.horizontal(|ui| {
                        draw_glyph_icon(ui, &self.glyph_textures, GlyphId::RStick, 22.0);
                        ui.label(RichText::new("R Stick  ->  Camera").size(13.0).color(TEXT_PRIMARY));
                    });
                    ui.add_space(6.0);
                });
            });

            card_frame().show(&mut cols[2], |ui| {
                ui.label(RichText::new("Face Buttons").strong().size(13.0).color(TEXT_SECONDARY));
                ui.add_space(6.0);
                self.render_remap_row(ui, ButtonId::Triangle);
                self.render_remap_row(ui, ButtonId::Square);
                self.render_remap_row(ui, ButtonId::Circle);
                self.render_remap_row(ui, ButtonId::Cross);
            });
        });

        ui.add_space(10.0);

        // Bottom: Thumbsticks L3 / R3
        ui.columns(2, |cols| {
            card_frame().show(&mut cols[0], |ui| {
                ui.label(RichText::new("Left Stick Click").strong().size(13.0).color(TEXT_SECONDARY));
                ui.add_space(6.0);
                self.render_remap_row(ui, ButtonId::L3);
            });
            card_frame().show(&mut cols[1], |ui| {
                ui.label(RichText::new("Right Stick Click").strong().size(13.0).color(TEXT_SECONDARY));
                ui.add_space(6.0);
                self.render_remap_row(ui, ButtonId::R3);
            });
        });
    }

    fn render_trigger_card(ui: &mut egui::Ui, title: &str, subtitle: &str, cfg: &mut TriggerConfig) {
        card_frame().show(ui, |ui| {
            ui.label(RichText::new(title).strong().size(15.0).color(TEXT_PRIMARY));
            ui.label(RichText::new(subtitle).size(12.5).color(TEXT_SECONDARY));
            ui.add_space(10.0);

            ui.horizontal(|ui| {
                ui.label(RichText::new("Preset").size(13.0).color(TEXT_PRIMARY));
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    for preset in TriggerPreset::ALL.iter().rev() {
                        if ui
                            .selectable_label(cfg.preset == *preset, preset.label())
                            .clicked()
                        {
                            cfg.preset = *preset;
                        }
                    }
                });
            });

            ui.add_space(6.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Strength").size(13.0).color(TEXT_PRIMARY));
                let mut val = cfg.strength as i32;
                ui.add(egui::Slider::new(&mut val, 0..=100).suffix("%"));
                cfg.strength = val as u8;
            });
        });
    }

    fn render_triggers_tab(&mut self, ui: &mut egui::Ui) {
        ui.columns(2, |cols| {
            Self::render_trigger_card(
                &mut cols[0],
                "L2 — Focus",
                "Smooth progressive resistance across zones 3–9",
                &mut self.config.l2_trigger,
            );
            Self::render_trigger_card(
                &mut cols[1],
                "R2 — Shadowstep",
                "Crisp tactile click/break across zones 3–5",
                &mut self.config.r2_trigger,
            );
        });

        ui.add_space(10.0);

        card_frame().show(ui, |ui| {
            ui.horizontal(|ui| {
                let test_btn = egui::Button::new(
                    RichText::new("Test Triggers").color(Color32::WHITE).strong(),
                )
                .fill(ACCENT_BLUE)
                .corner_radius(CornerRadius::same(8));

                if ui.add(test_btn).clicked() {
                    let report =
                        build_trigger_report(&self.config.l2_trigger, &self.config.r2_trigger);
                    match send_trigger_report(&report) {
                        Ok(msg) => self.set_status(msg, false),
                        Err(err) => self.set_status(err, true),
                    }
                }

                if ui.button("Reset Triggers").clicked() {
                    let off = TriggerConfig {
                        preset: TriggerPreset::Off,
                        strength: 0,
                    };
                    let report = build_trigger_report(&off, &off);
                    match send_trigger_report(&report) {
                        Ok(msg) => self.set_status(msg, false),
                        Err(err) => self.set_status(err, true),
                    }
                }

                ui.label(
                    RichText::new("Uses 48-byte 0x21 USB Output Report 0x02 (O_WRONLY on /dev/hidraw*)")
                        .size(12.0)
                        .color(TEXT_SECONDARY),
                );
            });
        });

        ui.add_space(10.0);

        card_frame().show(ui, |ui| {
            ui.label(RichText::new("Haptics (Coming Next)").strong().size(15.0).color(TEXT_PRIMARY));
            ui.add_space(4.0);
            ui.label(
                RichText::new("Status: Audio-haptics preserved via report flag 0x0C. Event-driven DualSense haptics (combat hits, parry, shadowstep cues) will be expanded here next.")
                    .size(12.5)
                    .color(TEXT_SECONDARY),
            );
        });
    }

    fn render_steam_launch_panel(&mut self, ui: &mut egui::Ui) {
        let env_snippet = "WINEDLLOVERRIDES=\"dwmapi=n,b\"";
        let wrap_snippet = "tbod-ds-wrap";
        let full_example =
            "WINEDLLOVERRIDES=\"dwmapi=n,b\" PROTON_USE_PIPEWIRE=0 game-performance tbod-ds-wrap %command%";

        card_frame().show(ui, |ui| {
            ui.label(
                RichText::new("Steam Launch Options Guide")
                    .strong()
                    .size(14.5)
                    .color(TEXT_PRIMARY),
            );
            ui.add_space(6.0);

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("1. Beginning (with KEY=VALUE env vars, required for UE4SS remapping):")
                        .size(12.5)
                        .color(TEXT_SECONDARY),
                );
                ui.monospace(env_snippet);
                if ui.small_button("Copy").clicked() {
                    ui.ctx().copy_text(env_snippet.to_string());
                    self.set_status("Copied WINEDLLOVERRIDES snippet.".to_string(), false);
                }
            });

            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("2. Middle (after all KEY=VALUE options, before %command%, optional triggers):")
                        .size(12.5)
                        .color(TEXT_SECONDARY),
                );
                ui.monospace(wrap_snippet);
                if ui.small_button("Copy").clicked() {
                    ui.ctx().copy_text(wrap_snippet.to_string());
                    self.set_status("Copied wrapper command.".to_string(), false);
                }
            });

            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(RichText::new("Full Example:").strong().size(12.5).color(TEXT_PRIMARY));
                ui.monospace(full_example);
                if ui.small_button("Copy Full").clicked() {
                    ui.ctx().copy_text(full_example.to_string());
                    self.set_status("Copied full Steam launch options.".to_string(), false);
                }
            });
        });
    }
}
