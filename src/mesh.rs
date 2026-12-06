use std::{
    fs::File,
    io::{BufWriter, Write},
    path::Path,
};

use crate::scene::Scene;

pub const DEFAULT_CELL_SIZE_MM: f32 = 0.3;

#[derive(Clone, Copy, Debug, Default, PartialEq, Eq)]
pub enum ExportFormat {
    Obj,
    #[default]
    Stl,
}
const MAX_GRID_NODES: usize = 8_000_000;

#[derive(Clone, Copy)]
struct Vertex {
    position: [f32; 3],
    normal: [f32; 3],
}

pub fn export_mesh(
    scene: &Scene,
    cell_size_mm: f32,
    format: ExportFormat,
    path: &Path,
) -> Result<(usize, usize), String> {
    let mesh = dual_contour(scene, cell_size_mm)?;
    match format {
        ExportFormat::Obj => write_obj(&mesh, path)?,
        ExportFormat::Stl => write_stl_binary(&mesh, path)?,
    }
    Ok((mesh.vertices.len(), mesh.faces.len()))
}

struct Mesh {
    vertices: Vec<Vertex>,
    faces: Vec<[u32; 3]>,
}

fn dual_contour(scene: &Scene, cell_size_mm: f32) -> Result<Mesh, String> {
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

    let mut field = Vec::with_capacity(node_count);
    for x in 0..dims[0] {
        for y in 0..dims[1] {
            for z in 0..dims[2] {
                field.push(scene.distance(position(x, y, z)));
            }
        }
    }

    let cell_dims = [steps[0], steps[1], steps[2]];
    let cell_index = |x: usize, y: usize, z: usize| (x * cell_dims[1] + y) * cell_dims[2] + z;
    let mut cell_vertices = vec![None; cell_dims[0] * cell_dims[1] * cell_dims[2]];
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

    let mut vertices = Vec::new();
    for x in 0..cell_dims[0] {
        for y in 0..cell_dims[1] {
            for z in 0..cell_dims[2] {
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
                let idx = vertices.len() as u32;
                vertices.push(Vertex {
                    position: vertex,
                    normal,
                });
                cell_vertices[cell_index(x, y, z)] = Some(idx);
            }
        }
    }

    let mut faces = Vec::new();
    for axis in 0..3 {
        let u = (axis + 1) % 3;
        let v = (axis + 2) % 3;
        for a in 0..steps[axis] {
            for b in 1..steps[u] {
                for c in 1..steps[v] {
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

fn write_obj(mesh: &Mesh, path: &Path) -> Result<(), String> {
    let mut out =
        BufWriter::new(File::create(path).map_err(|e| format!("{}: {e}", path.display()))?);
    writeln!(out, "# dual contouring mesh").map_err(io_error)?;
    for v in &mesh.vertices {
        writeln!(
            out,
            "v {:.8} {:.8} {:.8}",
            v.position[0], v.position[1], v.position[2]
        )
        .map_err(io_error)?;
    }
    for v in &mesh.vertices {
        writeln!(
            out,
            "vn {:.8} {:.8} {:.8}",
            v.normal[0], v.normal[1], v.normal[2]
        )
        .map_err(io_error)?;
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
    }
    Ok(())
}

fn write_stl_binary(mesh: &Mesh, path: &Path) -> Result<(), String> {
    let triangle_count = u32::try_from(mesh.faces.len())
        .map_err(|_| "STLの三角形数がbinary STLの上限を超えています".to_owned())?;
    let mut out =
        BufWriter::new(File::create(path).map_err(|e| format!("{}: {e}", path.display()))?);
    let mut header = [0_u8; 80];
    let description = b"Trifolae binary STL";
    header[..description.len()].copy_from_slice(description);
    out.write_all(&header).map_err(io_error)?;
    out.write_all(&triangle_count.to_le_bytes())
        .map_err(io_error)?;
    for face in &mesh.faces {
        let a = mesh.vertices[face[0] as usize].position;
        let b = mesh.vertices[face[1] as usize].position;
        let c = mesh.vertices[face[2] as usize].position;
        let normal = normalize(cross(sub(b, a), sub(c, a)));
        for value in normal.into_iter().chain(a).chain(b).chain(c) {
            out.write_all(&value.to_le_bytes()).map_err(io_error)?;
        }
        out.write_all(&0_u16.to_le_bytes()).map_err(io_error)?;
    }
    Ok(())
}

fn io_error(error: std::io::Error) -> String {
    error.to_string()
}
