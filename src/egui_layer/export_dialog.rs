use std::path::PathBuf;

use crate::mesh::{ExportFormat, ExportOptions};

pub(crate) enum ExportDialogAction {
    Browse,
    Export,
    Cancel,
}

pub(crate) struct ExportDialog {
    format: ExportFormat,
    cell_size: String,
    tolerance: String,
    path_text: String,
    native_path: Option<PathBuf>,
    pub(crate) overwrite_path: Option<PathBuf>,
    pub(crate) error: Option<String>,
}

impl ExportDialog {
    pub(crate) fn new(options: ExportOptions, path: PathBuf) -> Self {
        let mut dialog = Self {
            format: options.format,
            cell_size: options.cell_size_mm.to_string(),
            tolerance: options.simplify_mm.to_string(),
            path_text: String::new(),
            native_path: None,
            overwrite_path: None,
            error: None,
        };
        dialog.set_path(path);
        dialog
    }

    pub(crate) fn set_path(&mut self, path: PathBuf) {
        let path = path.with_extension(self.format.extension());
        self.path_text = path.display().to_string();
        self.native_path = Some(path);
        self.error = None;
    }

    pub(crate) fn destination(&self) -> Option<PathBuf> {
        let path = if let Some(path) = &self.native_path {
            path.clone()
        } else {
            PathBuf::from(self.path_text.trim())
        };
        path.file_name()?;
        Some(path.with_extension(self.format.extension()))
    }

    pub(crate) fn extension(&self) -> &'static str {
        self.format.extension()
    }

    pub(crate) fn options(&self) -> Option<ExportOptions> {
        let cell_size_mm: f32 = self.cell_size.trim().parse().ok()?;
        let simplify_mm: f32 = self.tolerance.trim().parse().ok()?;
        if !cell_size_mm.is_finite()
            || cell_size_mm <= 0.0
            || !simplify_mm.is_finite()
            || simplify_mm < 0.0
        {
            return None;
        }
        Some(ExportOptions {
            format: self.format,
            cell_size_mm,
            simplify_mm,
        })
    }

    pub(crate) fn show(
        &mut self,
        ctx: &egui::Context,
        choosing_path: bool,
    ) -> Option<ExportDialogAction> {
        let modal = egui::Modal::new(egui::Id::unique("export_dialog")).show(ctx, |ui| {
            ui.set_width((ctx.content_rect().width() - 48.0).clamp(0.0, 410.0));
            ui.heading("メッシュを書き出す");
            if let Some(path) = &self.overwrite_path {
                ui.label("同名のファイルが存在します。上書きしますか？");
                ui.label(path.display().to_string());
                return ui
                    .horizontal(|ui| {
                        if ui.button("戻る").clicked() {
                            self.overwrite_path = None;
                            None
                        } else if ui.button("上書きして書き出す").clicked() {
                            Some(ExportDialogAction::Export)
                        } else {
                            None
                        }
                    })
                    .inner;
            }
            let mut action = None;
            ui.add_enabled_ui(!choosing_path, |ui| {
                let old_format = self.format;
                egui::Grid::new("export_options").show(ui, |ui| {
                    ui.label("形式");
                    egui::ComboBox::from_id_salt("mesh_format")
                        .selected_text(self.format.label())
                        .show_ui(ui, |ui| {
                            for format in [ExportFormat::Stl, ExportFormat::Obj] {
                                ui.selectable_value(&mut self.format, format, format.label());
                            }
                        });
                    ui.end_row();
                    ui.label("セルサイズ (mm)");
                    ui.add(egui::TextEdit::singleline(&mut self.cell_size).desired_width(96.0));
                    ui.end_row();
                    ui.label("簡略化の許容誤差 (mm)");
                    ui.add(egui::TextEdit::singleline(&mut self.tolerance).desired_width(96.0))
                        .on_hover_text("0 で簡略化なし");
                    ui.end_row();
                });
                if old_format != self.format
                    && let Some(path) = self.destination()
                {
                    self.set_path(path);
                }
                ui.horizontal(|ui| {
                    ui.label("保存先");
                    if ui.button("参照…").clicked() {
                        action = Some(ExportDialogAction::Browse);
                    }
                });
                if ui
                    .add(
                        egui::TextEdit::singleline(&mut self.path_text)
                            .desired_width(f32::INFINITY),
                    )
                    .changed()
                {
                    self.native_path = None;
                    self.error = None;
                }
                ui.small(format!(
                    "拡張子は .{}。許容誤差 0 で簡略化なし。",
                    self.extension()
                ));
                let valid_options = self.options().is_some();
                if !valid_options {
                    ui.label("セルサイズは 0 より大きく、許容誤差は 0 以上にしてください。");
                }
                if let Some(error) = &self.error {
                    ui.colored_label(ui.visuals().error_fg_color, error);
                }
                ui.horizontal(|ui| {
                    if ui.button("キャンセル").clicked() {
                        action = Some(ExportDialogAction::Cancel);
                    }
                    if ui
                        .add_enabled(
                            valid_options && self.destination().is_some(),
                            egui::Button::new("書き出す"),
                        )
                        .clicked()
                    {
                        action = Some(ExportDialogAction::Export);
                    }
                });
            });
            if choosing_path {
                ui.label("保存先を選択中…");
            }
            action
        });
        if modal.inner.is_none() && !choosing_path && modal.should_close() {
            if self.overwrite_path.take().is_some() {
                return None;
            }
            return Some(ExportDialogAction::Cancel);
        }
        modal.inner
    }
}
