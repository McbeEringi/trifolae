//! GPU-backed SDF sampling used by mesh export.

mod evaluator;
mod export;
mod qef;
mod simplify;
mod tile;

use evaluator::GpuSdfEvaluator;
#[cfg(not(target_arch = "wasm32"))]
pub(crate) use export::export_obj;
pub(crate) use export::export_stl;

const TILE_CELLS: usize = 32;

#[derive(Clone, Copy)]
struct GridRegion {
    min: [usize; 3],
    max: [usize; 3],
}

#[derive(Clone, Copy)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
}

struct RootSegment {
    cell: usize,
    edge: u8,
    lo: [f32; 3],
    hi: [f32; 3],
    d_lo: f32,
}

struct MeshTile {
    vertices: Vec<Vertex>,
    faces: Vec<[u32; 3]>,
}

fn checked_product(values: [usize; 3], label: &str) -> Result<usize, String> {
    values[0]
        .checked_mul(values[1])
        .and_then(|value| value.checked_mul(values[2]))
        .ok_or_else(|| format!("{label}数が大きすぎます"))
}

fn length(a: [f32; 3]) -> f32 {
    dot(a, a).sqrt()
}

fn dot(a: [f32; 3], b: [f32; 3]) -> f32 {
    a[0] * b[0] + a[1] * b[1] + a[2] * b[2]
}

fn normalize(a: [f32; 3]) -> [f32; 3] {
    let norm = length(a).max(1.0e-20);
    [a[0] / norm, a[1] / norm, a[2] / norm]
}

fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}

fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
