use std::io::{Seek, Write};

use crate::scene::Scene;

pub const DEFAULT_CELL_SIZE_MM: f32 = 0.5;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportFormat {
    Obj,
    #[default]
    Stl,
}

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

pub struct MeshExportSummary {
    pub vertices: usize,
    pub faces: usize,
}

pub async fn export_to_writer<W: Write + Seek + ?Sized>(
    scene: &Scene,
    options: ExportOptions,
    writer: &mut W,
    progress: &mut dyn FnMut(f32),
) -> Result<MeshExportSummary, String> {
    let ExportOptions {
        format,
        cell_size_mm,
        simplify_mm,
    } = options;
    let (vertices, faces) = match format {
        ExportFormat::Stl => {
            crate::mesh_gpu::export_stl(scene, cell_size_mm, simplify_mm, writer, progress).await
        }
        ExportFormat::Obj => {
            crate::mesh_gpu::export_obj(scene, cell_size_mm, simplify_mm, writer, progress).await
        }
    }?;
    Ok(MeshExportSummary { vertices, faces })
}
