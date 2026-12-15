use super::qef::{feature_bounds, inset_smooth_corner, solve_qef};
use super::{
    GpuSdfEvaluator, GridRegion, MeshTile, RootSegment, Vertex, checked_product, cross, dot,
    simplify, sub,
};

const CORNER_OFFSETS: [[usize; 3]; 8] = [
    [0, 0, 0],
    [1, 0, 0],
    [0, 1, 0],
    [1, 1, 0],
    [0, 0, 1],
    [1, 0, 1],
    [0, 1, 1],
    [1, 1, 1],
];
const EDGE_CORNERS: [[usize; 2]; 12] = [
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

// Opposite faces use the same in-plane axis order so adjacent cells also
// agree when the bilinear determinant is exactly zero.
const CELL_FACES: [([usize; 4], [usize; 4]); 6] = [
    ([0, 1, 3, 2], [0, 5, 1, 4]),
    ([4, 5, 7, 6], [2, 7, 3, 6]),
    ([0, 1, 5, 4], [0, 9, 2, 8]),
    ([2, 3, 7, 6], [1, 11, 3, 10]),
    ([0, 2, 6, 4], [4, 10, 6, 8]),
    ([1, 3, 7, 5], [5, 11, 7, 9]),
];

#[derive(Clone, Copy, Default)]
struct CellVertices {
    // One-based index, with zero reserved for inactive cells.
    first: u32,
    // Two bits per local edge; at most four disjoint cycles of >= 3 edges.
    edge_patches: u32,
}

impl CellVertices {
    fn patch(self, edge: usize) -> usize {
        ((self.edge_patches >> (2 * edge)) & 3) as usize
    }

    fn vertex(self, edge: usize) -> Option<u32> {
        self.first
            .checked_sub(1)
            .map(|id| id + self.patch(edge) as u32)
    }
}

fn cell_edge_patches(values: [f32; 8], crossing: u16) -> u32 {
    // With <= 5 crossings there cannot be two cycles.
    if crossing.count_ones() < 6 {
        return 0;
    }
    let mut links = [0_u16; 12];
    let mut connect = |a: usize, b: usize| {
        links[a] |= 1 << b;
        links[b] |= 1 << a;
    };
    for (corners, edges) in CELL_FACES {
        let mut present = [0; 4];
        let mut count = 0;
        for edge in edges {
            if crossing & (1 << edge) != 0 {
                present[count] = edge;
                count += 1;
            }
        }
        if count == 2 {
            connect(present[0], present[1]);
        } else if count == 4 {
            let [a, b, c, d] = corners.map(|i| f64::from(values[i]));
            // Asymptotic decider for the sampled bilinear face.
            if a * c >= b * d {
                connect(edges[0], edges[1]);
                connect(edges[2], edges[3]);
            } else {
                connect(edges[0], edges[3]);
                connect(edges[1], edges[2]);
            }
        }
    }
    let mut remaining = crossing;
    let mut patch = 0;
    let mut packed = 0;
    while remaining != 0 {
        let mut visit = remaining & remaining.wrapping_neg();
        while visit != 0 {
            let edge = visit.trailing_zeros() as usize;
            let bit = 1 << edge;
            remaining &= !bit;
            visit = ((visit & !bit) | links[edge]) & remaining;
            packed |= patch << (2 * edge);
        }
        patch += 1;
    }
    debug_assert!(patch <= 4);
    packed
}

// A smooth, shallow saddle can put neighboring constrained QEF solutions
// at exactly the same grid corner. STL then welds their positions together.
// Preserve freedom along the normal, but keep the two tangential coordinates
// just inside their own cell when there is no evidence of a sharp feature.

pub(super) async fn build_tile(
    sdf: &mut GpuSdfEvaluator,
    origin: [f32; 3],
    spacing: [f32; 3],
    steps: [usize; 3],
    region: GridRegion,
    simplify_mm: f32,
) -> Result<MeshTile, String> {
    let core_dims = std::array::from_fn::<_, 3, _>(|axis| region.max[axis] - region.min[axis]);
    let cell_dims = std::array::from_fn::<_, 3, _>(|axis| {
        (core_dims[axis] + usize::from(region.max[axis] < steps[axis]))
            .min(steps[axis] - region.min[axis])
    });
    let node_dims = cell_dims.map(|size| size + 1);
    let _node_count = checked_product(node_dims, "タイルの格子")?;
    let cell_count = checked_product(cell_dims, "タイルのセル")?;
    let node_index = |x: usize, y: usize, z: usize| (x * node_dims[1] + y) * node_dims[2] + z;
    let cell_index = |x: usize, y: usize, z: usize| (x * cell_dims[1] + y) * cell_dims[2] + z;
    let position = |x: usize, y: usize, z: usize| {
        [
            origin[0] + (region.min[0] + x) as f32 * spacing[0],
            origin[1] + (region.min[1] + y) as f32 * spacing[1],
            origin[2] + (region.min[2] + z) as f32 * spacing[2],
        ]
    };

    let node_points = (0..node_dims[0])
        .flat_map(|x| {
            (0..node_dims[1]).flat_map(move |y| (0..node_dims[2]).map(move |z| position(x, y, z)))
        })
        .collect::<Vec<_>>();
    let field = sdf
        .evaluate(&node_points, false)
        .await?
        .into_iter()
        .map(|value| value[0])
        .collect::<Vec<_>>();

    let mut cell_vertices = vec![CellVertices::default(); cell_count];
    let mut roots = Vec::new();
    for x in 0..cell_dims[0] {
        for y in 0..cell_dims[1] {
            for z in 0..cell_dims[2] {
                let mut values = [0.0; 8];
                let mut points = [[0.0; 3]; 8];
                for corner in 0..8 {
                    let offset = CORNER_OFFSETS[corner];
                    points[corner] = position(x + offset[0], y + offset[1], z + offset[2]);
                    values[corner] = field[node_index(x + offset[0], y + offset[1], z + offset[2])];
                }
                let cell = cell_index(x, y, z);
                let mut crossing = 0;
                for (edge, [a, b]) in EDGE_CORNERS.into_iter().enumerate() {
                    if (values[a] <= 0.0) == (values[b] <= 0.0) {
                        continue;
                    }
                    crossing |= 1 << edge;
                    roots.push(RootSegment {
                        cell,
                        edge: edge as u8,
                        lo: points[a],
                        hi: points[b],
                        d_lo: values[a],
                    });
                }
                cell_vertices[cell].edge_patches = cell_edge_patches(values, crossing);
            }
        }
    }
    let refined_roots = sdf.refine_roots(&roots).await?;
    let mut vertices = Vec::new();
    let mut vertex_bounds = Vec::new();
    let mut clusters = Vec::new();
    let tile_origin = position(0, 0, 0);
    let min_spacing = spacing.into_iter().fold(f32::INFINITY, f32::min);
    // The root scan emits all entries for a cell together, in local edge order.
    let mut start = 0;
    while start < roots.len() {
        let cell = roots[start].cell;
        let end = start
            + roots[start..]
                .iter()
                .take_while(|root| root.cell == cell)
                .count();
        let x = cell / (cell_dims[1] * cell_dims[2]);
        let y = (cell / cell_dims[2]) % cell_dims[1];
        let z = cell % cell_dims[2];
        let lower = position(x, y, z);
        let upper = position(x + 1, y + 1, z + 1);
        cell_vertices[cell].first = vertices.len() as u32 + 1;
        let mut add_vertex = |samples: &[([f32; 3], [f32; 3])]| {
            let (mut lower, mut upper) = feature_bounds(samples, lower, upper);
            let mut position = solve_qef(samples, lower, upper);
            inset_smooth_corner(samples, &mut position, &mut lower, &mut upper);
            vertices.push(Vertex {
                position,
                normal: [0.0; 3],
            });
            vertex_bounds.push((lower, upper));
            if simplify_mm > 0.0 {
                clusters.push(simplify::Cluster::new(
                    [x, y, z],
                    core_dims,
                    tile_origin,
                    samples,
                ));
            }
        };
        let mapping = cell_vertices[cell];
        if mapping.edge_patches == 0 {
            add_vertex(&refined_roots[start..end]);
        } else {
            let mut samples = [[([0.0; 3], [0.0; 3]); 12]; 4];
            let mut counts = [0; 4];
            for (root, &sample) in roots[start..end].iter().zip(&refined_roots[start..end]) {
                let patch = mapping.patch(usize::from(root.edge));
                samples[patch][counts[patch]] = sample;
                counts[patch] += 1;
            }
            for (samples, count) in samples.iter().zip(counts).take_while(|(_, n)| *n != 0) {
                add_vertex(&samples[..count]);
            }
        }
        start = end;
    }
    sdf.project_vertices(&mut vertices, &vertex_bounds, min_spacing * 0.5)
        .await?;

    let mut faces = Vec::new();
    for x in 0..core_dims[0] {
        for y in 0..core_dims[1] {
            for z in 0..core_dims[2] {
                let core = [x, y, z];
                for axis in 0..3 {
                    let u = (axis + 1) % 3;
                    let v = (axis + 2) % 3;
                    let mut node = core;
                    node[u] += 1;
                    node[v] += 1;
                    let global_node = [
                        region.min[0] + node[0],
                        region.min[1] + node[1],
                        region.min[2] + node[2],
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
                    // The two fixed coordinates use the lower axis as the low bit.
                    let transverse = match axis {
                        0 => [1, 2],
                        1 => [0, 2],
                        _ => [0, 1],
                    };
                    let mut quad = [0_u32; 4];
                    let mut valid = true;
                    for (i, (du, dv)) in offsets.into_iter().enumerate() {
                        let mut adjacent = node;
                        adjacent[u] = (node[u] as isize + du) as usize;
                        adjacent[v] = (node[v] as isize + dv) as usize;
                        if adjacent
                            .iter()
                            .zip(cell_dims)
                            .any(|(&coordinate, dim)| coordinate >= dim)
                        {
                            valid = false;
                            break;
                        }
                        let edge = axis * 4
                            + (node[transverse[0]] - adjacent[transverse[0]])
                            + 2 * (node[transverse[1]] - adjacent[transverse[1]]);
                        let Some(index) = cell_vertices
                            [cell_index(adjacent[0], adjacent[1], adjacent[2])]
                        .vertex(edge) else {
                            valid = false;
                            break;
                        };
                        quad[i] = index;
                    }
                    if !valid {
                        continue;
                    }
                    if d0 > 0.0 {
                        quad.swap(1, 3);
                    }
                    let q = quad.map(|index| vertices[index as usize].position);
                    let area_02 =
                        triangle_area2(q[0], q[1], q[2]).min(triangle_area2(q[0], q[2], q[3]));
                    let area_13 =
                        triangle_area2(q[0], q[1], q[3]).min(triangle_area2(q[1], q[2], q[3]));
                    if area_13 > area_02 {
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
    if simplify_mm > 0.0 {
        simplify::simplify(
            &mut vertices,
            &mut faces,
            &mut clusters,
            tile_origin,
            simplify_mm,
        );
    }
    compact_mesh(&mut vertices, &mut faces);
    Ok(MeshTile { vertices, faces })
}

// A sharp feature can cross the surface between dual cells without passing
// through every contributing cell. A strict box fit clips these vertices off
// the feature. Keep the original box on smooth cells and allow bounded
// extrapolation only where the Hermite data supports two distinct planes.

#[cfg(test)]
mod tests {
    use super::{
        CellVertices, EDGE_CORNERS, cell_edge_patches, feature_bounds, inset_smooth_corner,
        solve_qef,
    };

    fn edge_patches(values: [f32; 8]) -> CellVertices {
        let crossing = EDGE_CORNERS
            .iter()
            .enumerate()
            .fold(0, |mask, (i, &[a, b])| {
                mask | (u16::from((values[a] <= 0.0) != (values[b] <= 0.0)) << i)
            });
        CellVertices {
            first: 1,
            edge_patches: cell_edge_patches(values, crossing),
        }
    }

    #[test]
    fn keeps_separate_patches_in_one_cell() {
        // Two opposite negative corners, with no checkerboard face.
        let mapping = edge_patches([-1.0, 1.0, 1.0, 1.0, 1.0, 1.0, 1.0, -1.0]);
        assert_eq!([0, 4, 8].map(|e| mapping.vertex(e)), [Some(0); 3]);
        assert_eq!([3, 7, 11].map(|e| mapping.vertex(e)), [Some(1); 3]);
    }

    #[test]
    fn ambiguous_face_uses_the_same_decider_on_both_sides() {
        // Four crossings with a bilinear saddle. Use both determinant signs
        // and an exact tie, testing the low and high Z faces of adjacent cells.
        for (corner, separate_at_first_corner) in [(-0.5, true), (-1.0, false), (-2.0, false)] {
            let lo = edge_patches([corner, 1.0, 1.0, corner, 1.0, 1.0, 1.0, 1.0]);
            let hi = edge_patches([1.0, 1.0, 1.0, 1.0, corner, 1.0, 1.0, corner]);
            assert_eq!(lo.patch(0) != lo.patch(5), separate_at_first_corner);
            assert_eq!(hi.patch(2) != hi.patch(7), separate_at_first_corner);
        }
    }

    #[test]
    fn smooth_corner_inset_preserves_sharp_corners() {
        let p = [0.0; 3];
        let (mut position, mut lower, mut upper) = (p, p, [1.0; 3]);
        inset_smooth_corner(
            &[(p, [1.0, 0.0, 0.0]); 3],
            &mut position,
            &mut lower,
            &mut upper,
        );
        assert_eq!(position, [0.0, 0.01, 0.01]);
        let (mut position, mut lower, mut upper) = (p, p, [1.0; 3]);
        inset_smooth_corner(
            &[(p, [1.0, 0.0, 0.0]), (p, [0.0, 1.0, 0.0])],
            &mut position,
            &mut lower,
            &mut upper,
        );
        assert_eq!(position, p);
        assert_eq!(lower, p);
    }

    #[test]
    fn relaxes_only_bounds_with_distinct_feature_planes() {
        let p = [0.0; 3];
        let lo = [0.0, 0.0, 0.0];
        let hi = [1.0, 2.0, 1.0];
        let x = [1.0, 0.0, 0.0];
        assert_eq!(feature_bounds(&[(p, x), (p, x)], lo, hi), (lo, hi));
        assert_eq!(
            feature_bounds(&[(p, x), (p, [-1.0, 0.0, 0.0]), (p, p)], lo, hi),
            (lo, hi)
        );
        let (lower, upper) = feature_bounds(&[(p, x), (p, [0.0, 1.0, 0.0])], lo, hi);
        assert_eq!(lower, [-0.3, -0.6, -0.3]);
        assert_eq!(upper, [1.3, 2.6, 1.3]);
    }

    #[test]
    fn minimizes_slanted_qef_on_cell_face() {
        // The intersection is (1.5, 0.25), outside x <= 1.
        // Coordinate clamping would leave y at 0.25; the optimal face
        // solution compensates in y while z stays at the cell center.
        let d = std::f32::consts::FRAC_1_SQRT_2;
        let samples = [
            ([0.75, 1.0, 0.5], [d, d, 0.0]),
            ([1.0, 0.25, 0.5], [0.0, 1.0, 0.0]),
        ];
        let v = solve_qef(&samples, [0.0; 3], [1.0; 3]);
        for (actual, expected) in v.into_iter().zip([1.0, 5.0 / 12.0, 0.5]) {
            assert!((actual - expected).abs() < 1.0e-5, "{v:?}");
        }
    }

    #[test]
    fn preserves_interior_feature() {
        let point = [0.2, 0.4, 0.8];
        let samples = [
            (point, [1.0, 0.0, 0.0]),
            (point, [0.0, 1.0, 0.0]),
            (point, [0.0, 0.0, 1.0]),
        ];
        let v = solve_qef(&samples, [0.0; 3], [1.0; 3]);
        for (actual, expected) in v.into_iter().zip(point) {
            assert!((actual - expected).abs() < 1.0e-5, "{v:?}");
        }
    }
}

fn compact_mesh(vertices: &mut Vec<Vertex>, faces: &mut Vec<[u32; 3]>) {
    let mut used = vec![false; vertices.len()];
    for face in faces.iter() {
        for &index in face {
            used[index as usize] = true;
        }
    }
    let mut remap = vec![u32::MAX; vertices.len()];
    let mut compact = Vec::with_capacity(used.iter().filter(|used| **used).count());
    for (index, vertex) in vertices.iter().copied().enumerate() {
        if used[index] {
            remap[index] = compact.len() as u32;
            compact.push(vertex);
        }
    }
    for face in faces {
        for index in face {
            *index = remap[*index as usize];
        }
    }
    *vertices = compact;
}

fn triangle_area2(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 {
    let area = cross(sub(b, a), sub(c, a));
    dot(area, area)
}
