use std::collections::HashMap;
use std::io::{Seek, SeekFrom, Write};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::thread;
use std::time::Duration;

use crate::scene::Scene;

pub const DEFAULT_CELL_SIZE_MM: f32 = 0.3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportFormat {
    Obj,
    #[default]
    Stl,
}
const PARALLEL_THRESHOLD: usize = 16_384;
const STL_TILE_CELLS: usize = 32;
const OBJ_ACTIVE_LEAF_CELLS: usize = 8;

#[derive(Clone, Copy)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
}

pub struct MeshExportSummary {
    pub vertices: usize,
    pub faces: usize,
}

pub fn export_stl_to_writer<W: Write + Seek>(
    scene: &Scene,
    cell_size_mm: f32,
    writer: &mut W,
    progress: &mut dyn FnMut(f32),
) -> Result<MeshExportSummary, String> {
    stream_stl(scene, cell_size_mm, writer, progress)
}

pub fn export_obj_to_writer<W: Write>(
    scene: &Scene,
    cell_size_mm: f32,
    writer: &mut W,
    progress: &mut dyn FnMut(f32),
) -> Result<MeshExportSummary, String> {
    progress(0.0);
    let mut emit = |element: MeshElement<'_>| match element {
        MeshElement::Vertices(vertices) => {
            writeln!(writer, "# dual contouring mesh").map_err(io_error)?;
            for vertex in vertices {
                writeln!(
                    writer,
                    "v {:.8} {:.8} {:.8}",
                    vertex.position[0], vertex.position[1], vertex.position[2]
                )
                .map_err(io_error)?;
            }
            for vertex in vertices {
                writeln!(
                    writer,
                    "vn {:.8} {:.8} {:.8}",
                    vertex.normal[0], vertex.normal[1], vertex.normal[2]
                )
                .map_err(io_error)?;
            }
            Ok(())
        }
        MeshElement::Face(face) => {
            writeln!(
                writer,
                "f {0}//{0} {1}//{1} {2}//{2}",
                face[0] + 1,
                face[1] + 1,
                face[2] + 1
            )
            .map_err(io_error)?;
            Ok(())
        }
    };
    let (vertices, faces) = dual_contour_with_sink(
        scene,
        cell_size_mm,
        &mut |value| progress(value * 0.98),
        &mut emit,
    )?;
    progress(0.99);
    Ok(MeshExportSummary {
        vertices: vertices.len(),
        faces,
    })
}

enum MeshElement<'a> {
    Vertices(&'a [Vertex]),
    Face([u32; 3]),
}

#[derive(Clone, Copy)]
struct GridRegion {
    min: [usize; 3],
    max: [usize; 3],
}

struct TileStl {
    bytes: Vec<u8>,
    vertices: usize,
    faces: usize,
}

fn stream_stl<W: Write + Seek>(
    scene: &Scene,
    cell_size_mm: f32,
    writer: &mut W,
    progress: &mut dyn FnMut(f32),
) -> Result<MeshExportSummary, String> {
    progress(0.0);
    if !cell_size_mm.is_finite() || cell_size_mm <= 0.0 {
        return Err("セルサイズは正の有限値（mm）で指定してください".into());
    }
    let (mut min, mut max) = scene.bounds();
    let padding = cell_size_mm * 2.0;
    for axis in 0..3 {
        min[axis] -= padding;
        max[axis] += padding;
    }
    let mut steps = [0usize; 3];
    for axis in 0..3 {
        let count = ((max[axis] - min[axis]) / cell_size_mm).ceil().max(1.0);
        if !count.is_finite() || count >= usize::MAX as f32 {
            return Err("指定したセルサイズでは格子の寸法が大きすぎます".into());
        }
        steps[axis] = count as usize;
    }
    let spacing =
        std::array::from_fn::<_, 3, _>(|axis| (max[axis] - min[axis]) / steps[axis] as f32);
    let lipschitz = scene.distance_lipschitz_bound() * 1.001 + 1.0e-4;
    let mut active_regions = Vec::new();
    if lipschitz.is_finite() && lipschitz > 0.0 {
        classify_grid_region(
            scene,
            min,
            spacing,
            lipschitz,
            STL_TILE_CELLS,
            GridRegion {
                min: [0; 3],
                max: steps,
            },
            &mut active_regions,
        );
    } else {
        active_regions.push(GridRegion {
            min: [0; 3],
            max: steps,
        });
    }
    if active_regions.is_empty() {
        return Err("等値面が見つかりませんでした".into());
    }

    let mut header = [0_u8; 80];
    let description = b"Trifolae binary STL";
    header[..description.len()].copy_from_slice(description);
    writer.write_all(&header).map_err(io_error)?;
    writer.write_all(&0_u32.to_le_bytes()).map_err(io_error)?;

    let worker_count = thread::available_parallelism()
        .map_or(1, usize::from)
        .min(active_regions.len().max(1));
    let (sender, receiver) = std::sync::mpsc::sync_channel::<Result<TileStl, String>>(worker_count);
    let mut total_vertices = 0usize;
    let mut total_faces = 0usize;
    let mut first_error = None;
    let tile_count = active_regions.len();
    thread::scope(|scope| {
        for worker in 0..worker_count {
            let sender = sender.clone();
            let regions = &active_regions;
            scope.spawn(move || {
                for tile_index in (worker..regions.len()).step_by(worker_count) {
                    let result = build_stl_tile(scene, min, spacing, steps, regions[tile_index]);
                    if sender.send(result).is_err() {
                        break;
                    }
                }
            });
        }
        drop(sender);
        for completed in 0..tile_count {
            match receiver.recv() {
                Ok(Ok(tile)) => {
                    total_vertices = total_vertices.saturating_add(tile.vertices);
                    total_faces = total_faces.saturating_add(tile.faces);
                    if first_error.is_none() {
                        if let Err(error) = writer.write_all(&tile.bytes) {
                            first_error = Some(error.to_string());
                        }
                    }
                }
                Ok(Err(error)) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                }
                Err(error) => {
                    if first_error.is_none() {
                        first_error =
                            Some(format!("メッシュ生成ワーカーを受信できません: {error}"));
                    }
                    break;
                }
            }
            progress(0.05 + 0.9 * (completed + 1) as f32 / tile_count as f32);
        }
    });
    if let Some(error) = first_error {
        return Err(error);
    }
    if total_vertices == 0 || total_faces == 0 {
        return Err("等値面が見つかりませんでした".into());
    }
    let triangle_count = u32::try_from(total_faces)
        .map_err(|_| "STLの三角形数がbinary STLの上限を超えています".to_owned())?;
    writer.seek(SeekFrom::Start(80)).map_err(io_error)?;
    writer
        .write_all(&triangle_count.to_le_bytes())
        .map_err(io_error)?;
    writer.seek(SeekFrom::End(0)).map_err(io_error)?;
    writer.flush().map_err(io_error)?;
    progress(0.99);
    Ok(MeshExportSummary {
        vertices: total_vertices,
        faces: total_faces,
    })
}

fn build_stl_tile(
    scene: &Scene,
    origin: [f32; 3],
    spacing: [f32; 3],
    steps: [usize; 3],
    region: GridRegion,
) -> Result<TileStl, String> {
    let cell_min = region.min;
    let cell_max = std::array::from_fn::<_, 3, _>(|axis| (region.max[axis] + 1).min(steps[axis]));
    let cell_dims = std::array::from_fn::<_, 3, _>(|axis| cell_max[axis] - cell_min[axis]);
    let node_dims = cell_dims.map(|size| size + 1);
    let node_count = node_dims[0]
        .checked_mul(node_dims[1])
        .and_then(|count| count.checked_mul(node_dims[2]))
        .ok_or_else(|| "STLタイルの格子が大きすぎます".to_owned())?;
    let cell_count = cell_dims[0]
        .checked_mul(cell_dims[1])
        .and_then(|count| count.checked_mul(cell_dims[2]))
        .ok_or_else(|| "STLタイルのセル数が大きすぎます".to_owned())?;
    let node_index = |x: usize, y: usize, z: usize| (x * node_dims[1] + y) * node_dims[2] + z;
    let cell_index = |x: usize, y: usize, z: usize| (x * cell_dims[1] + y) * cell_dims[2] + z;
    let position = |x: usize, y: usize, z: usize| {
        [
            origin[0] + x as f32 * spacing[0],
            origin[1] + y as f32 * spacing[1],
            origin[2] + z as f32 * spacing[2],
        ]
    };

    let mut field = Vec::new();
    field
        .try_reserve_exact(node_count)
        .map_err(|error| format!("STLタイルの格子を確保できません: {error}"))?;
    for x in 0..node_dims[0] {
        for y in 0..node_dims[1] {
            for z in 0..node_dims[2] {
                field.push(scene.distance(position(
                    cell_min[0] + x,
                    cell_min[1] + y,
                    cell_min[2] + z,
                )));
            }
        }
    }

    let corner_offsets = [
        [0, 0, 0],
        [1, 0, 0],
        [0, 1, 0],
        [1, 1, 0],
        [0, 0, 1],
        [1, 0, 1],
        [0, 1, 1],
        [1, 1, 1],
    ];
    let edge_corners = [
        [0, 1],
        [2, 3],
        [4, 5],
        [6, 7],
        [0, 2],
        [1, 3],
        [4, 6],
        [5, 7],
        [0, 4],
        [1, 5],
        [2, 6],
        [3, 7],
    ];
    let mut cell_vertices = vec![None::<[f32; 3]>; cell_count];
    let mut core_vertices = 0usize;
    for x in 0..cell_dims[0] {
        for y in 0..cell_dims[1] {
            for z in 0..cell_dims[2] {
                let mut values = [0.0; 8];
                let mut points = [[0.0; 3]; 8];
                for corner in 0..8 {
                    let q = [
                        x + corner_offsets[corner][0],
                        y + corner_offsets[corner][1],
                        z + corner_offsets[corner][2],
                    ];
                    points[corner] =
                        position(cell_min[0] + q[0], cell_min[1] + q[1], cell_min[2] + q[2]);
                    values[corner] = field[node_index(q[0], q[1], q[2])];
                }
                let mut intersections = Vec::new();
                for [a, b] in edge_corners {
                    if (values[a] <= 0.0) == (values[b] <= 0.0) {
                        continue;
                    }
                    let point = refine_edge_root(scene, points[a], points[b], values[a]);
                    intersections.push((point, scene.gradient(point)));
                }
                if intersections.is_empty() {
                    continue;
                }
                let global = [cell_min[0] + x, cell_min[1] + y, cell_min[2] + z];
                let center = std::array::from_fn::<_, 3, _>(|axis| {
                    origin[axis] + (global[axis] as f32 + 0.5) * spacing[axis]
                });
                let mut vertex = solve_qef(&intersections, center);
                let lower = position(global[0], global[1], global[2]);
                let upper = [
                    lower[0] + spacing[0],
                    lower[1] + spacing[1],
                    lower[2] + spacing[2],
                ];
                for axis in 0..3 {
                    vertex[axis] = vertex[axis].clamp(lower[axis], upper[axis]);
                }
                project_to_surface(
                    scene,
                    &mut vertex,
                    lower,
                    upper,
                    spacing.into_iter().fold(f32::INFINITY, f32::min),
                );
                let local_index = cell_index(x, y, z);
                cell_vertices[local_index] = Some(vertex);
                if x < region.max[0] - cell_min[0]
                    && y < region.max[1] - cell_min[1]
                    && z < region.max[2] - cell_min[2]
                {
                    core_vertices += 1;
                }
            }
        }
    }

    let mut output = TileStl {
        bytes: Vec::new(),
        vertices: core_vertices,
        faces: 0,
    };
    // Each core cell owns the three positive-facing primal edges. The +1 cell halo
    // supplies the neighboring dual-contouring vertices for those edges.
    for x in 0..(region.max[0] - region.min[0]) {
        for y in 0..(region.max[1] - region.min[1]) {
            for z in 0..(region.max[2] - region.min[2]) {
                let core = [x, y, z];
                for axis in 0..3 {
                    let u = (axis + 1) % 3;
                    let v = (axis + 2) % 3;
                    let mut node = core;
                    node[u] += 1;
                    node[v] += 1;
                    let global_node = [
                        cell_min[0] + node[0],
                        cell_min[1] + node[1],
                        cell_min[2] + node[2],
                    ];
                    if global_node[u] >= steps[u] || global_node[v] >= steps[v] {
                        continue;
                    }
                    let mut next = node;
                    next[axis] += 1;
                    let d0 = field[node_index(node[0], node[1], node[2])];
                    let d1 = field[node_index(next[0], next[1], next[2])];
                    if (d0 <= 0.0) == (d1 <= 0.0) {
                        continue;
                    }
                    let offsets = [(-1, -1), (0, -1), (0, 0), (-1, 0)];
                    let mut quad = [[0.0; 3]; 4];
                    let mut valid = true;
                    for (i, (du, dv)) in offsets.into_iter().enumerate() {
                        let mut adjacent = node;
                        adjacent[u] = (node[u] as isize + du) as usize;
                        adjacent[v] = (node[v] as isize + dv) as usize;
                        if adjacent
                            .iter()
                            .zip(cell_dims)
                            .any(|(&coordinate, dimension)| coordinate >= dimension)
                        {
                            valid = false;
                            break;
                        }
                        let Some(vertex) =
                            cell_vertices[cell_index(adjacent[0], adjacent[1], adjacent[2])]
                        else {
                            valid = false;
                            break;
                        };
                        quad[i] = vertex;
                    }
                    if !valid {
                        continue;
                    }
                    if d0 > 0.0 {
                        quad.swap(1, 3);
                    }
                    let area_02 = triangle_area2_positions(quad[0], quad[1], quad[2])
                        .min(triangle_area2_positions(quad[0], quad[2], quad[3]));
                    let area_13 = triangle_area2_positions(quad[0], quad[1], quad[3])
                        .min(triangle_area2_positions(quad[1], quad[2], quad[3]));
                    let triangles = if area_13 > area_02 {
                        [[quad[0], quad[1], quad[3]], [quad[1], quad[2], quad[3]]]
                    } else {
                        [[quad[0], quad[1], quad[2]], [quad[0], quad[2], quad[3]]]
                    };
                    for triangle in triangles {
                        write_stl_triangle(&mut output.bytes, triangle).map_err(io_error)?;
                        output.faces += 1;
                    }
                }
            }
        }
    }
    Ok(output)
}

fn parallel_chunks_mut<T, F, P>(values: &mut [T], work: F, mut report: P) -> Result<(), String>
where
    T: Send,
    F: Fn(usize, &mut [T], &AtomicUsize) + Sync,
    P: FnMut(usize),
{
    let total = values.len();
    let worker_count = if total < PARALLEL_THRESHOLD {
        1
    } else {
        thread::available_parallelism()
            .map_or(1, usize::from)
            .min(total.max(1))
    };
    if worker_count == 1 {
        work(0, values, &AtomicUsize::new(0));
        report(total);
        return Ok(());
    }
    let chunk_size = total.div_ceil(worker_count);
    let completed = AtomicUsize::new(0);
    thread::scope(|scope| {
        let mut handles = Vec::new();
        for (chunk_index, chunk) in values.chunks_mut(chunk_size).enumerate() {
            let work = &work;
            let completed = &completed;
            let start = chunk_index * chunk_size;
            handles.push(scope.spawn(move || work(start, chunk, completed)));
        }
        report(0);
        let mut last_reported = 0;
        while completed.load(Ordering::Relaxed) < total {
            let done = completed.load(Ordering::Relaxed).min(total);
            if done > last_reported {
                report(done);
                last_reported = done;
            }
            thread::sleep(Duration::from_millis(12));
        }
        for handle in handles {
            handle
                .join()
                .map_err(|_| "メッシュ生成ワーカーが異常終了しました".to_owned())?;
        }
        report(total);
        Ok(())
    })
}

fn parallel_map_ranges<R, F, P>(count: usize, work: F, mut report: P) -> Result<Vec<R>, String>
where
    R: Send,
    F: Fn(usize, usize, &AtomicUsize) -> Vec<R> + Sync,
    P: FnMut(usize),
{
    let worker_count = if count < PARALLEL_THRESHOLD {
        1
    } else {
        thread::available_parallelism()
            .map_or(1, usize::from)
            .min(count.max(1))
    };
    if worker_count == 1 {
        let result = work(0, count, &AtomicUsize::new(0));
        report(count);
        return Ok(result);
    }
    let chunk_size = count.div_ceil(worker_count);
    let completed = AtomicUsize::new(0);
    thread::scope(|scope| {
        let mut handles = Vec::new();
        for start in (0..count).step_by(chunk_size) {
            let end = (start + chunk_size).min(count);
            let work = &work;
            let completed = &completed;
            handles.push(scope.spawn(move || work(start, end, completed)));
        }
        report(0);
        let mut last_reported = 0;
        while completed.load(Ordering::Relaxed) < count {
            let done = completed.load(Ordering::Relaxed).min(count);
            if done > last_reported {
                report(done);
                last_reported = done;
            }
            thread::sleep(Duration::from_millis(12));
        }
        let mut results = Vec::new();
        for handle in handles {
            results.extend(
                handle
                    .join()
                    .map_err(|_| "メッシュ生成ワーカーが異常終了しました".to_owned())?,
            );
        }
        report(count);
        Ok(results)
    })
}

fn append_faces_for_node(
    linear: usize,
    dims: [usize; 3],
    steps: [usize; 3],
    node_distances: &HashMap<usize, f32>,
    cell_vertex_indices: &[(usize, u32)],
    vertices: &[Vertex],
    faces: &mut Vec<[u32; 3]>,
) {
    let node = [
        linear / (dims[1] * dims[2]),
        (linear / dims[2]) % dims[1],
        linear % dims[2],
    ];
    for axis in 0..3 {
        let u = (axis + 1) % 3;
        let v = (axis + 2) % 3;
        if node[axis] >= steps[axis]
            || node[u] == 0
            || node[u] >= steps[u]
            || node[v] == 0
            || node[v] >= steps[v]
        {
            continue;
        }
        let mut next = node;
        next[axis] += 1;
        let d0 = node_distances[&linear];
        let next_linear = (next[0] * dims[1] + next[1]) * dims[2] + next[2];
        let Some(&d1) = node_distances.get(&next_linear) else {
            continue;
        };
        if (d0 <= 0.0) == (d1 <= 0.0) {
            continue;
        }
        let b = node[u];
        let c = node[v];
        let offsets = [(-1, -1), (0, -1), (0, 0), (-1, 0)];
        let mut quad = [0u32; 4];
        let mut valid = true;
        for (i, (du, dv)) in offsets.into_iter().enumerate() {
            let mut cell = node;
            cell[u] = (b as isize + du) as usize;
            cell[v] = (c as isize + dv) as usize;
            let key = (cell[0] * steps[1] + cell[1]) * steps[2] + cell[2];
            if let Ok(index) = cell_vertex_indices.binary_search_by_key(&key, |item| item.0) {
                quad[i] = cell_vertex_indices[index].1;
            } else {
                valid = false;
                break;
            }
        }
        if !valid {
            continue;
        }
        if d0 > 0.0 {
            quad.swap(1, 3);
        }
        let split_02 = triangle_area2(quad[0], quad[1], quad[2], vertices)
            .min(triangle_area2(quad[0], quad[2], quad[3], vertices));
        let split_13 = triangle_area2(quad[0], quad[1], quad[3], vertices)
            .min(triangle_area2(quad[1], quad[2], quad[3], vertices));
        if split_13 > split_02 {
            faces.push([quad[0], quad[1], quad[3]]);
            faces.push([quad[1], quad[2], quad[3]]);
        } else {
            faces.push([quad[0], quad[1], quad[2]]);
            faces.push([quad[0], quad[2], quad[3]]);
        }
    }
}

fn emit_faces_parallel(
    nodes: &[usize],
    dims: [usize; 3],
    steps: [usize; 3],
    node_distances: &HashMap<usize, f32>,
    cell_vertex_indices: &[(usize, u32)],
    vertices: &[Vertex],
    progress: &mut dyn FnMut(f32),
    emit: &mut dyn FnMut([u32; 3]) -> Result<(), String>,
) -> Result<usize, String> {
    let total = nodes.len();
    let worker_count = if total < PARALLEL_THRESHOLD {
        1
    } else {
        thread::available_parallelism()
            .map_or(1, usize::from)
            .min(total)
    };
    if worker_count == 1 {
        let mut faces = Vec::new();
        let mut face_count = 0;
        for (index, &node) in nodes.iter().enumerate() {
            append_faces_for_node(
                node,
                dims,
                steps,
                node_distances,
                cell_vertex_indices,
                vertices,
                &mut faces,
            );
            if faces.len() >= 1024 {
                face_count += faces.len();
                for face in faces.drain(..) {
                    emit(face)?;
                }
            }
            if (index + 1) % 256 == 0 {
                progress(0.72 + 0.13 * (index + 1) as f32 / total.max(1) as f32);
            }
        }
        for face in faces {
            emit(face)?;
            face_count += 1;
        }
        progress(0.85);
        return Ok(face_count);
    }

    let chunk_size = total.div_ceil(worker_count);
    let (sender, receiver) = std::sync::mpsc::sync_channel::<Vec<[u32; 3]>>(worker_count * 2);
    let completed_nodes = AtomicUsize::new(0);
    let mut face_count = 0usize;
    let mut first_error = None;
    thread::scope(|scope| {
        for worker in 0..worker_count {
            let start = worker * chunk_size;
            if start >= total {
                continue;
            }
            let end = (start + chunk_size).min(total);
            let sender = sender.clone();
            let completed_nodes = &completed_nodes;
            scope.spawn(move || {
                let mut faces = Vec::with_capacity(1024);
                let mut unreported = 0;
                for &node in &nodes[start..end] {
                    append_faces_for_node(
                        node,
                        dims,
                        steps,
                        node_distances,
                        cell_vertex_indices,
                        vertices,
                        &mut faces,
                    );
                    unreported += 1;
                    if unreported == 256 {
                        completed_nodes.fetch_add(unreported, Ordering::Relaxed);
                        unreported = 0;
                    }
                    if faces.len() >= 1024 {
                        if sender.send(std::mem::take(&mut faces)).is_err() {
                            return;
                        }
                        faces = Vec::with_capacity(1024);
                    }
                }
                if unreported != 0 {
                    completed_nodes.fetch_add(unreported, Ordering::Relaxed);
                }
                if !faces.is_empty() {
                    let _ = sender.send(faces);
                }
            });
        }
        drop(sender);
        loop {
            match receiver.recv_timeout(Duration::from_millis(12)) {
                Ok(faces) => {
                    for face in faces {
                        face_count += 1;
                        if first_error.is_none()
                            && let Err(error) = emit(face)
                        {
                            first_error = Some(error);
                        }
                    }
                }
                Err(std::sync::mpsc::RecvTimeoutError::Timeout) => {
                    let done = completed_nodes.load(Ordering::Relaxed).min(total);
                    progress(0.72 + 0.13 * done as f32 / total.max(1) as f32);
                }
                Err(std::sync::mpsc::RecvTimeoutError::Disconnected) => break,
            }
        }
        let done = completed_nodes.load(Ordering::Relaxed).min(total);
        progress(0.72 + 0.13 * done as f32 / total.max(1) as f32);
    });
    if let Some(error) = first_error {
        return Err(error);
    }
    progress(0.85);
    Ok(face_count)
}

fn classify_grid_region(
    scene: &Scene,
    origin: [f32; 3],
    spacing: [f32; 3],
    lipschitz: f32,
    leaf_cells: usize,
    region: GridRegion,
    active_regions: &mut Vec<GridRegion>,
) {
    let center_index =
        std::array::from_fn::<_, 3, _>(|axis| (region.min[axis] + region.max[axis]) as f32 * 0.5);
    let center =
        std::array::from_fn::<_, 3, _>(|axis| origin[axis] + center_index[axis] * spacing[axis]);
    let half_extent = std::array::from_fn::<_, 3, _>(|axis| {
        (region.max[axis] - region.min[axis]) as f32 * spacing[axis] * 0.5
    });
    let radius = length3(half_extent);
    let distance = scene.distance(center);
    // A Lipschitz bound certifies that no zero crossing exists inside this block.
    let safe_margin = lipschitz * radius + 1.0e-4;
    if distance.abs() > safe_margin {
        return;
    }

    if (0..3).all(|axis| region.max[axis] - region.min[axis] <= leaf_cells) {
        active_regions.push(region);
        return;
    }

    let split = std::array::from_fn::<_, 3, _>(|axis| region.max[axis] - region.min[axis] > 1);
    let split_axes = (0..3).filter(|&axis| split[axis]).collect::<Vec<_>>();
    for child_mask in 0..(1 << split_axes.len()) {
        let mut child = region;
        for (bit, &axis) in split_axes.iter().enumerate() {
            let mid = region.min[axis] + (region.max[axis] - region.min[axis]) / 2;
            if child_mask & (1 << bit) == 0 {
                child.max[axis] = mid;
            } else {
                child.min[axis] = mid;
            }
        }
        classify_grid_region(
            scene,
            origin,
            spacing,
            lipschitz,
            leaf_cells,
            child,
            active_regions,
        );
    }
}

fn dual_contour_with_sink(
    scene: &Scene,
    cell_size_mm: f32,
    progress: &mut dyn FnMut(f32),
    emit: &mut dyn FnMut(MeshElement<'_>) -> Result<(), String>,
) -> Result<(Vec<Vertex>, usize), String> {
    if !cell_size_mm.is_finite() || cell_size_mm <= 0.0 {
        return Err("セルサイズは正の有限値（mm）で指定してください".into());
    }
    let (mut min, mut max) = scene.bounds();
    let padding = cell_size_mm * 2.0;
    for a in 0..3 {
        min[a] -= padding;
        max[a] += padding;
    }
    let mut steps = [0usize; 3];
    let mut dims = [0usize; 3];
    for axis in 0..3 {
        let count = ((max[axis] - min[axis]) / cell_size_mm).ceil().max(1.0);
        if !count.is_finite() || count >= usize::MAX as f32 {
            return Err("指定したセルサイズでは格子の寸法が大きすぎます".into());
        }
        steps[axis] = count as usize;
        dims[axis] = steps[axis]
            .checked_add(1)
            .ok_or_else(|| "格子の寸法が大きすぎます".to_owned())?;
    }
    let spacing = std::array::from_fn::<_, 3, _>(|a| (max[a] - min[a]) / steps[a] as f32);
    let _checked_node_count = dims[0]
        .checked_mul(dims[1])
        .and_then(|count| count.checked_mul(dims[2]))
        .ok_or_else(|| "指定したセルサイズでは格子が大きすぎます".to_owned())?;
    let node_index = |x: usize, y: usize, z: usize| (x * dims[1] + y) * dims[2] + z;
    let position = |x: usize, y: usize, z: usize| {
        [
            min[0] + x as f32 * spacing[0],
            min[1] + y as f32 * spacing[1],
            min[2] + z as f32 * spacing[2],
        ]
    };

    let cell_dims = steps;
    let mut active_regions = Vec::new();
    let lipschitz = scene.distance_lipschitz_bound() * 1.001 + 1.0e-4;
    if lipschitz.is_finite() && lipschitz > 0.0 {
        classify_grid_region(
            scene,
            min,
            spacing,
            lipschitz,
            OBJ_ACTIVE_LEAF_CELLS,
            GridRegion {
                min: [0; 3],
                max: cell_dims,
            },
            &mut active_regions,
        );
    } else {
        active_regions.push(GridRegion {
            min: [0; 3],
            max: cell_dims,
        });
    }

    let mut exact_nodes = Vec::new();
    let mut candidate_cells = Vec::new();
    for &region in &active_regions {
        for x in region.min[0]..=region.max[0] {
            for y in region.min[1]..=region.max[1] {
                for z in region.min[2]..=region.max[2] {
                    exact_nodes.push(node_index(x, y, z));
                }
            }
        }
        for x in region.min[0]..region.max[0] {
            for y in region.min[1]..region.max[1] {
                for z in region.min[2]..region.max[2] {
                    candidate_cells.push((x * cell_dims[1] + y) * cell_dims[2] + z);
                }
            }
        }
    }
    exact_nodes.sort_unstable();
    exact_nodes.dedup();
    candidate_cells.sort_unstable();
    candidate_cells.dedup();
    let exact_count = exact_nodes.len();
    let mut exact_values = vec![0.0; exact_count];
    parallel_chunks_mut(
        &mut exact_values,
        |start, values, completed| {
            for (offset, value) in values.iter_mut().enumerate() {
                let linear = exact_nodes[start + offset];
                let z = linear % dims[2];
                let y = (linear / dims[2]) % dims[1];
                let x = linear / (dims[1] * dims[2]);
                *value = scene.distance(position(x, y, z));
                if offset % 256 == 255 {
                    completed.fetch_add(256, Ordering::Relaxed);
                }
            }
            let remainder = values.len() % 256;
            if remainder != 0 {
                completed.fetch_add(remainder, Ordering::Relaxed);
            }
        },
        |done| progress(0.4 * done as f32 / exact_count.max(1) as f32),
    )?;
    let node_distances: HashMap<_, _> = exact_nodes.iter().copied().zip(exact_values).collect();
    progress(0.4);

    let corner_offsets = [
        [0, 0, 0],
        [1, 0, 0],
        [0, 1, 0],
        [1, 1, 0],
        [0, 0, 1],
        [1, 0, 1],
        [0, 1, 1],
        [1, 1, 1],
    ];
    let edge_corners = [
        [0, 1],
        [2, 3],
        [4, 5],
        [6, 7],
        [0, 2],
        [1, 3],
        [4, 6],
        [5, 7],
        [0, 4],
        [1, 5],
        [2, 6],
        [3, 7],
    ];

    let candidate_cell_count = candidate_cells.len();
    let vertices_by_cell = parallel_map_ranges(
        candidate_cell_count,
        |start, end, completed| {
            let mut found = Vec::new();
            for item in start..end {
                let linear = candidate_cells[item];
                let z = linear % cell_dims[2];
                let y = (linear / cell_dims[2]) % cell_dims[1];
                let x = linear / (cell_dims[1] * cell_dims[2]);
                if (item - start) % 256 == 255 {
                    completed.fetch_add(256, Ordering::Relaxed);
                }
                let mut values = [0.0; 8];
                let mut points = [[0.0; 3]; 8];
                for c in 0..8 {
                    let q = [
                        x + corner_offsets[c][0],
                        y + corner_offsets[c][1],
                        z + corner_offsets[c][2],
                    ];
                    points[c] = position(q[0], q[1], q[2]);
                    let key = node_index(q[0], q[1], q[2]);
                    values[c] = node_distances
                        .get(&key)
                        .copied()
                        .unwrap_or_else(|| scene.distance(points[c]));
                }
                let mut intersections = Vec::new();
                for [a, b] in edge_corners {
                    if (values[a] <= 0.0) == (values[b] <= 0.0) {
                        continue;
                    }
                    let p = refine_edge_root(scene, points[a], points[b], values[a]);
                    let normal = scene.gradient(p);
                    intersections.push((p, normal));
                }
                if intersections.is_empty() {
                    continue;
                }
                let center = [
                    min[0] + (x as f32 + 0.5) * spacing[0],
                    min[1] + (y as f32 + 0.5) * spacing[1],
                    min[2] + (z as f32 + 0.5) * spacing[2],
                ];
                let mut vertex = solve_qef(&intersections, center);
                let cell_min = [
                    min[0] + x as f32 * spacing[0],
                    min[1] + y as f32 * spacing[1],
                    min[2] + z as f32 * spacing[2],
                ];
                let cell_max = [
                    cell_min[0] + spacing[0],
                    cell_min[1] + spacing[1],
                    cell_min[2] + spacing[2],
                ];
                for a in 0..3 {
                    vertex[a] = vertex[a].clamp(cell_min[a], cell_max[a]);
                }
                project_to_surface(
                    scene,
                    &mut vertex,
                    cell_min,
                    cell_max,
                    spacing.into_iter().fold(f32::INFINITY, f32::min),
                );
                let normal = scene.gradient(vertex);
                found.push((
                    linear,
                    Vertex {
                        position: vertex,
                        normal,
                    },
                ));
            }
            let tail = (end - start) % 256;
            if tail != 0 {
                completed.fetch_add(tail, Ordering::Relaxed);
            }
            found
        },
        |done| progress(0.4 + 0.32 * done as f32 / candidate_cell_count.max(1) as f32),
    )?;
    let mut vertices = Vec::with_capacity(vertices_by_cell.len());
    let mut cell_vertex_indices = Vec::with_capacity(vertices_by_cell.len());
    for (linear, vertex) in vertices_by_cell {
        let idx = vertices.len() as u32;
        vertices.push(vertex);
        cell_vertex_indices.push((linear, idx));
    }
    emit(MeshElement::Vertices(&vertices))?;
    progress(0.72);
    let face_count = emit_faces_parallel(
        &exact_nodes,
        dims,
        steps,
        &node_distances,
        &cell_vertex_indices,
        &vertices,
        progress,
        &mut |face| emit(MeshElement::Face(face)),
    )?;
    if vertices.is_empty() || face_count == 0 {
        return Err("等値面が見つかりませんでした".into());
    }
    Ok((vertices, face_count))
}

fn solve_qef(samples: &[([f32; 3], [f32; 3])], center: [f32; 3]) -> [f32; 3] {
    let mut a = [[0.0_f64; 4]; 3];
    for (p, n) in samples {
        let n = [n[0] as f64, n[1] as f64, n[2] as f64];
        let d = (0..3).map(|i| n[i] * p[i] as f64).sum::<f64>();
        for i in 0..3 {
            for j in 0..3 {
                a[i][j] += n[i] * n[j];
            }
            a[i][3] += n[i] * d;
        }
    }
    let lambda = 1.0e-6;
    for i in 0..3 {
        a[i][i] += lambda;
        a[i][3] += lambda * center[i] as f64;
    }
    for col in 0..3 {
        let pivot = (col..3)
            .max_by(|&i, &j| a[i][col].abs().total_cmp(&a[j][col].abs()))
            .unwrap();
        if a[pivot][col].abs() < 1.0e-12 {
            return center;
        }
        a.swap(col, pivot);
        let div = a[col][col];
        for j in col..4 {
            a[col][j] /= div;
        }
        for row in 0..3 {
            if row != col {
                let factor = a[row][col];
                for j in col..4 {
                    a[row][j] -= factor * a[col][j];
                }
            }
        }
    }
    [a[0][3] as f32, a[1][3] as f32, a[2][3] as f32]
}

fn refine_edge_root(scene: &Scene, a: [f32; 3], b: [f32; 3], da: f32) -> [f32; 3] {
    let mut lo = 0.0;
    let mut hi = 1.0;
    let inside_lo = da <= 0.0;
    for _ in 0..12 {
        let mid = (lo + hi) * 0.5;
        let p = lerp(a, b, mid);
        if (scene.distance(p) <= 0.0) == inside_lo {
            lo = mid;
        } else {
            hi = mid;
        }
    }
    lerp(a, b, (lo + hi) * 0.5)
}

fn project_to_surface(
    scene: &Scene,
    p: &mut [f32; 3],
    cell_min: [f32; 3],
    cell_max: [f32; 3],
    cell_width: f32,
) {
    for _ in 0..8 {
        let distance = scene.distance(*p);
        if distance.abs() < 1.0e-6 {
            break;
        }
        let gradient = scene.gradient(*p);
        let gradient_sq = gradient.iter().map(|x| x * x).sum::<f32>();
        if gradient_sq < 1.0e-10 {
            break;
        }
        let mut step = distance / gradient_sq;
        step = step.clamp(-cell_width * 0.5, cell_width * 0.5);
        for axis in 0..3 {
            p[axis] = (p[axis] - step * gradient[axis]).clamp(cell_min[axis], cell_max[axis]);
        }
    }
}

fn normalize(a: [f32; 3]) -> [f32; 3] {
    let l = (a[0] * a[0] + a[1] * a[1] + a[2] * a[2])
        .sqrt()
        .max(1.0e-20);
    [a[0] / l, a[1] / l, a[2] / l]
}
fn length3(a: [f32; 3]) -> f32 {
    (a[0] * a[0] + a[1] * a[1] + a[2] * a[2]).sqrt()
}
fn lerp(a: [f32; 3], b: [f32; 3], t: f32) -> [f32; 3] {
    [
        a[0] + (b[0] - a[0]) * t,
        a[1] + (b[1] - a[1]) * t,
        a[2] + (b[2] - a[2]) * t,
    ]
}
fn cross(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [
        a[1] * b[2] - a[2] * b[1],
        a[2] * b[0] - a[0] * b[2],
        a[0] * b[1] - a[1] * b[0],
    ]
}
fn sub(a: [f32; 3], b: [f32; 3]) -> [f32; 3] {
    [a[0] - b[0], a[1] - b[1], a[2] - b[2]]
}
fn triangle_area2(a: u32, b: u32, c: u32, vertices: &[Vertex]) -> f32 {
    triangle_area2_positions(
        vertices[a as usize].position,
        vertices[b as usize].position,
        vertices[c as usize].position,
    )
}

fn triangle_area2_positions(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 {
    let n = cross(sub(b, a), sub(c, a));
    n[0] * n[0] + n[1] * n[1] + n[2] * n[2]
}

fn write_stl_triangle(out: &mut impl Write, triangle: [[f32; 3]; 3]) -> std::io::Result<()> {
    let [a, b, c] = triangle;
    let normal = normalize(cross(sub(b, a), sub(c, a)));
    for value in normal.into_iter().chain(a).chain(b).chain(c) {
        out.write_all(&value.to_le_bytes())?;
    }
    out.write_all(&0_u16.to_le_bytes())
}

fn io_error(error: std::io::Error) -> String {
    error.to_string()
}
