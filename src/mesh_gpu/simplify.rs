//! Conservative tile-local simplification. Only edges of the same dyadic
//! block are contracted, and the tile border is never modified.
use super::{Vertex, cross, dot, normalize, sub};

#[derive(Clone, Copy, Default)]
struct Qef {
    aa: [[f64; 3]; 3],
    ab: [f64; 3],
    bb: f64,
    count: u32,
}

impl Qef {
    fn add_plane(&mut self, p: [f32; 3], n: [f32; 3], origin: [f32; 3]) {
        if dot(n, n) < 0.5 {
            return;
        }
        let p = local(p, origin);
        let n = n.map(f64::from);
        let b = (0..3).map(|i| p[i] * n[i]).sum::<f64>();
        for i in 0..3 {
            for j in 0..3 {
                self.aa[i][j] += n[i] * n[j];
            }
            self.ab[i] += n[i] * b;
        }
        self.bb += b * b;
        self.count += 1;
    }

    fn merge(mut self, rhs: Self) -> Self {
        for i in 0..3 {
            for j in 0..3 {
                self.aa[i][j] += rhs.aa[i][j];
            }
            self.ab[i] += rhs.ab[i];
        }
        self.bb += rhs.bb;
        self.count += rhs.count;
        self
    }

    fn error(&self, p: [f64; 3]) -> f64 {
        self.bb
            + (0..3)
                .map(|i| {
                    p[i] * ((0..3).map(|j| self.aa[i][j] * p[j]).sum::<f64>() - 2.0 * self.ab[i])
                })
                .sum::<f64>()
    }

    fn fit_segment(&self, a: [f32; 3], b: [f32; 3], origin: [f32; 3]) -> VertexFit {
        let p = local(a, origin);
        let d = std::array::from_fn::<_, 3, _>(|i| f64::from(b[i]) - f64::from(a[i]));
        let quadratic = (0..3)
            .map(|i| d[i] * (0..3).map(|j| self.aa[i][j] * d[j]).sum::<f64>())
            .sum::<f64>();
        let linear = (0..3)
            .map(|i| d[i] * ((0..3).map(|j| self.aa[i][j] * p[j]).sum::<f64>() - self.ab[i]))
            .sum::<f64>();
        // A midpoint bias only matters in (nearly) unconstrained directions.
        let regularizer = 1.0e-8 * f64::from(self.count) * d.iter().map(|x| x * x).sum::<f64>();
        // Do not collapse onto an existing endpoint: it might coincide with
        // a third vertex after an earlier contraction.
        let t = ((regularizer * 0.5 - linear) / (quadratic + regularizer)).clamp(0.05, 0.95);
        let position = std::array::from_fn(|i| (f64::from(a[i]) + t * d[i]) as f32);
        VertexFit {
            position,
            t: t as f32,
            rms_squared: self.error(local(position, origin)).max(0.0) / f64::from(self.count),
        }
    }
}

struct VertexFit {
    position: [f32; 3],
    t: f32,
    rms_squared: f64,
}

fn local(p: [f32; 3], origin: [f32; 3]) -> [f64; 3] {
    std::array::from_fn(|i| f64::from(p[i]) - f64::from(origin[i]))
}

pub(super) struct Cluster {
    cell: [usize; 3],
    qef: Qef,
    pinned: bool,
}

impl Cluster {
    pub(super) fn new(
        cell: [usize; 3],
        core: [usize; 3],
        origin: [f32; 3],
        samples: &[([f32; 3], [f32; 3])],
    ) -> Self {
        let seam = (0..3).any(|i| cell[i] == 0 || cell[i] + 1 >= core[i]);
        let sharp = samples
            .iter()
            .enumerate()
            .any(|(i, &(_, n))| samples[..i].iter().any(|&(_, m)| dot(n, m) < 0.8));
        let mut qef = Qef::default();
        if !seam && !sharp {
            for &(p, n) in samples {
                qef.add_plane(p, n, origin);
            }
        }
        Self {
            cell,
            pinned: seam || sharp || qef.count == 0,
            qef,
        }
    }

    fn can_pair(&self, other: &Self, block: usize) -> bool {
        !self.pinned
            && !other.pinned
            && (0..3).all(|i| self.cell[i] / block == other.cell[i] / block)
    }
}

const REMOVED: [u32; 3] = [u32::MAX; 3];

fn ring(id: u32, incident: &[usize], faces: &[[u32; 3]]) -> Option<Vec<[u32; 2]>> {
    // An oriented, closed 1-ring must be one cycle, not two fans touching
    // at the vertex, and not an open path on a tile boundary.
    let edges = incident
        .iter()
        .map(|&i| {
            let f = faces[i];
            let j = f.iter().position(|&v| v == id).unwrap();
            [f[(j + 1) % 3], f[(j + 2) % 3]]
        })
        .collect::<Vec<_>>();
    if edges.len() < 3 {
        return None;
    }
    let start = edges[0][0];
    let mut v = start;
    for i in 0..edges.len() {
        let mut outgoing = edges.iter().filter(move |e| e[0] == v);
        v = outgoing.next()?[1];
        if outgoing.next().is_some() || (v == start) != (i + 1 == edges.len()) {
            return None;
        }
    }
    Some(edges)
}

fn link_condition(a: u32, b: u32, ar: &[[u32; 2]], br: &[[u32; 2]]) -> bool {
    // The intersection of the two links must be exactly the link of edge
    // (a,b): two vertices and no shared link edge (the tetrahedron case).
    if !ar.iter().any(|e| e[0] == b) || !br.iter().any(|e| e[0] == a) {
        return false;
    }
    let common = ar
        .iter()
        .filter(|e| br.iter().any(|f| f[0] == e[0]))
        .count();
    common == 2
        && !ar
            .iter()
            .any(|e| br.iter().any(|f| *e == *f || [e[1], e[0]] == *f))
}

pub(super) fn simplify(
    vertices: &mut [Vertex],
    faces: &mut Vec<[u32; 3]>,
    clusters: &mut [Cluster],
    origin: [f32; 3],
    tolerance: f32,
) {
    let mut incident = vec![Vec::new(); vertices.len()];
    let mut original_normals = Vec::with_capacity(faces.len());
    for (i, &f) in faces.iter().enumerate() {
        for v in f {
            incident[v as usize].push(i);
        }
        let [a, b, c] = f.map(|v| vertices[v as usize].position);
        original_normals.push(normalize(cross(sub(b, a), sub(c, a))));
    }
    let limit = f64::from(tolerance).powi(2);
    for block in [2, 4, 8, 16, 32] {
        let mut edges = Vec::new();
        for &f in faces.iter() {
            if f == REMOVED {
                continue;
            }
            for i in 0..3 {
                let a = f[i];
                let b = f[(i + 1) % 3];
                // A closed oriented mesh contributes each edge once in
                // either direction. Open/non-manifold rings are rejected.
                if a < b && clusters[a as usize].can_pair(&clusters[b as usize], block) {
                    let d = sub(vertices[a as usize].position, vertices[b as usize].position);
                    edges.push((dot(d, d), a, b));
                }
            }
        }
        edges.sort_unstable_by(|a, b| a.0.total_cmp(&b.0).then(a.1.cmp(&b.1)).then(a.2.cmp(&b.2)));
        for (_, a, b) in edges {
            let (u, v) = (a as usize, b as usize);
            if incident[u].is_empty()
                || incident[v].is_empty()
                || !incident[u].iter().any(|&i| faces[i].contains(&b))
            {
                continue;
            }
            let (va, vb) = (vertices[u], vertices[v]);
            if va.position == vb.position || dot(va.normal, vb.normal) < 0.8 {
                continue;
            }
            let qef = clusters[u].qef.merge(clusters[v].qef);
            let fit = qef.fit_segment(va.position, vb.position, origin);
            if !fit.rms_squared.is_finite() || fit.rms_squared > limit {
                continue;
            }
            let (Some(ar), Some(br)) = (ring(a, &incident[u], faces), ring(b, &incident[v], faces))
            else {
                continue;
            };
            if !link_condition(a, b, &ar, &br) {
                continue;
            }
            // Reject zero-area or flipped neighbors. Compare against the
            // original normal so repeated contractions cannot slowly flip one.
            let invalid = incident[u].iter().chain(&incident[v]).any(|&i| {
                let f = faces[i];
                if f.contains(&a) && f.contains(&b) {
                    return false;
                }
                let [p, q, r] = f.map(|j| {
                    if j == a || j == b {
                        fit.position
                    } else {
                        vertices[j as usize].position
                    }
                });
                let n = cross(sub(q, p), sub(r, p));
                dot(n, original_normals[i]) <= 0.1 * dot(n, n).sqrt().max(1.0e-12)
            });
            if invalid {
                continue;
            }
            for i in std::mem::take(&mut incident[v]) {
                let f = &mut faces[i];
                if f.contains(&a) {
                    // Remove the two incident triangles from all three rings.
                    for j in *f {
                        if j != b {
                            incident[j as usize].retain(|&k| k != i);
                        }
                    }
                    *f = REMOVED;
                } else {
                    *f.iter_mut().find(|j| **j == b).unwrap() = a;
                    incident[u].push(i);
                }
            }
            vertices[u] = Vertex {
                position: fit.position,
                normal: normalize(std::array::from_fn(|i| {
                    va.normal[i] * (1.0 - fit.t) + vb.normal[i] * fit.t
                })),
            };
            clusters[u].qef = qef;
        }
    }
    faces.retain(|f| *f != REMOVED);
}

#[cfg(test)]
mod tests {
    use super::{Qef, link_condition, ring};

    #[test]
    fn fits_a_plane_and_prefers_midpoint_along_it() {
        let mut q = Qef::default();
        let o = [10.0, 20.0, 30.0];
        q.add_plane(o, [0.0, 0.0, 1.0], o);
        let flat = q.fit_segment(o, [12.0, 20.0, 30.0], o);
        assert_eq!(flat.position, [11.0, 20.0, 30.0]);
        assert_eq!(flat.rms_squared, 0.0);
        let across = q.fit_segment([10.0, 20.0, 29.0], [10.0, 20.0, 31.0], o);
        assert_eq!(across.position, o);
    }

    #[test]
    fn rejects_a_tetrahedron_edge_and_an_open_ring() {
        let fs = [[0, 2, 1], [0, 1, 3], [0, 3, 2], [1, 2, 3]];
        let a = ring(0, &[0, 1, 2], &fs).unwrap();
        let b = ring(1, &[0, 1, 3], &fs).unwrap();
        assert!(!link_condition(0, 1, &a, &b));
        assert!(ring(0, &[0, 1], &fs).is_none());
    }
}
