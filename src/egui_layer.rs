use std::collections::VecDeque;

use crate::{
    camera::{Camera, CameraView},
    io, mesh,
};

#[derive(Clone, Copy, PartialEq, Eq)]
pub(crate) enum WelcomeAction {
    Open,
    New,
}

pub(crate) fn show_welcome_dialog(
    ctx: &egui::Context,
    open: &mut bool,
    busy: bool,
) -> Option<WelcomeAction> {
    if !*open {
        return None;
    }
    let mut action = None;
    egui::Modal::new(egui::Id::unique("welcome_dialog")).show(ctx, |ui| {
        ui.set_min_width(320.0);
        ui.heading("Trifolae");
        ui.label("SDF + CSG scriptable CAD");
        ui.add_space(8.0);
        ui.horizontal(|ui| {
            ui.spacing_mut().button_padding.x = ui.text_style_height(&egui::TextStyle::Button);
            if ui.add_enabled(!busy, egui::Button::new("開く")).clicked() {
                action = Some(WelcomeAction::Open);
            }
            if ui
                .add_enabled(!busy, egui::Button::new("新規作成"))
                .clicked()
            {
                action = Some(WelcomeAction::New);
            }
        });
        ui.add_space(8.0);
        ui.small("Ctrl+O で開く · Ctrl+N で新規作成");
    });
    action
}

pub(crate) fn show_file_drop_overlay(ctx: &egui::Context) {
    let rect = ctx.input(|input| input.content_rect());
    let painter = ctx.layer_painter(egui::LayerId::new(
        egui::Order::Foreground,
        egui::Id::unique("file_drop_overlay"),
    ));
    painter.rect_filled(rect, 0.0, egui::Color32::from_black_alpha(120));
    painter.text(
        rect.center(),
        egui::Align2::CENTER_CENTER,
        "シーンを開く",
        egui::FontId::proportional(28.0),
        egui::Color32::WHITE,
    );
}

#[derive(Default)]
pub(crate) struct PanelActions {
    pub(crate) reset_camera: bool,
    pub(crate) fps_limit: Option<u32>,
    pub(crate) render_resolution_percent: Option<u32>,
    pub(crate) fov_degrees: Option<f32>,
    pub(crate) orthographic: Option<bool>,
    pub(crate) show_guides: Option<bool>,
    pub(crate) camera_view: Option<CameraView>,
    pub(crate) export_format: Option<mesh::ExportFormat>,
}

pub(crate) fn show_log_panel(
    ui: &mut egui::Ui,
    fps: f32,
    fps_limit: u32,
    render_resolution_percent: u32,
    export_progress: Option<f32>,
    logs: &VecDeque<String>,
    camera: Camera,
    show_guides: bool,
    export_format: crate::mesh::ExportFormat,
) -> (f32, PanelActions) {
    let mut actions = PanelActions::default();
    let panel_fill = ui.visuals().panel_fill;
    let mut fov_degrees = camera.fov_degrees;
    let mut guides = show_guides;
    let mut orthographic = camera.orthographic;
    let mut fps_limit = fps_limit as i32;
    let mut render_resolution_percent = render_resolution_percent as i32;
    let export_format_before = export_format;
    let mut export_format = export_format;
    let panel = egui::Panel::bottom("log_panel")
        .resizable(true)
        .default_size(132.0)
        .size_range(76.0..=320.0)
        .frame(
            egui::Frame::new()
                .fill(panel_fill)
                .inner_margin(egui::Margin::same(8)),
        )
        .show(ui, |ui| {
            ui.horizontal_wrapped(|ui| {
                ui.strong("ログ");
                ui.separator();
                egui::global_theme_preference_buttons(ui);
                ui.separator();
                ui.label(format!("wgpu FPS {:.0}", fps));
                ui.separator();
                let fps_slider = ui.add_sized(
                    [190.0, ui.spacing().interact_size.y],
                    egui::Slider::new(&mut fps_limit, 0..=120)
                        .step_by(5.0)
                        .custom_formatter(|value, _| {
                            if value == 0.0 {
                                "制限なし".to_owned()
                            } else {
                                format!("{value:.0} FPS")
                            }
                        })
                        .text("FPS上限"),
                );
                if fps_slider.changed() {
                    actions.fps_limit = Some(fps_limit as u32);
                }
                ui.separator();
                let resolution_slider = ui.add_sized(
                    [190.0, ui.spacing().interact_size.y],
                    egui::Slider::new(&mut render_resolution_percent, 20..=100)
                        .step_by(5.0)
                        .custom_formatter(|value, _| format!("{value:.0}%"))
                        .text("描画解像度"),
                );
                if resolution_slider.changed() {
                    actions.render_resolution_percent = Some(render_resolution_percent as u32);
                }
                ui.separator();
                egui::ComboBox::from_id_salt("export_format")
                    .selected_text(match export_format {
                        crate::mesh::ExportFormat::Obj => "OBJ",
                        crate::mesh::ExportFormat::Stl => "STL (binary)",
                    })
                    .show_ui(ui, |ui| {
                        ui.selectable_value(
                            &mut export_format,
                            crate::mesh::ExportFormat::Stl,
                            "STL (binary)",
                        );
                        ui.selectable_value(
                            &mut export_format,
                            crate::mesh::ExportFormat::Obj,
                            "OBJ",
                        );
                    });
                if export_format != export_format_before {
                    actions.export_format = Some(export_format);
                }
                actions.reset_camera = ui.button("カメラリセット").clicked();
                let slider = ui
                    .add_enabled_ui(!orthographic, |ui| {
                        ui.add_sized(
                            [220.0, ui.spacing().interact_size.y],
                            egui::Slider::new(&mut fov_degrees, 1.0..=120.0)
                                .text("視野角")
                                .max_decimals(1),
                        )
                    })
                    .inner;
                if slider.changed() {
                    actions.fov_degrees = Some(fov_degrees);
                }
                if ui.checkbox(&mut orthographic, "正投影").changed() {
                    actions.orthographic = Some(orthographic);
                }
                if ui.checkbox(&mut guides, "グリッド・軸").changed() {
                    actions.show_guides = Some(guides);
                }
            });
            ui.separator();
            egui::ScrollArea::vertical()
                .stick_to_bottom(true)
                .auto_shrink([false, false])
                .show(ui, |ui| {
                    for message in logs {
                        ui.add(
                            egui::Label::new(
                                egui::RichText::new(message)
                                    .monospace()
                                    .color(ui.visuals().text_color()),
                            )
                            .selectable(true),
                        );
                    }
                });
        });
    if let Some(progress) = export_progress {
        egui::Area::new(egui::Id::unique("mesh_export_progress"))
            .order(egui::Order::Foreground)
            .anchor(egui::Align2::RIGHT_BOTTOM, egui::vec2(-12.0, -12.0))
            .show(ui.ctx(), |ui| {
                egui::Frame::popup(ui.style()).show(ui, |ui| {
                    ui.set_width(220.0);
                    ui.label("メッシュを書き出しています");
                    ui.add(egui::ProgressBar::new(progress.clamp(0.0, 1.0)).show_percentage());
                });
            });
    }
    (panel.response.rect.top(), actions)
}

pub(crate) fn show_camera_indicator(
    ctx: &egui::Context,
    viewport_bottom: f32,
    camera: Camera,
) -> Option<CameraView> {
    let area_size = egui::vec2(116.0, 116.0);
    let position = egui::pos2(12.0, (viewport_bottom - area_size.y - 12.0).max(0.0));
    let (right, up) = camera.screen_axes();
    let axes = [
        (
            "X",
            [1.0, 0.0, 0.0],
            egui::Color32::from_rgb(255, 62, 54),
            egui::Color32::from_rgb(116, 47, 48),
            CameraView::PositiveX,
            CameraView::NegativeX,
        ),
        (
            "Y",
            [0.0, 1.0, 0.0],
            egui::Color32::from_rgb(72, 235, 104),
            egui::Color32::from_rgb(48, 113, 67),
            CameraView::PositiveY,
            CameraView::NegativeY,
        ),
        (
            "Z",
            [0.0, 0.0, 1.0],
            egui::Color32::from_rgb(70, 153, 255),
            egui::Color32::from_rgb(45, 79, 127),
            CameraView::PositiveZ,
            CameraView::NegativeZ,
        ),
    ];
    let mut selected = None;
    egui::Area::new(egui::Id::unique("camera_indicator"))
        .order(egui::Order::Foreground)
        .fixed_pos(position)
        .show(ctx, |ui| {
            let (rect, _) = ui.allocate_exact_size(area_size, egui::Sense::hover());
            let painter = ui.painter().with_clip_rect(rect);
            let center = rect.center();
            for (name, axis, positive_color, negative_color, positive_view, negative_view) in axes {
                let projected_x = axis[0] * right[0] + axis[1] * right[1] + axis[2] * right[2];
                let projected_y = axis[0] * up[0] + axis[1] * up[1] + axis[2] * up[2];
                let screen_axis = egui::vec2(projected_x, -projected_y) * 27.0;
                let positive_tip = center + screen_axis;
                let negative_tip = center - screen_axis;
                painter.line_segment(
                    [center, positive_tip],
                    egui::Stroke::new(2.2, positive_color),
                );
                painter.line_segment(
                    [center, negative_tip],
                    egui::Stroke::new(1.7, negative_color),
                );
                painter.circle_filled(center, 3.0, ui.visuals().text_color());

                for (sign, tip, color, view) in [
                    ("+", positive_tip, positive_color, positive_view),
                    ("−", negative_tip, negative_color, negative_view),
                ] {
                    let hit_rect = egui::Rect::from_center_size(tip, egui::vec2(18.0, 18.0));
                    let response = ui.interact(
                        hit_rect,
                        egui::Id::unique(("camera-axis", name, sign)),
                        egui::Sense::click(),
                    );
                    painter.circle_filled(tip, if response.hovered() { 5.4 } else { 4.2 }, color);
                    painter.circle_stroke(
                        tip,
                        if response.hovered() { 5.4 } else { 4.2 },
                        egui::Stroke::new(1.0, ui.visuals().widgets.noninteractive.fg_stroke.color),
                    );
                    if response.clicked() {
                        selected = Some(view);
                    }
                }
            }
        });
    selected
}

pub(crate) fn install_japanese_font(ctx: &egui::Context) {
    let mut installed = 0;
    for (path, index) in io::system_japanese_fonts() {
        let Ok(bytes) = io::read_binary(&path) else {
            continue;
        };
        let mut data = egui::FontData::from_owned(bytes);
        data.index = index;
        let font_name = format!("system-japanese-{installed}");
        ctx.add_font(egui::FontInsert::new(
            &font_name,
            data,
            vec![
                egui::InsertFontFamily {
                    family: egui::FontFamily::Proportional,
                    priority: egui::FontPriority::Lowest,
                },
                egui::InsertFontFamily {
                    family: egui::FontFamily::Monospace,
                    priority: egui::FontPriority::Lowest,
                },
            ],
        ));
        eprintln!("日本語フォントを読み込みました: {}", path.display());
        installed += 1;
    }
    if installed == 0 {
        eprintln!("日本語フォントが見つかりません。ログ表示に豆腐が出る場合があります。");
    }
}
