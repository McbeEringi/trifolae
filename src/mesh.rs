use std::io::Write;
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
const MAX_GRID_NODES: usize = 8_000_000;
const PARALLEL_THRESHOLD: usize = 16_384;
const OCTREE_LEAF_CELLS: usize = 4;

#[derive(Clone, Copy)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
}

pub struct MeshExport {
    pub bytes: Vec<u8>,
    pub vertices: usize,
    pub faces: usize,
}

pub fn export_mesh(
    scene: &Scene,
    cell_size_mm: f32,
    format: ExportFormat,
) -> Result<MeshExport, String> {
    export_mesh_with_progress(scene, cell_size_mm, format, &mut |_| {})
}

pub fn export_mesh_with_progress(
    scene: &Scene,
    cell_size_mm: f32,
    format: ExportFormat,
    progress: &mut dyn FnMut(f32),
) -> Result<MeshExport, String> {
    progress(0.0);
    let mesh = dual_contour(scene, cell_size_mm, &mut |value| progress(value * 0.85))?;
    let mut bytes = Vec::new();
    let mut report_serialization = |value: f32| progress(0.85 + value * 0.14);
    match format {
        ExportFormat::Obj => write_obj(&mesh, &mut bytes, &mut report_serialization)?,
        ExportFormat::Stl => write_stl_binary(&mesh, &mut bytes, &mut report_serialization)?,
    }
    progress(0.99);
    Ok(MeshExport {
        bytes,
        vertices: mesh.vertices.len(),
        faces: mesh.faces.len(),
    })
}

struct Mesh {
    vertices: Vec<Vertex>,
    faces: Vec<[u32; 3]>,
}

#[derive(Clone, Copy)]
struct GridRegion {
    min: [usize; 3],
    max: [usize; 3],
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

fn classify_grid_region(
    scene: &Scene,
    origin: [f32; 3],
    spacing: [f32; 3],
    lipschitz: f32,
    region: GridRegion,
    empty_regions: &mut Vec<(GridRegion, f32)>,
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
        empty_regions.push((region, distance.signum()));
        return;
    }

    if (0..3).all(|axis| region.max[axis] - region.min[axis] <= OCTREE_LEAF_CELLS) {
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
            child,
            empty_regions,
            active_regions,
        );
    }
}

fn dual_contour(
    scene: &Scene,
    cell_size_mm: f32,
    progress: &mut dyn FnMut(f32),
) -> Result<Mesh, String> {
    if !cell_size_mm.is_finite() || cell_size_mm <= 0.0 {
        return Err("セルサイズは正の有限値（mm）で指定してください".into());
    }
    let (mut min, mut max) = scene.bounds();
    let padding = cell_size_mm * 2.0;
    for a in 0..3 {
        min[a] -= padding;
        max[a] += padding;
    }
    let steps = std::array::from_fn::<_, 3, _>(|a| {
        ((max[a] - min[a]) / cell_size_mm).ceil().max(1.0) as usize
    });
    let dims = [steps[0] + 1, steps[1] + 1, steps[2] + 1];
    let spacing = std::array::from_fn::<_, 3, _>(|a| (max[a] - min[a]) / steps[a] as f32);
    let node_count = dims[0]
        .checked_mul(dims[1])
        .and_then(|count| count.checked_mul(dims[2]))
        .ok_or_else(|| "指定したセルサイズでは格子が大きすぎます".to_owned())?;
    if node_count > MAX_GRID_NODES {
        return Err(format!(
            "格子が大きすぎます（{node_count}点）。セルサイズを大きくしてください（上限 {MAX_GRID_NODES}点）"
        ));
    }
    let node_index = |x: usize, y: usize, z: usize| (x * dims[1] + y) * dims[2] + z;
    let position = |x: usize, y: usize, z: usize| {
        [
            min[0] + x as f32 * spacing[0],
            min[1] + y as f32 * spacing[1],
            min[2] + z as f32 * spacing[2],
        ]
    };

    let cell_dims = steps;
    let mut field = vec![0.0; node_count];
    let mut empty_regions = Vec::new();
    let mut active_regions = Vec::new();
    let lipschitz = scene.distance_lipschitz_bound() * 1.001 + 1.0e-4;
    if lipschitz.is_finite() && lipschitz > 0.0 {
        classify_grid_region(
            scene,
            min,
            spacing,
            lipschitz,
            GridRegion {
                min: [0; 3],
                max: cell_dims,
            },
            &mut empty_regions,
            &mut active_regions,
        );
    } else {
        active_regions.push(GridRegion {
            min: [0; 3],
            max: cell_dims,
        });
    }

    for (region, sign) in empty_regions {
        for x in region.min[0]..=region.max[0] {
            for y in region.min[1]..=region.max[1] {
                for z in region.min[2]..=region.max[2] {
                    field[node_index(x, y, z)] = sign;
                }
            }
        }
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
    for (index, value) in exact_nodes.into_iter().zip(exact_values) {
        field[index] = value;
    }
    progress(0.4);

    let cell_count = cell_dims[0] * cell_dims[1] * cell_dims[2];
    let cell_index = |x: usize, y: usize, z: usize| (x * cell_dims[1] + y) * cell_dims[2] + z;
    let mut cell_vertices = vec![None; cell_count];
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
                    values[c] = field[node_index(q[0], q[1], q[2])];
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
    for (linear, vertex) in vertices_by_cell {
        let idx = vertices.len() as u32;
        vertices.push(vertex);
        cell_vertices[linear] = Some(idx);
    }
    progress(0.72);

    let mut faces = Vec::new();
    let face_scan_count = (0..3)
        .map(|axis| {
            let u = (axis + 1) % 3;
            let v = (axis + 2) % 3;
            steps[axis]
                .saturating_mul(steps[u].saturating_sub(1))
                .saturating_mul(steps[v].saturating_sub(1))
        })
        .sum::<usize>();
    let face_stride = (face_scan_count / 100).max(1);
    let mut completed = 0;
    for axis in 0..3 {
        let u = (axis + 1) % 3;
        let v = (axis + 2) % 3;
        for a in 0..steps[axis] {
            for b in 1..steps[u] {
                for c in 1..steps[v] {
                    completed += 1;
                    if completed % face_stride == 0 {
                        let ratio = if face_scan_count == 0 {
                            1.0
                        } else {
                            completed as f32 / face_scan_count as f32
                        };
                        progress(0.72 + 0.13 * ratio);
                    }
                    let mut node = [0; 3];
                    node[axis] = a;
                    node[u] = b;
                    node[v] = c;
                    let mut next = node;
                    next[axis] += 1;
                    let d0 = field[node_index(node[0], node[1], node[2])];
                    let d1 = field[node_index(next[0], next[1], next[2])];
                    if (d0 <= 0.0) == (d1 <= 0.0) {
                        continue;
                    }
                    let offsets = [(-1, -1), (0, -1), (0, 0), (-1, 0)];
                    let mut quad = [0u32; 4];
                    let mut valid = true;
                    for (i, (du, dv)) in offsets.into_iter().enumerate() {
                        let mut cell = node;
                        cell[u] = (b as isize + du) as usize;
                        cell[v] = (c as isize + dv) as usize;
                        if let Some(index) = cell_vertices[cell_index(cell[0], cell[1], cell[2])] {
                            quad[i] = index;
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
                    let split_02 = triangle_area2(quad[0], quad[1], quad[2], &vertices)
                        .min(triangle_area2(quad[0], quad[2], quad[3], &vertices));
                    let split_13 = triangle_area2(quad[0], quad[1], quad[3], &vertices)
                        .min(triangle_area2(quad[1], quad[2], quad[3], &vertices));
                    if split_13 > split_02 {
                        faces.push([quad[0], quad[1], quad[3]]);
                        faces.push([quad[1], quad[2], quad[3]]);
                    } else {
                        faces.push([quad[0], quad[1], quad[2]]);
                        faces.push([quad[0], quad[2], quad[3]]);
                    }
                }
            }
        }
    }
    progress(0.85);
    if vertices.is_empty() || faces.is_empty() {
        return Err("等値面が見つかりませんでした".into());
    }
    Ok(Mesh { vertices, faces })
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
    let n = cross(
        sub(vertices[b as usize].position, vertices[a as usize].position),
        sub(vertices[c as usize].position, vertices[a as usize].position),
    );
    n[0] * n[0] + n[1] * n[1] + n[2] * n[2]
}

fn write_obj(mesh: &Mesh, out: &mut Vec<u8>, progress: &mut dyn FnMut(f32)) -> Result<(), String> {
    let total = mesh.vertices.len() * 2 + mesh.faces.len();
    let stride = (total / 100).max(1);
    let mut completed = 0;
    writeln!(out, "# dual contouring mesh").map_err(io_error)?;
    for v in &mesh.vertices {
        writeln!(
            out,
            "v {:.8} {:.8} {:.8}",
            v.position[0], v.position[1], v.position[2]
        )
        .map_err(io_error)?;
        completed += 1;
        if completed % stride == 0 {
            progress(completed as f32 / total.max(1) as f32);
        }
    }
    for v in &mesh.vertices {
        writeln!(
            out,
            "vn {:.8} {:.8} {:.8}",
            v.normal[0], v.normal[1], v.normal[2]
        )
        .map_err(io_error)?;
        completed += 1;
        if completed % stride == 0 {
            progress(completed as f32 / total.max(1) as f32);
        }
    }
    for f in &mesh.faces {
        writeln!(
            out,
            "f {0}//{0} {1}//{1} {2}//{2}",
            f[0] + 1,
            f[1] + 1,
            f[2] + 1
        )
        .map_err(io_error)?;
        completed += 1;
        if completed % stride == 0 {
            progress(completed as f32 / total.max(1) as f32);
        }
    }
    progress(1.0);
    Ok(())
}

fn write_stl_binary(
    mesh: &Mesh,
    out: &mut Vec<u8>,
    progress: &mut dyn FnMut(f32),
) -> Result<(), String> {
    let triangle_count = u32::try_from(mesh.faces.len())
        .map_err(|_| "STLの三角形数がbinary STLの上限を超えています".to_owned())?;
    let mut header = [0_u8; 80];
    let description = b"Trifolae binary STL";
    header[..description.len()].copy_from_slice(description);
    out.write_all(&header).map_err(io_error)?;
    out.write_all(&triangle_count.to_le_bytes())
        .map_err(io_error)?;
    let stride = (mesh.faces.len() / 100).max(1);
    for (index, face) in mesh.faces.iter().enumerate() {
        let a = mesh.vertices[face[0] as usize].position;
        let b = mesh.vertices[face[1] as usize].position;
        let c = mesh.vertices[face[2] as usize].position;
        let normal = normalize(cross(sub(b, a), sub(c, a)));
        for value in normal.into_iter().chain(a).chain(b).chain(c) {
            out.write_all(&value.to_le_bytes()).map_err(io_error)?;
        }
        out.write_all(&0_u16.to_le_bytes()).map_err(io_error)?;
        if (index + 1) % stride == 0 {
            progress((index + 1) as f32 / mesh.faces.len() as f32);
        }
    }
    progress(1.0);
    Ok(())
}

fn io_error(error: std::io::Error) -> String {
    error.to_string()
}
