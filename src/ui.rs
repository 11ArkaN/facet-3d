use crate::camera::CameraPreset;
use crate::file_assoc::FileAssocStatus;
use crate::model::{LoadedModel, SiblingModel};
use crate::renderer::{BgPreset, EnvPreset, ShadingMode, ToneMapping, ViewerSettings};
use egui::{
    Align, Color32, CornerRadius, Frame, Layout, Margin, Pos2, Rect, RichText, Sense, Stroke, Vec2,
};
use std::path::PathBuf;

// Precision optical workstation palette - all opaque or properly unmultiplied alpha
const BG_TITLEBAR: Color32 = Color32::from_rgb(15, 16, 20);
const BG_PANEL: Color32 = Color32::from_rgb(18, 19, 23);
const BG_SURFACE: Color32 = Color32::from_rgb(27, 29, 36);
const BG_ELEVATED: Color32 = Color32::from_rgb(38, 41, 50);
const BORDER_SUBTLE: Color32 = Color32::from_rgb(48, 52, 64);
const TEXT_PRIMARY: Color32 = Color32::from_rgb(242, 241, 236);
const TEXT_MUTED: Color32 = Color32::from_rgb(152, 156, 168);

// High-contrast tungsten amber accent system (WCAG AAA contrast on every state)
const ACCENT: Color32 = Color32::from_rgb(245, 158, 11);
const ACCENT_TEXT: Color32 = Color32::from_rgb(255, 214, 118); // bright gold on dark amber bg
const ACCENT_SURFACE: Color32 = Color32::from_rgb(56, 40, 14); // opaque dark amber tint
const ACCENT_SURFACE_HOVER: Color32 = Color32::from_rgb(72, 51, 18);
const DARK_INK: Color32 = Color32::from_rgb(15, 16, 20);

const GREEN: Color32 = Color32::from_rgb(52, 211, 153);
const RED: Color32 = Color32::from_rgb(248, 113, 113);
const CLOSE_HOVER_BG: Color32 = Color32::from_rgb(196, 43, 28);

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum InspectorTab {
    Overview,
    Outliner,
    Materials,
    Textures,
}

#[derive(Debug, Default)]
pub struct UiActions {
    pub open_dialog: bool,
    pub open_path: Option<PathBuf>,
    pub prev_model: bool,
    pub next_model: bool,
    pub camera_preset: Option<CameraPreset>,
    pub toggle_node_vis: Option<usize>,
    pub focus_node: Option<usize>,
    pub clear_focus: bool,
    pub save_screenshot: bool,
    pub reveal_in_explorer: bool,
    pub register_assoc: bool,
    pub unregister_assoc: bool,

    // Custom titlebar window controls
    pub window_drag: bool,
    pub window_minimize: bool,
    pub window_toggle_maximize: bool,
    pub window_close: bool,
}

pub struct UiState {
    pub show_folder_drawer: bool,
    pub show_inspector: bool,
    pub show_lighting_panel: bool,
    pub inspector_tab: InspectorTab,
    pub folder_filter: String,
    pub outliner_filter: String,
    pub selected_node: Option<usize>,
    pub lightbox_texture_idx: Option<usize>,
    pub status_toast: Option<(String, bool, std::time::Instant)>,
    pub thumb_textures: Vec<egui::TextureHandle>,
}

impl UiState {
    pub fn new() -> Self {
        Self {
            show_folder_drawer: true,
            show_inspector: true,
            show_lighting_panel: false,
            inspector_tab: InspectorTab::Overview,
            folder_filter: String::new(),
            outliner_filter: String::new(),
            selected_node: None,
            lightbox_texture_idx: None,
            status_toast: None,
            thumb_textures: Vec::new(),
        }
    }

    pub fn set_toast(&mut self, msg: impl Into<String>, is_error: bool) {
        self.status_toast = Some((msg.into(), is_error, std::time::Instant::now()));
    }

    pub fn rebuild_thumbnails(&mut self, ctx: &egui::Context, model: &LoadedModel) {
        self.thumb_textures.clear();
        self.lightbox_texture_idx = None;
        self.selected_node = None;
        for (i, img) in model.images.iter().enumerate() {
            let color_img = egui::ColorImage::from_rgba_unmultiplied(
                [img.thumb_width as usize, img.thumb_height as usize],
                &img.thumb_rgba,
            );
            let handle = ctx.load_texture(
                format!("facet_thumb_{i}_{}", img.name),
                color_img,
                egui::TextureOptions::LINEAR,
            );
            self.thumb_textures.push(handle);
        }
    }
}

pub fn apply_facet_theme(ctx: &egui::Context) {
    let mut style = (*ctx.style()).clone();
    style.spacing.item_spacing = Vec2::new(7.0, 6.0);
    style.spacing.button_padding = Vec2::new(9.0, 5.0);
    style.spacing.window_margin = Margin::same(10);

    let mut v = egui::Visuals::dark();
    v.panel_fill = BG_PANEL;
    v.window_fill = BG_PANEL;
    v.window_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    v.window_corner_radius = CornerRadius::same(8);
    v.faint_bg_color = BG_SURFACE;
    v.extreme_bg_color = Color32::from_rgb(13, 14, 18);
    v.override_text_color = Some(TEXT_PRIMARY);
    v.selection.bg_fill = ACCENT_SURFACE;
    v.selection.stroke = Stroke::new(1.0, ACCENT);

    v.widgets.noninteractive.bg_fill = BG_SURFACE;
    v.widgets.noninteractive.weak_bg_fill = BG_SURFACE;
    v.widgets.noninteractive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    v.widgets.noninteractive.fg_stroke = Stroke::new(1.0, TEXT_MUTED);
    v.widgets.noninteractive.corner_radius = CornerRadius::same(5);

    v.widgets.inactive.bg_fill = BG_SURFACE;
    v.widgets.inactive.weak_bg_fill = BG_SURFACE;
    v.widgets.inactive.bg_stroke = Stroke::new(1.0, BORDER_SUBTLE);
    v.widgets.inactive.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    v.widgets.inactive.corner_radius = CornerRadius::same(5);

    v.widgets.hovered.bg_fill = BG_ELEVATED;
    v.widgets.hovered.weak_bg_fill = BG_ELEVATED;
    v.widgets.hovered.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.hovered.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    v.widgets.hovered.corner_radius = CornerRadius::same(5);

    // Pressed/active state: crisp dark amber fill + high-contrast bright warm text
    v.widgets.active.bg_fill = ACCENT_SURFACE_HOVER;
    v.widgets.active.weak_bg_fill = ACCENT_SURFACE_HOVER;
    v.widgets.active.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.active.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    v.widgets.active.corner_radius = CornerRadius::same(5);

    v.widgets.open.bg_fill = BG_ELEVATED;
    v.widgets.open.weak_bg_fill = BG_ELEVATED;
    v.widgets.open.bg_stroke = Stroke::new(1.0, ACCENT);
    v.widgets.open.fg_stroke = Stroke::new(1.0, TEXT_PRIMARY);
    v.widgets.open.corner_radius = CornerRadius::same(5);

    style.visuals = v;
    ctx.set_style(style);
}

#[allow(clippy::too_many_arguments)]
pub fn draw_ui(
    ctx: &egui::Context,
    ui_state: &mut UiState,
    settings: &mut ViewerSettings,
    model: Option<&LoadedModel>,
    siblings: &[SiblingModel],
    active_sibling_idx: Option<usize>,
    assoc: &FileAssocStatus,
    fps: f32,
    load_error: Option<&str>,
    is_maximized: bool,
) -> UiActions {
    let mut actions = UiActions::default();

    // Auto-expire toast after 4 seconds
    if let Some((_, _, at)) = &ui_state.status_toast {
        if at.elapsed().as_secs_f32() > 4.2 {
            ui_state.status_toast = None;
        }
    }

    // Custom frameless integrated Titlebar + App Command Bar
    egui::TopBottomPanel::top("facet_top_bar")
        .exact_height(42.0)
        .frame(
            Frame::new()
                .fill(BG_TITLEBAR)
                .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                .inner_margin(Margin {
                    left: 12,
                    right: 0,
                    top: 0,
                    bottom: 0,
                }),
        )
        .show(ctx, |ui| {
            let full_bar_rect = ui.max_rect();

            ui.horizontal_centered(|ui| {
                // Vector-drawn Facet prism emblem
                draw_brand_emblem(ui, 18.0);
                ui.add_space(2.0);
                ui.label(
                    RichText::new("FACET")
                        .strong()
                        .size(13.0)
                        .color(ACCENT_TEXT)
                        .monospace(),
                );
                ui.label(RichText::new("3D").size(10.5).color(TEXT_MUTED).monospace());
                ui.separator();

                if ui.button("Open 3D").on_hover_text("Open .glb / .gltf / .fbx (Ctrl+O)").clicked() {
                    actions.open_dialog = true;
                }

                if siblings.len() > 1 {
                    if ui.button("<").on_hover_text("Previous model (Left Arrow)").clicked() {
                        actions.prev_model = true;
                    }
                    if ui.button(">").on_hover_text("Next model (Right Arrow)").clicked() {
                        actions.next_model = true;
                    }
                }

                if let Some(m) = model {
                    ui.separator();
                    ui.label(RichText::new(&m.stats.file_name).strong().color(TEXT_PRIMARY));
                    if let Some(idx) = active_sibling_idx {
                        ui.label(
                            RichText::new(format!("{} / {}", idx + 1, siblings.len()))
                                .monospace()
                                .size(11.0)
                                .color(TEXT_MUTED),
                        );
                    }
                    ui.label(
                        RichText::new(format_bytes(m.stats.file_size_bytes))
                            .monospace()
                            .size(11.0)
                            .color(TEXT_MUTED),
                    );
                }

                // Right-aligned controls: Window caption buttons + panel toggles + Explorer status
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.spacing_mut().item_spacing.x = 0.0;

                    // Native-style frameless window controls (Close, Maximize/Restore, Minimize)
                    if window_caption_button(ui, CaptionKind::Close, false)
                        .on_hover_text("Close")
                        .clicked()
                    {
                        actions.window_close = true;
                    }
                    if window_caption_button(ui, CaptionKind::Maximize, is_maximized)
                        .on_hover_text(if is_maximized { "Restore" } else { "Maximize" })
                        .clicked()
                    {
                        actions.window_toggle_maximize = true;
                    }
                    if window_caption_button(ui, CaptionKind::Minimize, false)
                        .on_hover_text("Minimize")
                        .clicked()
                    {
                        actions.window_minimize = true;
                    }

                    ui.spacing_mut().item_spacing.x = 7.0;
                    ui.add_space(6.0);
                    ui.separator();

                    // Drawer toggles
                    let insp_btn = toggle_pill(ui, "Inspector", ui_state.show_inspector);
                    if insp_btn.on_hover_text("Toggle Inspector (I)").clicked() {
                        ui_state.show_inspector = !ui_state.show_inspector;
                    }

                    let dir_btn = toggle_pill(
                        ui,
                        &format!("Folder ({})", siblings.len()),
                        ui_state.show_folder_drawer,
                    );
                    if dir_btn.on_hover_text("Toggle Folder Drawer (B)").clicked() {
                        ui_state.show_folder_drawer = !ui_state.show_folder_drawer;
                    }

                    ui.separator();

                    // Windows Explorer registration badge
                    if assoc.supported {
                        if assoc.registered {
                            ui.label(
                                RichText::new("Explorer Ready")
                                    .size(11.0)
                                    .color(GREEN)
                                    .monospace(),
                            )
                            .on_hover_text(format!(
                                "Windows Explorer double-click (.glb, .gltf, .fbx) opens:\n{}",
                                assoc.exe_path
                            ));
                        } else if ui
                            .add(
                                egui::Button::new(
                                    RichText::new("Register Explorer")
                                        .size(11.5)
                                        .color(DARK_INK)
                                        .strong(),
                                )
                                .fill(ACCENT)
                                .stroke(Stroke::NONE)
                                .corner_radius(CornerRadius::same(5)),
                            )
                            .clicked()
                        {
                            actions.register_assoc = true;
                        }
                    }

                    // Remaining middle drag zone fills unused titlebar width
                    let drag_rect = ui.available_rect_before_wrap();
                    let drag_resp = ui.interact(
                        Rect::from_min_max(
                            Pos2::new(drag_rect.min.x, full_bar_rect.min.y),
                            Pos2::new(drag_rect.max.x, full_bar_rect.max.y),
                        ),
                        egui::Id::new("facet_titlebar_drag"),
                        Sense::click_and_drag(),
                    );
                    if drag_resp.double_clicked() {
                        actions.window_toggle_maximize = true;
                    } else if drag_resp.drag_started_by(egui::PointerButton::Primary) {
                        actions.window_drag = true;
                    }
                });
            });
        });

    // Left collapsible Folder Browser drawer
    if ui_state.show_folder_drawer && !siblings.is_empty() {
        egui::SidePanel::left("facet_folder_drawer")
            .default_width(228.0)
            .min_width(180.0)
            .max_width(340.0)
            .frame(
                Frame::new()
                    .fill(BG_PANEL)
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                    .inner_margin(Margin::same(10)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    ui.label(
                        RichText::new(format!("FOLDER ({})", siblings.len()))
                            .size(11.0)
                            .monospace()
                            .color(TEXT_MUTED),
                    );
                    ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                        if model.is_some()
                            && ui
                                .small_button("Explorer")
                                .on_hover_text("Reveal active file in Windows Explorer")
                                .clicked()
                        {
                            actions.reveal_in_explorer = true;
                        }
                    });
                });

                ui.add_space(4.0);
                ui.add(
                    egui::TextEdit::singleline(&mut ui_state.folder_filter)
                        .hint_text("Filter models...")
                        .desired_width(f32::INFINITY),
                );
                ui.add_space(6.0);

                let q = ui_state.folder_filter.to_ascii_lowercase();
                egui::ScrollArea::vertical().show(ui, |ui| {
                    for (idx, item) in siblings.iter().enumerate() {
                        if !q.is_empty() && !item.name.to_ascii_lowercase().contains(&q) {
                            continue;
                        }
                        let is_active = active_sibling_idx == Some(idx);
                        let fill = if is_active {
                            ACCENT_SURFACE
                        } else {
                            Color32::TRANSPARENT
                        };
                        let stroke = if is_active {
                            Stroke::new(1.0, ACCENT)
                        } else {
                            Stroke::NONE
                        };

                        let resp = Frame::new()
                            .fill(fill)
                            .stroke(stroke)
                            .corner_radius(CornerRadius::same(5))
                            .inner_margin(Margin::symmetric(8, 5))
                            .show(ui, |ui| {
                                ui.set_width(ui.available_width());
                                ui.horizontal(|ui| {
                                    ui.label(
                                        RichText::new(&item.name)
                                            .size(12.0)
                                            .strong()
                                            .color(if is_active {
                                                ACCENT_TEXT
                                            } else {
                                                TEXT_PRIMARY
                                            }),
                                    );
                                });
                                ui.label(
                                    RichText::new(format_bytes(item.size_bytes))
                                        .size(10.5)
                                        .monospace()
                                        .color(if is_active {
                                            Color32::from_rgb(218, 194, 145)
                                        } else {
                                            TEXT_MUTED
                                        }),
                                );
                            })
                            .response
                            .interact(Sense::click());

                        if resp.clicked() && !is_active {
                            actions.open_path = Some(item.path.clone());
                        }
                    }
                });
            });
    }

    // Right collapsible Inspector drawer
    if ui_state.show_inspector {
        egui::SidePanel::right("facet_inspector")
            .default_width(306.0)
            .min_width(250.0)
            .max_width(420.0)
            .frame(
                Frame::new()
                    .fill(BG_PANEL)
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                    .inner_margin(Margin::same(10)),
            )
            .show(ctx, |ui| {
                ui.horizontal(|ui| {
                    for (tab, label) in [
                        (InspectorTab::Overview, "Info"),
                        (InspectorTab::Outliner, "Scene"),
                        (InspectorTab::Materials, "Materials"),
                        (InspectorTab::Textures, "Textures"),
                    ] {
                        if toggle_pill(ui, label, ui_state.inspector_tab == tab).clicked() {
                            ui_state.inspector_tab = tab;
                        }
                    }
                });
                ui.separator();

                egui::ScrollArea::vertical().show(ui, |ui| match ui_state.inspector_tab {
                    InspectorTab::Overview => {
                        draw_overview_tab(ui, model, assoc, &mut actions);
                    }
                    InspectorTab::Outliner => {
                        draw_outliner_tab(ui, model, ui_state, &mut actions);
                    }
                    InspectorTab::Materials => {
                        draw_materials_tab(ui, model);
                    }
                    InspectorTab::Textures => {
                        draw_textures_tab(ui, model, ui_state);
                    }
                });
            });
    }

    // Bottom viewport toolbar
    egui::TopBottomPanel::bottom("facet_bottom_bar")
        .exact_height(46.0)
        .frame(
            Frame::new()
                .fill(BG_PANEL)
                .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                .inner_margin(Margin::symmetric(12, 7)),
        )
        .show(ctx, |ui| {
            ui.horizontal_centered(|ui| {
                for (preset, lbl) in [
                    (CameraPreset::Iso, "Iso"),
                    (CameraPreset::Front, "Front"),
                    (CameraPreset::Right, "Side"),
                    (CameraPreset::Top, "Top"),
                ] {
                    if ui.button(lbl).clicked() {
                        actions.camera_preset = Some(preset);
                    }
                }
                if ui.button("Fit").on_hover_text("Reset & Fit camera (F)").clicked() {
                    actions.camera_preset = Some(CameraPreset::Iso);
                    actions.clear_focus = true;
                }

                ui.separator();

                for mode in [
                    ShadingMode::Pbr,
                    ShadingMode::Clay,
                    ShadingMode::Normals,
                    ShadingMode::Uv,
                ] {
                    if toggle_pill(ui, mode.label(), settings.shading_mode == mode).clicked() {
                        settings.shading_mode = mode;
                    }
                }
                if toggle_pill(ui, "Wire", settings.wireframe_overlay)
                    .on_hover_text("Wireframe Overlay (W)")
                    .clicked()
                {
                    settings.wireframe_overlay = !settings.wireframe_overlay;
                }

                ui.separator();

                if toggle_pill(ui, "Grid", settings.show_grid)
                    .on_hover_text("Toggle Ground Grid (G)")
                    .clicked()
                {
                    settings.show_grid = !settings.show_grid;
                }
                if toggle_pill(ui, "Shadow", settings.show_shadows).clicked() {
                    settings.show_shadows = !settings.show_shadows;
                }
                if toggle_pill(ui, "Bounds", settings.show_bounds).clicked() {
                    settings.show_bounds = !settings.show_bounds;
                }
                if toggle_pill(ui, "Spin", settings.auto_rotate)
                    .on_hover_text("Auto-Rotate Turntable (Space)")
                    .clicked()
                {
                    settings.auto_rotate = !settings.auto_rotate;
                }

                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    if ui
                        .button("PNG")
                        .on_hover_text("Export viewport screenshot (P)")
                        .clicked()
                    {
                        actions.save_screenshot = true;
                    }
                    if toggle_pill(ui, "Lighting", ui_state.show_lighting_panel).clicked() {
                        ui_state.show_lighting_panel = !ui_state.show_lighting_panel;
                    }
                });
            });
        });

    // Floating Lighting & Environment window
    if ui_state.show_lighting_panel {
        egui::Window::new("Lighting & Stage")
            .collapsible(false)
            .resizable(false)
            .anchor(egui::Align2::RIGHT_BOTTOM, Vec2::new(-16.0, -58.0))
            .show(ctx, |ui| {
                ui.set_width(276.0);

                ui.label(RichText::new("ENVIRONMENT").size(10.5).monospace().color(TEXT_MUTED));
                ui.horizontal_wrapped(|ui| {
                    for preset in EnvPreset::ALL {
                        if toggle_pill(ui, preset.label(), settings.env_preset == preset).clicked() {
                            settings.env_preset = preset;
                        }
                    }
                });

                ui.add_space(6.0);
                ui.label(RichText::new("BACKGROUND").size(10.5).monospace().color(TEXT_MUTED));
                ui.horizontal(|ui| {
                    for bg in BgPreset::ALL {
                        if toggle_pill(ui, bg.label(), settings.bg_preset == bg).clicked() {
                            settings.bg_preset = bg;
                        }
                    }
                });

                ui.add_space(6.0);
                ui.label(RichText::new("TONE MAPPING").size(10.5).monospace().color(TEXT_MUTED));
                ui.horizontal(|ui| {
                    for tm in [ToneMapping::Agx, ToneMapping::Aces, ToneMapping::Neutral] {
                        if toggle_pill(ui, tm.label(), settings.tone_mapping == tm).clicked() {
                            settings.tone_mapping = tm;
                        }
                    }
                });

                ui.add_space(8.0);
                ui.add(
                    egui::Slider::new(&mut settings.exposure, 0.25..=2.5)
                        .text("Exposure")
                        .fixed_decimals(2),
                );
                ui.add(
                    egui::Slider::new(&mut settings.env_intensity, 0.1..=2.5)
                        .text("IBL Strength")
                        .fixed_decimals(2),
                );
                ui.add(
                    egui::Slider::new(&mut settings.env_rotation_deg, 0.0..=360.0)
                        .text("Light Angle")
                        .suffix(" deg")
                        .fixed_decimals(0),
                );
            });
    }

    // Subtle viewport telemetry HUD
    if settings.show_hud {
        if let Some(m) = model {
            let x_off = if ui_state.show_folder_drawer && !siblings.is_empty() {
                244.0
            } else {
                14.0
            };
            egui::Area::new(egui::Id::new("facet_hud_overlay"))
                .fixed_pos(egui::pos2(x_off, 54.0))
                .interactable(false)
                .show(ctx, |ui| {
                    Frame::new()
                        .fill(Color32::from_rgba_unmultiplied(15, 16, 20, 210))
                        .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                        .corner_radius(CornerRadius::same(6))
                        .inner_margin(Margin::symmetric(10, 6))
                        .show(ui, |ui| {
                            ui.horizontal(|ui| {
                                ui.label(
                                    RichText::new(format!("{:.0} FPS", fps))
                                        .monospace()
                                        .size(11.0)
                                        .color(ACCENT_TEXT),
                                );
                                ui.label(RichText::new("|").color(BORDER_SUBTLE));
                                ui.label(
                                    RichText::new(format!("{} tris", format_count(m.stats.triangles)))
                                        .monospace()
                                        .size(11.0)
                                        .color(TEXT_PRIMARY),
                                );
                                ui.label(RichText::new("|").color(BORDER_SUBTLE));
                                ui.label(
                                    RichText::new(format!(
                                        "{:.2} x {:.2} x {:.2} m",
                                        m.stats.width, m.stats.height, m.stats.depth
                                    ))
                                    .monospace()
                                    .size(11.0)
                                    .color(TEXT_MUTED),
                                );
                                ui.label(RichText::new("|").color(BORDER_SUBTLE));
                                ui.label(
                                    RichText::new(format!("{} ms", m.stats.load_time_ms))
                                        .monospace()
                                        .size(11.0)
                                        .color(TEXT_MUTED),
                                );
                            });
                        });
                });
        }
    }

    // Empty state welcome overlay
    if model.is_none() {
        egui::Area::new(egui::Id::new("facet_empty_state"))
            .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(BG_PANEL)
                    .stroke(Stroke::new(1.0, BORDER_SUBTLE))
                    .corner_radius(CornerRadius::same(12))
                    .inner_margin(Margin::same(28))
                    .show(ui, |ui| {
                        ui.set_max_width(420.0);
                        ui.vertical_centered(|ui| {
                            ui.label(
                                RichText::new("FACET 3D")
                                    .size(22.0)
                                    .strong()
                                    .monospace()
                                    .color(ACCENT_TEXT),
                            );
                            ui.add_space(4.0);
                            ui.label(
                                RichText::new("Native Rust PBR Viewer for GLB, glTF & FBX")
                                    .size(13.0)
                                    .color(TEXT_MUTED),
                            );
                            ui.add_space(16.0);

                            if let Some(err) = load_error {
                                Frame::new()
                                    .fill(Color32::from_rgb(62, 22, 24))
                                    .stroke(Stroke::new(1.0, RED))
                                    .corner_radius(CornerRadius::same(6))
                                    .inner_margin(Margin::same(10))
                                    .show(ui, |ui| {
                                        ui.label(RichText::new(err).size(12.0).color(RED));
                                    });
                                ui.add_space(12.0);
                            }

                            if ui
                                .add(
                                    egui::Button::new(
                                        RichText::new("Open .GLB / .GLTF / .FBX File")
                                            .size(14.0)
                                            .strong()
                                            .color(DARK_INK),
                                    )
                                    .fill(ACCENT)
                                    .stroke(Stroke::NONE)
                                    .min_size(Vec2::new(240.0, 38.0))
                                    .corner_radius(CornerRadius::same(7)),
                                )
                                .clicked()
                            {
                                actions.open_dialog = true;
                            }

                            ui.add_space(10.0);
                            ui.label(
                                RichText::new("Or drag & drop any .glb, .gltf, or .fbx file onto this window")
                                    .size(12.0)
                                    .color(TEXT_MUTED),
                            );
                            ui.add_space(14.0);
                            ui.separator();
                            ui.add_space(8.0);
                            ui.label(
                                RichText::new(
                                    "LMB Orbit  |  RMB / MMB Pan  |  Scroll Zoom  |  Left/Right Next Model",
                                )
                                .size(11.0)
                                .monospace()
                                .color(TEXT_MUTED),
                            );
                        });
                    });
            });
    }

    // Texture full-size lightbox modal
    if let Some(tex_idx) = ui_state.lightbox_texture_idx {
        if let (Some(m), Some(handle)) = (model, ui_state.thumb_textures.get(tex_idx)) {
            let img = &m.images[tex_idx];
            let mut open = true;
            egui::Window::new(format!("Texture: {} ({}x{})", img.name, img.width, img.height))
                .open(&mut open)
                .collapsible(false)
                .resizable(true)
                .default_size(Vec2::new(520.0, 540.0))
                .anchor(egui::Align2::CENTER_CENTER, Vec2::ZERO)
                .show(ctx, |ui| {
                    let avail = ui.available_size();
                    let aspect = img.width.max(1) as f32 / img.height.max(1) as f32;
                    let draw_w = avail.x.min(avail.y * aspect).max(120.0);
                    let draw_h = draw_w / aspect;
                    ui.vertical_centered(|ui| {
                        ui.image(egui::load::SizedTexture::new(
                            handle.id(),
                            Vec2::new(draw_w, draw_h),
                        ));
                    });
                });
            if !open {
                ui_state.lightbox_texture_idx = None;
            }
        }
    }

    // Toast notification
    if let Some((msg, is_err, _)) = &ui_state.status_toast {
        let color = if *is_err { RED } else { GREEN };
        egui::Area::new(egui::Id::new("facet_toast"))
            .anchor(egui::Align2::CENTER_BOTTOM, Vec2::new(0.0, -60.0))
            .interactable(false)
            .show(ctx, |ui| {
                Frame::new()
                    .fill(BG_SURFACE)
                    .stroke(Stroke::new(1.0, color))
                    .corner_radius(CornerRadius::same(7))
                    .inner_margin(Margin::symmetric(14, 8))
                    .show(ui, |ui| {
                        ui.label(RichText::new(msg).size(12.0).color(color));
                    });
            });
    }

    // Subtle 1px outer frameless window border (when not maximized)
    if !is_maximized {
        let screen = ctx.screen_rect();
        ctx.layer_painter(egui::LayerId::new(
            egui::Order::Foreground,
            egui::Id::new("facet_window_border"),
        ))
        .rect_stroke(
            screen,
            CornerRadius::ZERO,
            Stroke::new(1.0, Color32::from_rgb(58, 63, 76)),
            egui::StrokeKind::Inside,
        );
    }

    actions
}

#[derive(Copy, Clone, PartialEq, Eq)]
enum CaptionKind {
    Minimize,
    Maximize,
    Close,
}

fn window_caption_button(ui: &mut egui::Ui, kind: CaptionKind, is_maximized: bool) -> egui::Response {
    let size = Vec2::new(44.0, 42.0);
    let (rect, resp) = ui.allocate_exact_size(size, Sense::click());
    let hovered = resp.hovered();
    let pressed = resp.is_pointer_button_down_on();

    let bg = if kind == CaptionKind::Close {
        if pressed {
            Color32::from_rgb(168, 35, 22)
        } else if hovered {
            CLOSE_HOVER_BG
        } else {
            Color32::TRANSPARENT
        }
    } else if pressed {
        Color32::from_rgb(52, 56, 68)
    } else if hovered {
        BG_ELEVATED
    } else {
        Color32::TRANSPARENT
    };

    if bg != Color32::TRANSPARENT {
        ui.painter().rect_filled(rect, CornerRadius::ZERO, bg);
    }

    let icon_color = if kind == CaptionKind::Close && hovered {
        Color32::WHITE
    } else if hovered {
        TEXT_PRIMARY
    } else {
        TEXT_MUTED
    };
    let stroke = Stroke::new(1.3, icon_color);
    let c = rect.center();

    match kind {
        CaptionKind::Minimize => {
            ui.painter().line_segment(
                [Pos2::new(c.x - 5.0, c.y + 1.0), Pos2::new(c.x + 5.0, c.y + 1.0)],
                stroke,
            );
        }
        CaptionKind::Maximize => {
            if is_maximized {
                // Overlapping restore squares
                let front = Rect::from_center_size(Pos2::new(c.x - 1.0, c.y + 1.0), Vec2::splat(8.0));
                let back = Rect::from_center_size(Pos2::new(c.x + 1.5, c.y - 1.5), Vec2::splat(8.0));
                ui.painter().line_segment([back.left_top(), back.right_top()], stroke);
                ui.painter().line_segment([back.right_top(), back.right_bottom()], stroke);
                ui.painter().rect_stroke(front, CornerRadius::ZERO, stroke, egui::StrokeKind::Middle);
            } else {
                let r = Rect::from_center_size(c, Vec2::splat(9.0));
                ui.painter().rect_stroke(r, CornerRadius::ZERO, stroke, egui::StrokeKind::Middle);
            }
        }
        CaptionKind::Close => {
            let d = 4.6;
            ui.painter().line_segment([Pos2::new(c.x - d, c.y - d), Pos2::new(c.x + d, c.y + d)], stroke);
            ui.painter().line_segment([Pos2::new(c.x + d, c.y - d), Pos2::new(c.x - d, c.y + d)], stroke);
        }
    }

    resp
}

fn draw_brand_emblem(ui: &mut egui::Ui, size: f32) {
    let (rect, _) = ui.allocate_exact_size(Vec2::splat(size), Sense::hover());
    let c = rect.center();
    let r = size * 0.44;
    let dx = r * 0.866;
    let dy = r * 0.5;

    let top = Pos2::new(c.x, c.y - r);
    let right = Pos2::new(c.x + dx, c.y - dy);
    let bot_right = Pos2::new(c.x + dx, c.y + dy);
    let bot = Pos2::new(c.x, c.y + r);
    let bot_left = Pos2::new(c.x - dx, c.y + dy);
    let left = Pos2::new(c.x - dx, c.y - dy);

    let p = ui.painter();
    p.add(egui::Shape::convex_polygon(
        vec![top, right, c, left],
        Color32::from_rgb(255, 190, 74),
        Stroke::NONE,
    ));
    p.add(egui::Shape::convex_polygon(
        vec![left, c, bot, bot_left],
        Color32::from_rgb(225, 96, 38),
        Stroke::NONE,
    ));
    p.add(egui::Shape::convex_polygon(
        vec![right, bot_right, bot, c],
        Color32::from_rgb(92, 102, 120),
        Stroke::NONE,
    ));
}

fn draw_overview_tab(
    ui: &mut egui::Ui,
    model: Option<&LoadedModel>,
    assoc: &FileAssocStatus,
    actions: &mut UiActions,
) {
    if let Some(m) = model {
        section_header(ui, "DIMENSIONS");
        metric_row(ui, "Width (X)", &format_meters(m.stats.width));
        metric_row(ui, "Height (Y)", &format_meters(m.stats.height));
        metric_row(ui, "Depth (Z)", &format_meters(m.stats.depth));

        ui.add_space(10.0);
        section_header(ui, "GEOMETRY");
        metric_row(ui, "Triangles", &format_int(m.stats.triangles));
        metric_row(ui, "Vertices", &format_int(m.stats.vertices));
        metric_row(ui, "Meshes", &m.stats.meshes.to_string());
        metric_row(ui, "Scene Nodes", &m.stats.nodes.to_string());
        metric_row(ui, "Materials", &m.stats.materials.to_string());
        metric_row(ui, "Textures", &m.stats.textures.to_string());

        ui.add_space(10.0);
        section_header(ui, "ASSET METADATA");
        metric_row(ui, "Format", &m.stats.format_label);
        metric_row(ui, "File Size", &format_bytes(m.stats.file_size_bytes));
        metric_row(ui, "Load Time", &format!("{} ms", m.stats.load_time_ms));
        if let Some(gen) = &m.stats.generator {
            ui.add_space(2.0);
            ui.label(RichText::new("Generator").size(11.0).color(TEXT_MUTED));
            ui.label(RichText::new(gen).size(11.5).monospace().color(TEXT_PRIMARY));
        }

        if !m.stats.extensions_used.is_empty() {
            ui.add_space(10.0);
            section_header(ui, "EXTENSIONS / FEATURES");
            ui.horizontal_wrapped(|ui| {
                for ext in &m.stats.extensions_used {
                    Frame::new()
                        .fill(ACCENT_SURFACE)
                        .stroke(Stroke::new(1.0, ACCENT))
                        .corner_radius(CornerRadius::same(4))
                        .inner_margin(Margin::symmetric(6, 2))
                        .show(ui, |ui| {
                            ui.label(RichText::new(ext).size(10.5).monospace().color(ACCENT_TEXT));
                        });
                }
            });
        }
        ui.add_space(12.0);
    } else {
        ui.label(RichText::new("No model loaded.").color(TEXT_MUTED));
        ui.add_space(12.0);
    }

    if assoc.supported {
        section_header(ui, "WINDOWS EXPLORER INTEGRATION");
        Frame::new()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(10))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    ui.label(RichText::new("Status:").size(12.0).color(TEXT_MUTED));
                    if assoc.registered {
                        ui.label(RichText::new("Registered (.glb, .gltf, .fbx)").strong().color(GREEN));
                    } else {
                        ui.label(RichText::new("Not registered").strong().color(ACCENT_TEXT));
                    }
                });
                ui.add_space(4.0);
                ui.label(
                    RichText::new("Registers HKCU file associations so Windows Explorer recognizes .glb, .gltf, and .fbx files and opens them on double-click.")
                        .size(11.0)
                        .color(TEXT_MUTED),
                );
                ui.add_space(8.0);
                ui.horizontal(|ui| {
                    if ui.button("Register in Explorer").clicked() {
                        actions.register_assoc = true;
                    }
                    if assoc.registered && ui.button("Unregister").clicked() {
                        actions.unregister_assoc = true;
                    }
                });
            });
    }
}

fn draw_outliner_tab(
    ui: &mut egui::Ui,
    model: Option<&LoadedModel>,
    ui_state: &mut UiState,
    actions: &mut UiActions,
) {
    let Some(m) = model else {
        ui.label(RichText::new("No scene loaded.").color(TEXT_MUTED));
        return;
    };

    ui.horizontal(|ui| {
        ui.add(
            egui::TextEdit::singleline(&mut ui_state.outliner_filter)
                .hint_text("Search nodes...")
                .desired_width(ui.available_width() - 54.0),
        );
        if ui_state.selected_node.is_some() && ui.button("Clear").clicked() {
            ui_state.selected_node = None;
            actions.clear_focus = true;
        }
    });
    ui.add_space(6.0);

    let q = ui_state.outliner_filter.to_ascii_lowercase();
    for node in &m.nodes {
        if !q.is_empty() && !node.name.to_ascii_lowercase().contains(&q) {
            continue;
        }
        let is_sel = ui_state.selected_node == Some(node.id);
        ui.horizontal(|ui| {
            let indent = (node.depth.min(6) as f32) * 10.0;
            ui.add_space(indent);

            let eye = if node.visible { "ON" } else { "--" };
            let eye_col = if node.visible { GREEN } else { TEXT_MUTED };
            if ui
                .add(
                    egui::Button::new(RichText::new(eye).monospace().size(10.0).color(eye_col))
                        .min_size(Vec2::new(24.0, 18.0)),
                )
                .clicked()
            {
                actions.toggle_node_vis = Some(node.id);
            }

            let name_col = if is_sel {
                ACCENT_TEXT
            } else if node.visible {
                TEXT_PRIMARY
            } else {
                TEXT_MUTED
            };
            let btn = ui.selectable_label(is_sel, RichText::new(&node.name).size(12.0).color(name_col));
            if btn.clicked() {
                ui_state.selected_node = Some(node.id);
                if node.has_bounds {
                    actions.focus_node = Some(node.id);
                }
            }
            if node.triangles > 0 {
                ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
                    ui.label(
                        RichText::new(format_count(node.triangles))
                            .monospace()
                            .size(10.5)
                            .color(TEXT_MUTED),
                    );
                });
            }
        });
    }
}

fn draw_materials_tab(ui: &mut egui::Ui, model: Option<&LoadedModel>) {
    let Some(m) = model else {
        ui.label(RichText::new("No materials loaded.").color(TEXT_MUTED));
        return;
    };

    let count = m.stats.materials;
    if count == 0 {
        ui.label(RichText::new("Model uses default material.").color(TEXT_MUTED));
        return;
    }

    for mat in m.materials.iter().take(count) {
        Frame::new()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(9))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    let swatch = Color32::from_rgb(
                        (mat.base_color_factor[0].clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8,
                        (mat.base_color_factor[1].clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8,
                        (mat.base_color_factor[2].clamp(0.0, 1.0).powf(1.0 / 2.2) * 255.0) as u8,
                    );
                    let (rect, _) = ui.allocate_exact_size(Vec2::splat(16.0), Sense::hover());
                    ui.painter().rect_filled(rect, CornerRadius::same(3), swatch);
                    ui.painter().rect_stroke(
                        rect,
                        CornerRadius::same(3),
                        Stroke::new(1.0, BORDER_SUBTLE),
                        egui::StrokeKind::Inside,
                    );
                    ui.label(RichText::new(&mat.name).strong().size(12.5).color(TEXT_PRIMARY));
                });

                ui.add_space(4.0);
                metric_row(ui, "Metallic", &format!("{:.2}", mat.metallic_factor));
                metric_row(ui, "Roughness", &format!("{:.2}", mat.roughness_factor));
                if mat.clearcoat_factor > 0.001 {
                    metric_row(
                        ui,
                        "Clearcoat",
                        &format!("{:.2} (r={:.2})", mat.clearcoat_factor, mat.clearcoat_roughness),
                    );
                }
                if mat.transmission_factor > 0.001 {
                    metric_row(
                        ui,
                        "Transmission",
                        &format!("{:.2} (IOR {:.2})", mat.transmission_factor, mat.ior),
                    );
                }
                if mat.emissive_factor[0] + mat.emissive_factor[1] + mat.emissive_factor[2] > 0.001
                    || mat.emissive_tex.is_some()
                {
                    metric_row(
                        ui,
                        "Emissive Strength",
                        &format!("{:.2}x", mat.emissive_strength),
                    );
                }

                let mut tags = Vec::new();
                if mat.base_color_tex.is_some() { tags.push("Albedo"); }
                if mat.normal_tex.is_some() { tags.push("Normal"); }
                if mat.metallic_roughness_tex.is_some() { tags.push("ORM/MR"); }
                if mat.occlusion_tex.is_some() { tags.push("AO"); }
                if mat.emissive_tex.is_some() { tags.push("Emissive"); }
                if mat.clearcoat_tex.is_some() { tags.push("Clearcoat"); }
                if mat.double_sided { tags.push("2-Sided"); }
                if mat.unlit { tags.push("Unlit"); }

                if !tags.is_empty() {
                    ui.add_space(4.0);
                    ui.horizontal_wrapped(|ui| {
                        for t in tags {
                            Frame::new()
                                .fill(BG_ELEVATED)
                                .corner_radius(CornerRadius::same(3))
                                .inner_margin(Margin::symmetric(5, 1))
                                .show(ui, |ui| {
                                    ui.label(RichText::new(t).size(10.0).monospace().color(TEXT_MUTED));
                                });
                        }
                    });
                }
            });
        ui.add_space(6.0);
    }
}

fn draw_textures_tab(
    ui: &mut egui::Ui,
    model: Option<&LoadedModel>,
    ui_state: &mut UiState,
) {
    let Some(m) = model else {
        ui.label(RichText::new("No textures loaded.").color(TEXT_MUTED));
        return;
    };

    if m.texture_catalog.is_empty() {
        ui.label(RichText::new("This model has no embedded textures.").color(TEXT_MUTED));
        return;
    }

    for entry in &m.texture_catalog {
        Frame::new()
            .fill(BG_SURFACE)
            .stroke(Stroke::new(1.0, BORDER_SUBTLE))
            .corner_radius(CornerRadius::same(6))
            .inner_margin(Margin::same(8))
            .show(ui, |ui| {
                ui.set_width(ui.available_width());
                ui.horizontal(|ui| {
                    if let Some(handle) = ui_state.thumb_textures.get(entry.image_index) {
                        let resp = ui
                            .add(
                                egui::Image::new(egui::load::SizedTexture::new(
                                    handle.id(),
                                    Vec2::splat(62.0),
                                ))
                                .corner_radius(CornerRadius::same(4))
                                .sense(Sense::click()),
                            )
                            .on_hover_text("Click to inspect full texture");
                        if resp.clicked() {
                            ui_state.lightbox_texture_idx = Some(entry.image_index);
                        }
                    }
                    ui.vertical(|ui| {
                        ui.label(RichText::new(&entry.slot_label).strong().size(12.0).color(ACCENT_TEXT));
                        ui.label(RichText::new(&entry.material_name).size(11.5).color(TEXT_PRIMARY));
                        ui.label(
                            RichText::new(format!(
                                "{} x {}  |  {}",
                                entry.width,
                                entry.height,
                                if entry.is_srgb { "sRGB" } else { "Linear" }
                            ))
                            .monospace()
                            .size(10.5)
                            .color(TEXT_MUTED),
                        );
                    });
                });
            });
        ui.add_space(6.0);
    }
}

fn section_header(ui: &mut egui::Ui, title: &str) {
    ui.label(RichText::new(title).size(10.5).monospace().strong().color(TEXT_MUTED));
    ui.add_space(3.0);
}

fn metric_row(ui: &mut egui::Ui, key: &str, val: &str) {
    ui.horizontal(|ui| {
        ui.label(RichText::new(key).size(11.5).color(TEXT_MUTED));
        ui.with_layout(Layout::right_to_left(Align::Center), |ui| {
            ui.label(RichText::new(val).size(11.5).monospace().color(TEXT_PRIMARY));
        });
    });
}

fn toggle_pill(ui: &mut egui::Ui, label: &str, active: bool) -> egui::Response {
    let fill = if active { ACCENT_SURFACE } else { BG_SURFACE };
    let stroke = if active {
        Stroke::new(1.0, ACCENT)
    } else {
        Stroke::new(1.0, BORDER_SUBTLE)
    };
    let text_col = if active { ACCENT_TEXT } else { TEXT_PRIMARY };
    let text = if active {
        RichText::new(label).size(11.5).strong().color(text_col)
    } else {
        RichText::new(label).size(11.5).color(text_col)
    };
    ui.add(
        egui::Button::new(text)
            .fill(fill)
            .stroke(stroke)
            .corner_radius(CornerRadius::same(5)),
    )
}

fn format_bytes(b: u64) -> String {
    if b >= 1_048_576 {
        format!("{:.2} MB", b as f64 / 1_048_576.0)
    } else if b >= 1024 {
        format!("{:.1} KB", b as f64 / 1024.0)
    } else {
        format!("{b} B")
    }
}

fn format_count(n: usize) -> String {
    if n >= 1_000_000 {
        format!("{:.2}M", n as f64 / 1_000_000.0)
    } else if n >= 1_000 {
        format!("{:.1}k", n as f64 / 1_000.0)
    } else {
        n.to_string()
    }
}

fn format_int(n: usize) -> String {
    let s = n.to_string();
    let mut out = String::with_capacity(s.len() + s.len() / 3);
    for (i, ch) in s.chars().rev().enumerate() {
        if i > 0 && i % 3 == 0 {
            out.push(',');
        }
        out.push(ch);
    }
    out.chars().rev().collect()
}

fn format_meters(m: f32) -> String {
    if m < 0.01 {
        format!("{:.1} mm", m * 1000.0)
    } else if m < 1.0 {
        format!("{:.1} cm", m * 100.0)
    } else {
        format!("{:.2} m", m)
    }
}
