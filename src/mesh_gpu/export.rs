use std::io::{Seek, SeekFrom, Write};
#[cfg(not(target_arch = "wasm32"))]
use std::sync::{
    Arc,
    atomic::{AtomicBool, AtomicUsize, Ordering},
};

use crate::scene::Scene;

use super::{
    GpuSdfEvaluator, GridRegion, MeshTile, TILE_CELLS, cross, length, normalize, sub,
    tile::build_tile,
};

#[cfg(not(target_arch = "wasm32"))]
const MAX_GPU_EVALUATORS: usize = 8;

pub(crate) async fn export_stl<W: Write + Seek + ?Sized>(
    scene: &Scene,
    cell_size_mm: f32,
    simplify_mm: f32,
    writer: &mut W,
    progress: &mut dyn FnMut(f32),
) -> Result<(usize, usize), String> {
    let mut header = [0_u8; 80];
    let description = b"Trifolae binary STL";
    header[..description.len()].copy_from_slice(description);
    writer.write_all(&header).map_err(io_error)?;
    writer.write_all(&0_u32.to_le_bytes()).map_err(io_error)?;
    let mut vertices = 0usize;
    let mut faces = 0usize;
    generate_mesh(scene, cell_size_mm, simplify_mm, progress, &mut |tile| {
        vertices += tile.vertices.len();
        for face in &tile.faces {
            let triangle = face.map(|index| tile.vertices[index as usize].position);
            write_stl_triangle(writer, triangle)?;
            faces += 1;
        }
        Ok(())
    })
    .await?;
    if faces == 0 {
        return Err("等値面が見つかりませんでした".into());
    }
    let count = u32::try_from(faces)
        .map_err(|_| "STLの三角形数がbinary STLの上限を超えています".to_owned())?;
    writer.seek(SeekFrom::Start(80)).map_err(io_error)?;
    writer.write_all(&count.to_le_bytes()).map_err(io_error)?;
    writer.seek(SeekFrom::End(0)).map_err(io_error)?;
    writer.flush().map_err(io_error)?;
    Ok((vertices, faces))
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) async fn export_obj<W: Write + ?Sized>(
    scene: &Scene,
    cell_size_mm: f32,
    simplify_mm: f32,
    writer: &mut W,
    progress: &mut dyn FnMut(f32),
) -> Result<(usize, usize), String> {
    writeln!(writer, "# dual contouring mesh").map_err(io_error)?;
    let mut vertices = 0usize;
    let mut faces = 0usize;
    generate_mesh(scene, cell_size_mm, simplify_mm, progress, &mut |tile| {
        for vertex in &tile.vertices {
            writeln!(
                writer,
                "v {:.8} {:.8} {:.8}",
                vertex.position[0], vertex.position[1], vertex.position[2]
            )
            .map_err(io_error)?;
        }
        for vertex in &tile.vertices {
            writeln!(
                writer,
                "vn {:.8} {:.8} {:.8}",
                vertex.normal[0], vertex.normal[1], vertex.normal[2]
            )
            .map_err(io_error)?;
        }
        for face in &tile.faces {
            writeln!(
                writer,
                "f {0}//{0} {1}//{1} {2}//{2}",
                face[0] as usize + vertices + 1,
                face[1] as usize + vertices + 1,
                face[2] as usize + vertices + 1,
            )
            .map_err(io_error)?;
        }
        vertices += tile.vertices.len();
        faces += tile.faces.len();
        Ok(())
    })
    .await?;
    if faces == 0 {
        return Err("等値面が見つかりませんでした".into());
    }
    writer.flush().map_err(io_error)?;
    Ok((vertices, faces))
}

async fn generate_mesh(
    scene: &Scene,
    cell_size_mm: f32,
    simplify_mm: f32,
    progress: &mut dyn FnMut(f32),
    emit: &mut dyn FnMut(&MeshTile) -> Result<(), String>,
) -> Result<(), String> {
    progress(0.0);
    if !simplify_mm.is_finite() || simplify_mm < 0.0 {
        return Err("simplification tolerance must be finite and nonnegative".into());
    }
    if !cell_size_mm.is_finite() || cell_size_mm <= 0.0 {
        return Err("セルサイズは正の有限値（mm）で指定してください".into());
    }
    let (mut minimum, mut maximum) = scene.bounds();
    let padding = cell_size_mm * 2.0;
    for axis in 0..3 {
        minimum[axis] -= padding;
        maximum[axis] += padding;
    }
    let mut steps = [0_usize; 3];
    for axis in 0..3 {
        let count = ((maximum[axis] - minimum[axis]) / cell_size_mm)
            .ceil()
            .max(1.0);
        if !count.is_finite() || count >= usize::MAX as f32 {
            return Err("指定したセルサイズでは格子の寸法が大きすぎます".into());
        }
        steps[axis] = count as usize;
    }
    let spacing =
        std::array::from_fn::<_, 3, _>(|axis| (maximum[axis] - minimum[axis]) / steps[axis] as f32);
    let lipschitz = scene.distance_lipschitz_bound() * 1.001 + 1.0e-4;
    let scene_functions = scene.wgsl();
    let mut sdf = GpuSdfEvaluator::new(&scene_functions).await?;
    let regions = classify_regions(
        &mut sdf,
        minimum,
        spacing,
        steps,
        lipschitz,
        simplify_mm > 0.0,
    )
    .await?;
    if regions.is_empty() {
        return Err("等値面が見つかりませんでした".into());
    }
    progress(0.05);
    let grid = TileGrid {
        origin: minimum,
        spacing,
        steps,
        simplify_mm,
    };
    build_tiles(sdf, grid, regions, progress, emit).await?;
    progress(0.99);
    Ok(())
}

#[derive(Clone, Copy)]
struct TileGrid {
    origin: [f32; 3],
    spacing: [f32; 3],
    steps: [usize; 3],
    simplify_mm: f32,
}

#[cfg(target_arch = "wasm32")]
async fn build_tiles(
    mut sdf: GpuSdfEvaluator,
    grid: TileGrid,
    regions: Vec<GridRegion>,
    progress: &mut dyn FnMut(f32),
    emit: &mut dyn FnMut(&MeshTile) -> Result<(), String>,
) -> Result<(), String> {
    let region_count = regions.len();
    for (index, region) in regions.into_iter().enumerate() {
        let tile = build_tile(
            &mut sdf,
            grid.origin,
            grid.spacing,
            grid.steps,
            region,
            grid.simplify_mm,
        )
        .await?;
        if !tile.faces.is_empty() {
            emit(&tile)?;
        }
        progress(0.05 + 0.94 * (index + 1) as f32 / region_count as f32);
    }
    Ok(())
}

#[cfg(not(target_arch = "wasm32"))]
async fn build_tiles(
    sdf: GpuSdfEvaluator,
    grid: TileGrid,
    regions: Vec<GridRegion>,
    progress: &mut dyn FnMut(f32),
    emit: &mut dyn FnMut(&MeshTile) -> Result<(), String>,
) -> Result<(), String> {
    let worker_count = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(MAX_GPU_EVALUATORS)
        .min(regions.len());
    let mut evaluators = Vec::with_capacity(worker_count);
    evaluators.push(sdf);
    while evaluators.len() < worker_count {
        evaluators.push(evaluators[0].new_slot());
    }
    struct TileJobs {
        regions: Vec<GridRegion>,
        next_region: AtomicUsize,
        cancelled: AtomicBool,
    }
    let region_count = regions.len();
    let jobs = Arc::new(TileJobs {
        regions,
        next_region: AtomicUsize::new(0),
        cancelled: AtomicBool::new(false),
    });
    let (sender, receiver) = async_channel::bounded(worker_count * 2);
    let mut handles = Vec::with_capacity(worker_count);
    let mut first_error = None;
    for mut evaluator in evaluators {
        let worker_sender = sender.clone();
        let worker_jobs = jobs.clone();
        let worker = std::thread::Builder::new()
            .name("mesh-tile".into())
            .spawn(move || {
                while !worker_jobs.cancelled.load(Ordering::Relaxed) && !worker_sender.is_closed() {
                    let index = worker_jobs.next_region.fetch_add(1, Ordering::Relaxed);
                    let Some(&region) = worker_jobs.regions.get(index) else {
                        break;
                    };
                    let result = pollster::block_on(build_tile(
                        &mut evaluator,
                        grid.origin,
                        grid.spacing,
                        grid.steps,
                        region,
                        grid.simplify_mm,
                    ));
                    if result.is_err() {
                        worker_jobs.cancelled.store(true, Ordering::Relaxed);
                    }
                    if worker_sender.send_blocking(result).is_err() {
                        break;
                    }
                }
            });
        match worker {
            Ok(worker) => handles.push(worker),
            Err(error) => {
                jobs.cancelled.store(true, Ordering::Relaxed);
                first_error = Some(format!("メッシュ生成ワーカーを起動できません: {error}"));
                break;
            }
        }
    }
    drop(sender);
    let mut completed = 0usize;
    while let Ok(result) = receiver.recv().await {
        match result {
            Ok(tile) if first_error.is_none() => {
                if !tile.faces.is_empty()
                    && let Err(error) = emit(&tile)
                {
                    first_error = Some(error);
                    jobs.cancelled.store(true, Ordering::Relaxed);
                }
            }
            Ok(_) => {}
            Err(error) if first_error.is_none() => first_error = Some(error),
            Err(_) => {}
        }
        completed += 1;
        progress(0.05 + 0.94 * completed as f32 / region_count as f32);
    }
    for handle in handles {
        if handle.join().is_err() && first_error.is_none() {
            first_error = Some("GPUメッシュ生成ワーカーが異常終了しました".into());
        }
    }
    if let Some(error) = first_error {
        return Err(error);
    }
    Ok(())
}

async fn classify_regions(
    sdf: &mut GpuSdfEvaluator,
    origin: [f32; 3],
    spacing: [f32; 3],
    steps: [usize; 3],
    lipschitz: f32,
    keep_short_axes: bool,
) -> Result<Vec<GridRegion>, String> {
    let mut pending = vec![GridRegion {
        min: [0; 3],
        max: steps,
    }];
    let mut active = Vec::new();
    while !pending.is_empty() {
        let centers = pending
            .iter()
            .map(|region| {
                std::array::from_fn(|axis| {
                    origin[axis]
                        + (region.min[axis] + region.max[axis]) as f32 * 0.5 * spacing[axis]
                })
            })
            .collect::<Vec<_>>();
        let values = sdf.evaluate(&centers, false).await?;
        let mut next = Vec::new();
        for (region, value) in pending.into_iter().zip(values) {
            let half_extent = std::array::from_fn::<_, 3, _>(|axis| {
                (region.max[axis] - region.min[axis]) as f32 * spacing[axis] * 0.5
            });
            let radius = length(half_extent);
            if value[0].abs() > lipschitz * radius + 1.0e-4 {
                continue;
            }
            if (0..3).all(|axis| region.max[axis] - region.min[axis] <= TILE_CELLS) {
                active.push(region);
                continue;
            }
            // For simplification, do not slice an already short axis into
            // slabs whose entire interior would lie in the fixed seam band.
            let split_limit = if keep_short_axes { TILE_CELLS } else { 1 };
            let split_axes = (0..3)
                .filter(|&axis| region.max[axis] - region.min[axis] > split_limit)
                .collect::<Vec<_>>();
            for mask in 0..(1 << split_axes.len()) {
                let mut child = region;
                for (bit, &axis) in split_axes.iter().enumerate() {
                    let midpoint = region.min[axis] + (region.max[axis] - region.min[axis]) / 2;
                    if mask & (1 << bit) == 0 {
                        child.max[axis] = midpoint;
                    } else {
                        child.min[axis] = midpoint;
                    }
                }
                next.push(child);
            }
        }
        pending = next;
    }
    Ok(active)
}

fn write_stl_triangle<W: Write + ?Sized>(
    writer: &mut W,
    triangle: [[f32; 3]; 3],
) -> Result<(), String> {
    let normal = normalize(cross(
        sub(triangle[1], triangle[0]),
        sub(triangle[2], triangle[0]),
    ));
    for value in normal.into_iter().chain(triangle.into_iter().flatten()) {
        writer.write_all(&value.to_le_bytes()).map_err(io_error)?;
    }
    writer.write_all(&0_u16.to_le_bytes()).map_err(io_error)
}

fn io_error(error: std::io::Error) -> String {
    error.to_string()
}
