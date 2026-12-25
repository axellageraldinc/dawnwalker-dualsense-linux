use crate::config::{AppConfig, ButtonId, TriggerConfig, TriggerPreset};
use crate::haptics::{self, HapticEvent, HapticGroup, PanDirection};
use crate::hid::{self, build_trigger_report, send_trigger_report, LightbarState, OFF_BLOCK};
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

fn is_daemon_running() -> bool {
    std::process::Command::new("pgrep")
        .args(["-f", "tbod-ds-configurer --daemon"])
        .output()
        .map(|o| o.status.success())
        .unwrap_or(false)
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
    fn render_callout_row(
        &mut self,
        ui: &mut egui::Ui,
        physical: ButtonId,
        combo_width: f32,
        compact: bool,
    ) {
        let current_action = self.config.action_for_physical(physical);
        let customized = current_action != physical;

        let fill = if customized {
            Color32::from_rgb(0xE8, 0xF2, 0xFF)
        } else {
            Color32::from_rgb(0xFF, 0xFF, 0xFF)
        };
        let stroke_color = if customized {
            ACCENT_BLUE
        } else {
            Color32::from_rgb(0xD1, 0xD1, 0xD6)
        };

        let frame = egui::Frame::new()
            .fill(fill)
            .stroke(egui::Stroke::new(if customized { 1.5_f32 } else { 1.0_f32 }, stroke_color))
            .corner_radius(egui::CornerRadius::same(8))
            .inner_margin(egui::Margin::symmetric(
                8,
                if compact { 4 } else { 6 },
            ));

        frame.show(ui, |ui| {
            ui.set_min_width(combo_width);
            ui.horizontal(|ui| {
                draw_glyph_icon(ui, &self.glyph_textures, physical.into(), 20.0);
                ui.add_space(2.0);
                egui::ComboBox::from_id_salt(("callout", physical.ue_key_name()))
                    .selected_text(
                        RichText::new(current_action.default_action())
                            .size(12.5)
                            .strong()
                            .color(if customized { ACCENT_BLUE } else { TEXT_PRIMARY }),
                    )
                    .width((combo_width - 36.0).max(110.0))
                    .show_ui(ui, |ui| {
                        for action_slot in ButtonId::ALL {
                            ui.horizontal(|ui| {
                                draw_glyph_icon(
                                    ui,
                                    &self.glyph_textures,
                                    action_slot.into(),
                                    16.0,
                                );
                                let label = action_slot.default_action();
                                if ui
                                    .selectable_label(current_action == action_slot, label)
                                    .clicked()
                                {
                                    self.config.assign_button(action_slot, physical);
                                }
                            });
                        }
                    });
            });
        });
    }

    fn place_callout(&mut self, ui: &mut egui::Ui, x: f32, y: f32, w: f32, phys: ButtonId) {
        let rect = egui::Rect::from_min_size(egui::pos2(x, y), egui::vec2(w, 38.0));
        ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rect), |ui| {
            self.render_callout_row(ui, phys, w - 18.0, false);
        });
    }

    fn render_remap_tab(&mut self, ui: &mut egui::Ui) {
        let customized_count = self.config.customized_count();

        card_frame().show(ui, |ui| {
            // Header bar with title + Default / Custom (N remapped) badge
            ui.horizontal(|ui| {
                ui.vertical(|ui| {
                    ui.label(
                        RichText::new("PlayStation 5 DualSense")
                            .strong()
                            .size(15.0)
                            .color(TEXT_PRIMARY),
                    );
                    ui.label(
                        RichText::new("Click any callout to remap its physical button • Auto-Swap enabled")
                            .size(12.0)
                            .color(TEXT_SECONDARY),
                    );
                });
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    let (badge_text, badge_fill, badge_stroke, badge_fg) = if customized_count == 0 {
                        (
                            "Default".to_string(),
                            Color32::from_rgb(0xF2, 0xF2, 0xF7),
                            Color32::from_rgb(0xD1, 0xD1, 0xD6),
                            TEXT_SECONDARY,
                        )
                    } else {
                        (
                            format!("Custom ({} remapped)", customized_count),
                            Color32::from_rgb(0xE8, 0xF2, 0xFF),
                            ACCENT_BLUE,
                            ACCENT_BLUE,
                        )
                    };
                    egui::Frame::new()
                        .fill(badge_fill)
                        .stroke(egui::Stroke::new(1.0_f32, badge_stroke))
                        .corner_radius(egui::CornerRadius::same(12))
                        .inner_margin(egui::Margin::symmetric(10, 4))
                        .show(ui, |ui| {
                            ui.label(RichText::new(badge_text).size(12.0).strong().color(badge_fg));
                        });
                });
            });

            ui.add_space(10.0);

            // Interactive DualSense Diagram Canvas
            let avail_w = ui.available_width().max(760.0);
            let canvas_h = 460.0;
            let (canvas_rect, _) =
                ui.allocate_exact_size(egui::vec2(avail_w, canvas_h), egui::Sense::hover());

            let col_w = 236.0_f32.min((avail_w - 360.0) * 0.5).max(195.0);
            let ds_w = (avail_w - col_w * 2.0 - 56.0).clamp(270.0, 340.0);
            let ds_h = ds_w * 0.71;
            let ds_rect = egui::Rect::from_center_size(
                egui::pos2(canvas_rect.center().x, canvas_rect.center().y + 6.0),
                egui::vec2(ds_w, ds_h),
            );

            // Draw DualSense silhouette & physical buttons
            draw_dualsense_graphic(ui.painter(), ds_rect);

            let left_x = canvas_rect.left() + 4.0;
            let right_x = canvas_rect.right() - col_w - 4.0;

            // Normalized anchor helper
            let anchor = |nx: f32, ny: f32| -> egui::Pos2 {
                egui::pos2(
                    ds_rect.left() + ds_rect.width() * nx,
                    ds_rect.top() + ds_rect.height() * ny,
                )
            };

            // Vertical positions for left & right callouts
            let y_l2 = canvas_rect.top() + 8.0;
            let y_l1 = y_l2 + 46.0;
            let y_dpad = y_l1 + 60.0;
            let y_lstick = canvas_rect.bottom() - 82.0;

            let y_r2 = canvas_rect.top() + 8.0;
            let y_r1 = y_r2 + 46.0;
            let y_tri = y_r1 + 54.0;
            let y_cir = y_tri + 44.0;
            let y_squ = y_cir + 44.0;
            let y_cro = y_squ + 44.0;
            let y_rstick = canvas_rect.bottom() - 82.0;

            // Draw leader lines behind callout panels
            let painter = ui.painter();
            let elbow_left = left_x + col_w + 18.0;
            let elbow_right = right_x - 18.0;

            draw_leader_line(
                painter,
                anchor(0.22, 0.07),
                egui::pos2(left_x + col_w, y_l2 + 18.0),
                elbow_left,
                self.config.is_customized(ButtonId::L2),
            );
            draw_leader_line(
                painter,
                anchor(0.22, 0.14),
                egui::pos2(left_x + col_w, y_l1 + 18.0),
                elbow_left,
                self.config.is_customized(ButtonId::L1),
            );

            let dpad_customized = [
                ButtonId::DPadUp,
                ButtonId::DPadLeft,
                ButtonId::DPadRight,
                ButtonId::DPadDown,
            ]
            .iter()
            .any(|&b| self.config.is_customized(b));
            draw_leader_line(
                painter,
                anchor(0.22, 0.38),
                egui::pos2(left_x + col_w, y_dpad + 76.0),
                elbow_left,
                dpad_customized,
            );
            draw_leader_line(
                painter,
                anchor(0.37, 0.56),
                egui::pos2(left_x + col_w, y_lstick + 38.0),
                elbow_left,
                self.config.is_customized(ButtonId::L3),
            );

            draw_leader_line(
                painter,
                anchor(0.78, 0.07),
                egui::pos2(right_x, y_r2 + 18.0),
                elbow_right,
                self.config.is_customized(ButtonId::R2),
            );
            draw_leader_line(
                painter,
                anchor(0.78, 0.14),
                egui::pos2(right_x, y_r1 + 18.0),
                elbow_right,
                self.config.is_customized(ButtonId::R1),
            );
            draw_leader_line(
                painter,
                anchor(0.77, 0.29),
                egui::pos2(right_x, y_tri + 18.0),
                elbow_right,
                self.config.is_customized(ButtonId::Triangle),
            );
            draw_leader_line(
                painter,
                anchor(0.83, 0.38),
                egui::pos2(right_x, y_cir + 18.0),
                elbow_right,
                self.config.is_customized(ButtonId::Circle),
            );
            draw_leader_line(
                painter,
                anchor(0.71, 0.38),
                egui::pos2(right_x, y_squ + 18.0),
                elbow_right - 8.0,
                self.config.is_customized(ButtonId::Square),
            );
            draw_leader_line(
                painter,
                anchor(0.77, 0.47),
                egui::pos2(right_x, y_cro + 18.0),
                elbow_right,
                self.config.is_customized(ButtonId::Cross),
            );
            draw_leader_line(
                painter,
                anchor(0.63, 0.56),
                egui::pos2(right_x, y_rstick + 38.0),
                elbow_right,
                self.config.is_customized(ButtonId::R3),
            );

            // Place interactive callout panels
            // Top-Left: L2, L1
            self.place_callout(ui, left_x, y_l2, col_w, ButtonId::L2);
            self.place_callout(ui, left_x, y_l1, col_w, ButtonId::L1);

            // Middle-Left: D-Pad 4-row stacked group
            let dpad_rect =
                egui::Rect::from_min_size(egui::pos2(left_x, y_dpad), egui::vec2(col_w, 165.0));
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(dpad_rect), |ui| {
                egui::Frame::new()
                    .fill(Color32::from_rgb(0xF9, 0xF9, 0xFB))
                    .stroke(egui::Stroke::new(
                        if dpad_customized { 1.5_f32 } else { 1.0_f32 },
                        if dpad_customized {
                            ACCENT_BLUE
                        } else {
                            Color32::from_rgb(0xD1, 0xD1, 0xD6)
                        },
                    ))
                    .corner_radius(egui::CornerRadius::same(10))
                    .inner_margin(egui::Margin::same(6))
                    .show(ui, |ui| {
                        ui.vertical(|ui| {
                            self.render_callout_row(ui, ButtonId::DPadUp, col_w - 30.0, true);
                            ui.add_space(3.0);
                            self.render_callout_row(ui, ButtonId::DPadLeft, col_w - 30.0, true);
                            ui.add_space(3.0);
                            self.render_callout_row(ui, ButtonId::DPadRight, col_w - 30.0, true);
                            ui.add_space(3.0);
                            self.render_callout_row(ui, ButtonId::DPadDown, col_w - 30.0, true);
                        });
                    });
            });

            // Bottom-Left: L Stick (static) + L3 (interactive)
            let lstick_rect =
                egui::Rect::from_min_size(egui::pos2(left_x, y_lstick), egui::vec2(col_w, 78.0));
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(lstick_rect), |ui| {
                ui.vertical(|ui| {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(0xF2, 0xF2, 0xF7))
                        .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(0xE5, 0xE5, 0xEA)))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.set_min_width(col_w - 18.0);
                            ui.horizontal(|ui| {
                                draw_glyph_icon(ui, &self.glyph_textures, GlyphId::LStick, 18.0);
                                ui.label(
                                    RichText::new("Movement")
                                        .size(12.0)
                                        .color(TEXT_SECONDARY),
                                );
                            });
                        });
                    ui.add_space(4.0);
                    self.render_callout_row(ui, ButtonId::L3, col_w - 18.0, true);
                });
            });

            // Top-Right: R2, R1
            self.place_callout(ui, right_x, y_r2, col_w, ButtonId::R2);
            self.place_callout(ui, right_x, y_r1, col_w, ButtonId::R1);

            // Middle-Right: Face Buttons
            self.place_callout(ui, right_x, y_tri, col_w, ButtonId::Triangle);
            self.place_callout(ui, right_x, y_cir, col_w, ButtonId::Circle);
            self.place_callout(ui, right_x, y_squ, col_w, ButtonId::Square);
            self.place_callout(ui, right_x, y_cro, col_w, ButtonId::Cross);

            // Bottom-Right: R Stick (static) + R3 (interactive)
            let rstick_rect =
                egui::Rect::from_min_size(egui::pos2(right_x, y_rstick), egui::vec2(col_w, 78.0));
            ui.allocate_new_ui(egui::UiBuilder::new().max_rect(rstick_rect), |ui| {
                ui.vertical(|ui| {
                    egui::Frame::new()
                        .fill(Color32::from_rgb(0xF2, 0xF2, 0xF7))
                        .stroke(egui::Stroke::new(1.0_f32, Color32::from_rgb(0xE5, 0xE5, 0xEA)))
                        .corner_radius(egui::CornerRadius::same(8))
                        .inner_margin(egui::Margin::symmetric(8, 5))
                        .show(ui, |ui| {
                            ui.set_min_width(col_w - 18.0);
                            ui.horizontal(|ui| {
                                draw_glyph_icon(ui, &self.glyph_textures, GlyphId::RStick, 18.0);
                                ui.label(
                                    RichText::new("Camera")
                                        .size(12.0)
                                        .color(TEXT_SECONDARY),
                                );
                            });
                        });
                    ui.add_space(4.0);
                    self.render_callout_row(ui, ButtonId::R3, col_w - 18.0, true);
                });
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
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Master & Global Controls")
                        .strong()
                        .size(15.0)
                        .color(TEXT_PRIMARY),
                );
                ui.with_layout(egui::Layout::right_to_left(egui::Align::Center), |ui| {
                    if ui.button("Reset Haptics to Default").clicked() {
                        self.config.haptics = crate::config::HapticsConfig::default();
                        self.set_status(
                            "Reset all haptics & lightbar settings to default".to_string(),
                            false,
                        );
                    }
                    ui.add_space(8.0);
                    let daemon_running = is_daemon_running();
                    let (badge_text, badge_color) = if daemon_running {
                        ("Daemon Active", Color32::from_rgb(34, 139, 34))
                    } else {
                        ("Daemon Idle (launch via tbod-ds-wrap)", TEXT_SECONDARY)
                    };
                    ui.label(RichText::new(badge_text).size(12.0).color(badge_color));
                });
            });
            ui.add_space(6.0);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.config.haptics.enabled, "Haptics Master");
                ui.add_space(12.0);
                ui.checkbox(&mut self.config.haptics.triggers_enabled, "Adaptive Triggers");
                ui.add_space(12.0);
                ui.checkbox(
                    &mut self.config.haptics.dynamic_trigger_pulses,
                    "Dynamic Combat Trigger Pulses",
                );
                ui.add_space(12.0);
                ui.checkbox(
                    &mut self.config.haptics.auto_off_in_menus,
                    "Auto-Off in Menus",
                );
            });
            ui.add_space(4.0);
            ui.horizontal_wrapped(|ui| {
                ui.checkbox(&mut self.config.haptics.lightbar_enabled, "RGB Lightbar");
                if ui.button("Test Flash").clicked() {
                    let report = hid::build_raw_report(
                        &OFF_BLOCK,
                        &OFF_BLOCK,
                        Some(LightbarState::FlashParry.rgb(0)),
                    );
                    match send_trigger_report(&report) {
                        Ok(msg) => self.set_status(msg, false),
                        Err(e) => self.set_status(e, true),
                    }
                }
                ui.add_space(12.0);
                ui.checkbox(
                    &mut self.config.haptics.directional_panning,
                    "Directional Panning (L/R/C)",
                );
            });
            ui.add_space(4.0);
            ui.horizontal(|ui| {
                ui.label(
                    RichText::new("Master Strength")
                        .size(13.0)
                        .color(TEXT_PRIMARY),
                );
                let mut master = self.config.haptics.master_strength as u32;
                if ui
                    .add(egui::Slider::new(&mut master, 0..=100).suffix("%"))
                    .changed()
                {
                    self.config.haptics.master_strength = master as u8;
                }
            });
        });

        ui.add_space(10.0);

        for group in HapticGroup::ALL {
            card_frame().show(ui, |ui| {
                let events_in_group: Vec<HapticEvent> = HapticEvent::ALL
                    .iter()
                    .copied()
                    .filter(|e| e.group() == group)
                    .collect();
                let header = format!("{} ({} events)", group.label(), events_in_group.len());
                egui::CollapsingHeader::new(RichText::new(header).strong().size(14.5).color(TEXT_PRIMARY))
                    .default_open(group == HapticGroup::Combat)
                    .show(ui, |ui| {
                        ui.add_space(4.0);
                        egui::Grid::new(format!("haptic_events_grid_{:?}", group))
                            .num_columns(3)
                            .spacing([14.0, 6.0])
                            .striped(true)
                            .show(ui, |ui| {
                                for ev in events_in_group {
                                    let mut setting = self.config.haptics.setting_for(ev);
                                    let mut changed = false;

                                    if ui.checkbox(&mut setting.enabled, ev.label()).changed() {
                                        changed = true;
                                    }

                                    let mut s = setting.strength as u32;
                                    if ui
                                        .add(egui::Slider::new(&mut s, 0..=100).suffix("%"))
                                        .changed()
                                    {
                                        setting.strength = s as u8;
                                        changed = true;
                                    }

                                    if changed {
                                        self.config.haptics.set_event(ev, setting);
                                    }

                                    if ui.button("Test").clicked() {
                                        let master = self.config.haptics.master_strength;
                                        let strength = setting.strength;
                                        std::thread::spawn(move || {
                                            let _ = haptics::play_test_event(
                                                ev,
                                                strength,
                                                master,
                                                PanDirection::Center,
                                            );
                                        });
                                        self.set_status(
                                            format!("Triggered {} haptic waveform", ev.label()),
                                            false,
                                        );
                                    }
                                    ui.end_row();
                                }
                            });
                    });
            });
            ui.add_space(8.0);
        }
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

fn draw_leader_line(
    painter: &egui::Painter,
    from: egui::Pos2,
    to: egui::Pos2,
    elbow_x: f32,
    customized: bool,
) {
    let color = if customized {
        ACCENT_BLUE
    } else {
        Color32::from_rgb(0xAE, 0xAE, 0xB2)
    };
    let stroke = egui::Stroke::new(1.5_f32, color);
    let mid = egui::pos2(elbow_x, to.y);
    painter.line_segment([from, mid], stroke);
    painter.line_segment([mid, to], stroke);
    painter.circle_filled(from, 3.5, color);
}

fn draw_dualsense_graphic(painter: &egui::Painter, ds_rect: egui::Rect) {
    let p = |nx: f32, ny: f32| -> egui::Pos2 {
        egui::pos2(
            ds_rect.left() + ds_rect.width() * nx,
            ds_rect.top() + ds_rect.height() * ny,
        )
    };

    let line_color = Color32::from_rgb(0x2C, 0x2C, 0x2E);
    let body_fill = Color32::from_rgb(0xF2, 0xF2, 0xF7);
    let accent_fill = Color32::from_rgb(0xE5, 0xE5, 0xEA);
    let stroke_main = egui::Stroke::new(1.8_f32, line_color);
    let stroke_thin = egui::Stroke::new(1.2_f32, line_color);

    // L2 / R2 triggers (top-most)
    let l2_rect = egui::Rect::from_min_max(p(0.17, 0.04), p(0.28, 0.11));
    let r2_rect = egui::Rect::from_min_max(p(0.72, 0.04), p(0.83, 0.11));
    painter.rect(l2_rect, 5.0, accent_fill, stroke_thin, egui::StrokeKind::Outside);
    painter.rect(r2_rect, 5.0, accent_fill, stroke_thin, egui::StrokeKind::Outside);

    // L1 / R1 bumpers
    let l1_rect = egui::Rect::from_min_max(p(0.15, 0.11), p(0.30, 0.17));
    let r1_rect = egui::Rect::from_min_max(p(0.70, 0.11), p(0.85, 0.17));
    painter.rect(l1_rect, 6.0, accent_fill, stroke_thin, egui::StrokeKind::Outside);
    painter.rect(r1_rect, 6.0, accent_fill, stroke_thin, egui::StrokeKind::Outside);

    // Main PS5 DualSense body silhouette
    let body_pts = vec![
        p(0.16, 0.17),
        p(0.32, 0.15),
        p(0.68, 0.15),
        p(0.84, 0.17),
        p(0.91, 0.25),
        p(0.95, 0.45),
        p(0.94, 0.72),
        p(0.88, 0.90),
        p(0.80, 0.93),
        p(0.73, 0.85),
        p(0.68, 0.68),
        p(0.58, 0.64),
        p(0.42, 0.64),
        p(0.32, 0.68),
        p(0.27, 0.85),
        p(0.20, 0.93),
        p(0.12, 0.90),
        p(0.06, 0.72),
        p(0.05, 0.45),
        p(0.09, 0.25),
    ];
    painter.add(egui::Shape::convex_polygon(
        body_pts.clone(),
        body_fill,
        egui::Stroke::NONE,
    ));
    painter.add(egui::Shape::closed_line(body_pts, stroke_main));

    // DualSense two-tone grip seam lines
    painter.line_segment(
        [p(0.28, 0.56), p(0.16, 0.88)],
        egui::Stroke::new(1.0_f32, Color32::from_rgb(0xC7, 0xC7, 0xCC)),
    );
    painter.line_segment(
        [p(0.72, 0.56), p(0.84, 0.88)],
        egui::Stroke::new(1.0_f32, Color32::from_rgb(0xC7, 0xC7, 0xCC)),
    );

    // Wide trapezoidal touchpad
    let tp_pts = vec![
        p(0.33, 0.16),
        p(0.67, 0.16),
        p(0.64, 0.41),
        p(0.36, 0.41),
    ];
    painter.add(egui::Shape::convex_polygon(
        tp_pts.clone(),
        Color32::from_rgb(0xFF, 0xFF, 0xFF),
        stroke_thin,
    ));
    // Touchpad lightbar edge accent
    let lb_color = Color32::from_rgba_unmultiplied(0x00, 0x7A, 0xFF, 115);
    painter.line_segment([p(0.335, 0.17), p(0.362, 0.40)], egui::Stroke::new(2.0_f32, lb_color));
    painter.line_segment([p(0.665, 0.17), p(0.638, 0.40)], egui::Stroke::new(2.0_f32, lb_color));

    // Create & Options pills
    painter.rect(
        egui::Rect::from_center_size(p(0.295, 0.23), egui::vec2(ds_rect.width() * 0.022, ds_rect.height() * 0.055)),
        3.0,
        accent_fill,
        stroke_thin,
        egui::StrokeKind::Outside,
    );
    painter.rect(
        egui::Rect::from_center_size(p(0.705, 0.23), egui::vec2(ds_rect.width() * 0.022, ds_rect.height() * 0.055)),
        3.0,
        accent_fill,
        stroke_thin,
        egui::StrokeKind::Outside,
    );

    // 4-way D-Pad (left)
    let d_cx = 0.22;
    let d_cy = 0.38;
    let d_arm = 0.055;
    let d_w = 0.032;
    // Up, Down, Left, Right segments
    painter.rect(
        egui::Rect::from_center_size(p(d_cx, d_cy - d_arm * 0.65), egui::vec2(ds_rect.width() * d_w, ds_rect.height() * d_arm)),
        3.0,
        accent_fill,
        stroke_thin,
        egui::StrokeKind::Outside,
    );
    painter.rect(
        egui::Rect::from_center_size(p(d_cx, d_cy + d_arm * 0.65), egui::vec2(ds_rect.width() * d_w, ds_rect.height() * d_arm)),
        3.0,
        accent_fill,
        stroke_thin,
        egui::StrokeKind::Outside,
    );
    painter.rect(
        egui::Rect::from_center_size(p(d_cx - d_arm * 0.50, d_cy), egui::vec2(ds_rect.width() * d_arm * 0.8, ds_rect.height() * d_w * 1.2)),
        3.0,
        accent_fill,
        stroke_thin,
        egui::StrokeKind::Outside,
    );
    painter.rect(
        egui::Rect::from_center_size(p(d_cx + d_arm * 0.50, d_cy), egui::vec2(ds_rect.width() * d_arm * 0.8, ds_rect.height() * d_w * 1.2)),
        3.0,
        accent_fill,
        stroke_thin,
        egui::StrokeKind::Outside,
    );

    // 4 circular face buttons (right)
    let fb_r = ds_rect.width() * 0.028;
    let draw_face_btn = |nx: f32, ny: f32| {
        let c = p(nx, ny);
        painter.circle(c, fb_r, Color32::WHITE, stroke_thin);
        c
    };
    // Triangle
    let c_tri = draw_face_btn(0.77, 0.29);
    let r_s = fb_r * 0.48;
    painter.add(egui::Shape::closed_line(
        vec![
            egui::pos2(c_tri.x, c_tri.y - r_s),
            egui::pos2(c_tri.x - r_s * 0.9, c_tri.y + r_s * 0.7),
            egui::pos2(c_tri.x + r_s * 0.9, c_tri.y + r_s * 0.7),
        ],
        stroke_thin,
    ));
    // Circle
    let c_cir = draw_face_btn(0.83, 0.38);
    painter.circle_stroke(c_cir, r_s * 0.9, stroke_thin);
    // Square
    let c_squ = draw_face_btn(0.71, 0.38);
    painter.rect_stroke(
        egui::Rect::from_center_size(c_squ, egui::vec2(r_s * 1.6, r_s * 1.6)),
        1.0,
        stroke_thin,
        egui::StrokeKind::Outside,
    );
    // Cross
    let c_cro = draw_face_btn(0.77, 0.47);
    painter.line_segment(
        [egui::pos2(c_cro.x - r_s * 0.8, c_cro.y - r_s * 0.8), egui::pos2(c_cro.x + r_s * 0.8, c_cro.y + r_s * 0.8)],
        stroke_thin,
    );
    painter.line_segment(
        [egui::pos2(c_cro.x + r_s * 0.8, c_cro.y - r_s * 0.8), egui::pos2(c_cro.x - r_s * 0.8, c_cro.y + r_s * 0.8)],
        stroke_thin,
    );

    // Symmetrical bottom analog sticks
    let stick_outer_r = ds_rect.width() * 0.068;
    let stick_inner_r = ds_rect.width() * 0.046;
    for sx in [0.37, 0.63] {
        let sc = p(sx, 0.56);
        painter.circle(sc, stick_outer_r, accent_fill, stroke_thin);
        painter.circle(sc, stick_inner_r, Color32::from_rgb(0xD1, 0xD1, 0xD6), stroke_thin);
    }

    // PS Home logo + Mute pill
    painter.circle(p(0.50, 0.54), ds_rect.width() * 0.025, Color32::WHITE, stroke_thin);
    painter.rect(
        egui::Rect::from_center_size(p(0.50, 0.61), egui::vec2(ds_rect.width() * 0.04, ds_rect.height() * 0.018)),
        2.0,
        accent_fill,
        stroke_thin,
        egui::StrokeKind::Outside,
    );
}
