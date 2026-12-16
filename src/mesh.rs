use std::{
    collections::VecDeque,
    io::{Seek, Write},
};

#[cfg(not(target_arch = "wasm32"))]
use crate::scene::Scene;

pub const DEFAULT_CELL_SIZE_MM: f32 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportFormat {
    #[cfg(not(target_arch = "wasm32"))]
    Obj,
    #[default]
    Stl,
}

#[cfg(not(target_arch = "wasm32"))]
impl ExportFormat {
    pub fn extension(self) -> &'static str {
        match self {
            Self::Obj => "obj",
            Self::Stl => "stl",
        }
    }

    pub fn label(self) -> &'static str {
        match self {
            Self::Obj => "OBJ",
            Self::Stl => "STL (binary)",
        }
    }
}

#[derive(Clone, Copy)]
pub(crate) struct ExportOptions {
    pub format: ExportFormat,
    pub cell_size_mm: f32,
    pub simplify_mm: f32,
}

impl Default for ExportOptions {
    fn default() -> Self {
        Self {
            format: ExportFormat::default(),
            cell_size_mm: DEFAULT_CELL_SIZE_MM,
            simplify_mm: DEFAULT_CELL_SIZE_MM * 0.05,
        }
    }
}

impl ExportOptions {
    pub(crate) fn validate(self) -> Result<(), String> {
        if !self.simplify_mm.is_finite() || self.simplify_mm < 0.0 {
            return Err("simplification tolerance must be finite and nonnegative".into());
        }
        if !self.cell_size_mm.is_finite() || self.cell_size_mm <= 0.0 {
            return Err("セルサイズは正の有限値（mm）で指定してください".into());
        }
        Ok(())
    }
}

pub(crate) enum ExportSource<'a> {
    #[cfg(not(target_arch = "wasm32"))]
    Evaluated(&'a Scene),
    Rhai(&'a str),
}

pub(crate) enum ExportEvent {
    Progress(f32),
    ScriptOutput(VecDeque<String>),
}

pub(crate) struct ExportJob<'a> {
    pub source: ExportSource<'a>,
    pub options: ExportOptions,
}

// The browser adapter returns the encoded file and does not display counts.
#[cfg_attr(target_arch = "wasm32", allow(dead_code))]
pub struct MeshExportSummary {
    pub vertices: usize,
    pub faces: usize,
}

impl ExportJob<'_> {
    pub(crate) async fn write_to<W: Write + Seek + ?Sized>(
        self,
        writer: &mut W,
        on_event: &mut dyn FnMut(ExportEvent),
    ) -> Result<MeshExportSummary, String> {
        self.options.validate()?;
        let evaluated;
        let scene = match self.source {
            #[cfg(not(target_arch = "wasm32"))]
            ExportSource::Evaluated(scene) => scene,
            ExportSource::Rhai(source) => {
                let (result, output) = crate::rhai_scene::compile_with_output(source);
                if !output.is_empty() {
                    on_event(ExportEvent::ScriptOutput(output));
                }
                evaluated = result?;
                &evaluated
            }
        };
        let ExportOptions {
            format,
            cell_size_mm,
            simplify_mm,
        } = self.options;
        let progress = &mut |value| on_event(ExportEvent::Progress(value));
        let (vertices, faces) = match format {
            ExportFormat::Stl => {
                crate::mesh_gpu::export_stl(scene, cell_size_mm, simplify_mm, writer, progress)
                    .await
            }
            #[cfg(not(target_arch = "wasm32"))]
            ExportFormat::Obj => {
                crate::mesh_gpu::export_obj(scene, cell_size_mm, simplify_mm, writer, progress)
                    .await
            }
        }?;
        Ok(MeshExportSummary { vertices, faces })
    }
}
