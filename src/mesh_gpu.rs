//! GPU-backed SDF sampling used by mesh export.

use std::io::{Seek, SeekFrom, Write};
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    mpsc,
};

use wgpu::util::DeviceExt;

use crate::scene::Scene;

mod simplify;

const BATCH_CAPACITY: usize = 65_536;

struct GpuSdfCore {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    bind_group_layout: wgpu::BindGroupLayout,
}

pub(crate) struct GpuSdfEvaluator {
    core: std::sync::Arc<GpuSdfCore>,
    bind_group: wgpu::BindGroup,
    point_buffer: wgpu::Buffer,
    value_buffer: wgpu::Buffer,
    readback_buffer: wgpu::Buffer,
    params_buffer: wgpu::Buffer,
}

impl GpuSdfEvaluator {
    pub(crate) async fn new(scene_functions: &str) -> Result<Self, String> {
        let instance = wgpu::Instance::default();
        let adapter = instance
            .request_adapter(&wgpu::RequestAdapterOptions {
                power_preference: wgpu::PowerPreference::HighPerformance,
                ..Default::default()
            })
            .await
            .map_err(|error| format!("GPUアダプターを取得できません: {error}"))?;
        let (device, queue) = adapter
            .request_device(&wgpu::DeviceDescriptor::default())
            .await
            .map_err(|error| format!("GPUデバイスを作成できません: {error}"))?;

        let source = crate::shader::mesh_evaluator(scene_functions)?;
        let module = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("mesh SDF evaluator"),
            source: wgpu::ShaderSource::Wgsl(source.into()),
        });
        let bind_group_layout = device.create_bind_group_layout(&wgpu::BindGroupLayoutDescriptor {
            label: Some("mesh SDF evaluator bindings"),
            entries: &[
                storage_layout_entry(0, true),
                storage_layout_entry(1, false),
                wgpu::BindGroupLayoutEntry {
                    binding: 2,
                    visibility: wgpu::ShaderStages::COMPUTE,
                    ty: wgpu::BindingType::Buffer {
                        ty: wgpu::BufferBindingType::Uniform,
                        has_dynamic_offset: false,
                        min_binding_size: None,
                    },
                    count: None,
                },
            ],
        });
        let pipeline_layout = device.create_pipeline_layout(&wgpu::PipelineLayoutDescriptor {
            label: Some("mesh SDF evaluator pipeline layout"),
            bind_group_layouts: &[Some(&bind_group_layout)],
            immediate_size: 0,
        });
        let pipeline = device.create_compute_pipeline(&wgpu::ComputePipelineDescriptor {
            label: Some("mesh SDF evaluator pipeline"),
            layout: Some(&pipeline_layout),
            module: &module,
            entry_point: Some("eval_sdf"),
            compilation_options: Default::default(),
            cache: None,
        });

        Ok(Self::with_core(std::sync::Arc::new(GpuSdfCore {
            device,
            queue,
            pipeline,
            bind_group_layout,
        })))
    }

    fn with_core(core: std::sync::Arc<GpuSdfCore>) -> Self {
        let buffer_size = (BATCH_CAPACITY * 16) as u64;
        let point_buffer = core.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh SDF sample points"),
            size: buffer_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_DST,
            mapped_at_creation: false,
        });
        let value_buffer = core.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh SDF sample values"),
            size: buffer_size,
            usage: wgpu::BufferUsages::STORAGE | wgpu::BufferUsages::COPY_SRC,
            mapped_at_creation: false,
        });
        let readback_buffer = core.device.create_buffer(&wgpu::BufferDescriptor {
            label: Some("mesh SDF sample readback"),
            size: buffer_size,
            usage: wgpu::BufferUsages::COPY_DST | wgpu::BufferUsages::MAP_READ,
            mapped_at_creation: false,
        });
        let params_buffer = core
            .device
            .create_buffer_init(&wgpu::util::BufferInitDescriptor {
                label: Some("mesh SDF sample parameters"),
                contents: &[0; 16],
                usage: wgpu::BufferUsages::UNIFORM | wgpu::BufferUsages::COPY_DST,
            });
        let bind_group = core.device.create_bind_group(&wgpu::BindGroupDescriptor {
            label: Some("mesh SDF evaluator bindings"),
            layout: &core.bind_group_layout,
            entries: &[
                wgpu::BindGroupEntry {
                    binding: 0,
                    resource: point_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 1,
                    resource: value_buffer.as_entire_binding(),
                },
                wgpu::BindGroupEntry {
                    binding: 2,
                    resource: params_buffer.as_entire_binding(),
                },
            ],
        });

        Self {
            core,
            bind_group,
            point_buffer,
            value_buffer,
            readback_buffer,
            params_buffer,
        }
    }

    fn new_slot(&self) -> Self {
        Self::with_core(self.core.clone())
    }

    pub(crate) fn evaluate(
        &mut self,
        points: &[[f32; 3]],
        gradients: bool,
    ) -> Result<Vec<[f32; 4]>, String> {
        if points.is_empty() {
            return Ok(Vec::new());
        }
        let mut output = Vec::with_capacity(points.len());
        for batch in points.chunks(BATCH_CAPACITY) {
            let mut packed = Vec::with_capacity(batch.len() * 16);
            for point in batch {
                append_vec4(&mut packed, [point[0], point[1], point[2], 0.0]);
            }
            let values = self.run_batch(&packed, batch.len(), u32::from(gradients), 0, 0.0, 1)?;
            for value in values.chunks_exact(16) {
                output.push(decode_vec4(value));
            }
        }
        Ok(output)
    }

    fn refine_roots(&mut self, roots: &[RootSegment]) -> Result<Vec<([f32; 3], [f32; 3])>, String> {
        let max_records = BATCH_CAPACITY / 2;
        let mut output = Vec::with_capacity(roots.len());
        for batch in roots.chunks(max_records) {
            let mut packed = Vec::with_capacity(batch.len() * 32);
            for root in batch {
                append_vec4(&mut packed, [root.lo[0], root.lo[1], root.lo[2], root.d_lo]);
                append_vec4(&mut packed, [root.hi[0], root.hi[1], root.hi[2], 0.0]);
            }
            let values = self.run_batch(
                &packed,
                batch.len(),
                2,
                ROOT_REFINEMENT_STEPS as u32,
                0.0,
                2,
            )?;
            for value in values.chunks_exact(32) {
                let position = decode_vec4(&value[..16]);
                let normal = decode_vec4(&value[16..32]);
                output.push((
                    [position[0], position[1], position[2]],
                    [normal[0], normal[1], normal[2]],
                ));
            }
        }
        Ok(output)
    }

    fn project_vertices(
        &mut self,
        vertices: &mut [Vertex],
        bounds: &[([f32; 3], [f32; 3])],
        step_limit: f32,
    ) -> Result<(), String> {
        debug_assert_eq!(vertices.len(), bounds.len());
        let max_records = BATCH_CAPACITY / 3;
        for start in (0..vertices.len()).step_by(max_records) {
            let end = (start + max_records).min(vertices.len());
            let vertex_batch = &vertices[start..end];
            let bounds_batch = &bounds[start..end];
            let mut packed = Vec::with_capacity(vertex_batch.len() * 48);
            for (vertex, (lower, upper)) in vertex_batch.iter().zip(bounds_batch) {
                append_vec4(
                    &mut packed,
                    [
                        vertex.position[0],
                        vertex.position[1],
                        vertex.position[2],
                        0.0,
                    ],
                );
                append_vec4(&mut packed, [lower[0], lower[1], lower[2], 0.0]);
                append_vec4(&mut packed, [upper[0], upper[1], upper[2], 0.0]);
            }
            let values = self.run_batch(
                &packed,
                vertex_batch.len(),
                3,
                SURFACE_PROJECTION_STEPS as u32,
                step_limit,
                2,
            )?;
            for (vertex, value) in vertices[start..end].iter_mut().zip(values.chunks_exact(32)) {
                let position = decode_vec4(&value[..16]);
                let normal = decode_vec4(&value[16..32]);
                vertex.position = [position[0], position[1], position[2]];
                vertex.normal = [normal[0], normal[1], normal[2]];
            }
        }
        Ok(())
    }

    fn run_batch(
        &mut self,
        packed_input: &[u8],
        count: usize,
        operation: u32,
        iterations: u32,
        step_limit: f32,
        output_vec4_per_record: usize,
    ) -> Result<Vec<u8>, String> {
        if count == 0 {
            return Ok(Vec::new());
        }
        let output_size = count
            .checked_mul(output_vec4_per_record)
            .and_then(|value| value.checked_mul(16))
            .ok_or_else(|| "GPU SDF評価バッファのサイズが大きすぎます".to_owned())?;
        let max_size = (BATCH_CAPACITY * 16) as u64;
        if packed_input.len() as u64 > max_size || output_size as u64 > max_size {
            return Err("GPU SDF評価バッチがバッファ容量を超えています".into());
        }
        self.core
            .queue
            .write_buffer(&self.point_buffer, 0, packed_input);
        let mut params = [0_u8; 16];
        params[0..4].copy_from_slice(&(count as u32).to_ne_bytes());
        params[4..8].copy_from_slice(&operation.to_ne_bytes());
        params[8..12].copy_from_slice(&iterations.to_ne_bytes());
        params[12..16].copy_from_slice(&step_limit.to_ne_bytes());
        self.core
            .queue
            .write_buffer(&self.params_buffer, 0, &params);

        let mut encoder =
            self.core
                .device
                .create_command_encoder(&wgpu::CommandEncoderDescriptor {
                    label: Some("mesh SDF batch commands"),
                });
        {
            let mut pass = encoder.begin_compute_pass(&wgpu::ComputePassDescriptor {
                label: Some("mesh SDF batch pass"),
                timestamp_writes: None,
            });
            pass.set_pipeline(&self.core.pipeline);
            pass.set_bind_group(0, &self.bind_group, &[]);
            pass.dispatch_workgroups(count.div_ceil(64) as u32, 1, 1);
        }
        encoder.copy_buffer_to_buffer(
            &self.value_buffer,
            0,
            &self.readback_buffer,
            0,
            output_size as u64,
        );
        self.core.queue.submit([encoder.finish()]);

        let slice = self.readback_buffer.slice(..output_size as u64);
        let (sender, receiver) = mpsc::channel();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.send(result);
        });
        self.core
            .device
            .poll(wgpu::PollType::wait_indefinitely())
            .map_err(|error| format!("GPU SDF評価の完了待ちに失敗しました: {error}"))?;
        receiver
            .recv()
            .map_err(|error| format!("GPU SDF評価を読み戻せません: {error}"))?
            .map_err(|error| format!("GPU SDF評価結果をマップできません: {error}"))?;

        let mapped = slice
            .get_mapped_range()
            .map_err(|error| format!("GPU SDF評価結果を取得できません: {error}"))?;
        let output = mapped.to_vec();
        drop(mapped);
        self.readback_buffer.unmap();
        Ok(output)
    }
}

const TILE_CELLS: usize = 32;
const ROOT_REFINEMENT_STEPS: usize = 12;
const SURFACE_PROJECTION_STEPS: usize = 8;
const MAX_GPU_EVALUATORS: usize = 8;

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

pub(crate) fn export_stl<W: Write + Seek>(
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
    })?;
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

pub(crate) fn export_obj<W: Write>(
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
    })?;
    if faces == 0 {
        return Err("等値面が見つかりませんでした".into());
    }
    writer.flush().map_err(io_error)?;
    Ok((vertices, faces))
}

fn generate_mesh(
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
    let mut sdf = pollster::block_on(GpuSdfEvaluator::new(&scene_functions))?;
    let regions = classify_regions(
        &mut sdf,
        minimum,
        spacing,
        steps,
        lipschitz,
        simplify_mm > 0.0,
    )?;
    if regions.is_empty() {
        return Err("等値面が見つかりませんでした".into());
    }
    progress(0.05);
    let worker_count = std::thread::available_parallelism()
        .map_or(1, usize::from)
        .min(MAX_GPU_EVALUATORS)
        .min(regions.len());
    let mut evaluators = Vec::with_capacity(worker_count);
    evaluators.push(sdf);
    while evaluators.len() < worker_count {
        evaluators.push(evaluators[0].new_slot());
    }
    let next_region = AtomicUsize::new(0);
    let cancelled = AtomicBool::new(false);
    let (sender, receiver) = mpsc::sync_channel::<Result<MeshTile, String>>(worker_count * 2);
    let mut completed = 0usize;
    let mut first_error = None;
    std::thread::scope(|scope| {
        let mut handles = Vec::with_capacity(worker_count);
        for mut evaluator in evaluators {
            let sender = sender.clone();
            let regions = &regions;
            let next_region = &next_region;
            let cancelled = &cancelled;
            handles.push(scope.spawn(move || {
                loop {
                    if cancelled.load(Ordering::Relaxed) {
                        break;
                    }
                    let index = next_region.fetch_add(1, Ordering::Relaxed);
                    let Some(&region) = regions.get(index) else {
                        break;
                    };
                    let result =
                        build_tile(&mut evaluator, minimum, spacing, steps, region, simplify_mm);
                    if result.is_err() {
                        cancelled.store(true, Ordering::Relaxed);
                    }
                    if sender.send(result).is_err() {
                        break;
                    }
                }
            }));
        }
        drop(sender);
        while let Ok(result) = receiver.recv() {
            match result {
                Ok(tile) if first_error.is_none() => {
                    if !tile.faces.is_empty()
                        && let Err(error) = emit(&tile)
                    {
                        first_error = Some(error);
                        cancelled.store(true, Ordering::Relaxed);
                    }
                }
                Ok(_) => {}
                Err(error) => {
                    if first_error.is_none() {
                        first_error = Some(error);
                    }
                    cancelled.store(true, Ordering::Relaxed);
                }
            }
            completed += 1;
            progress(0.05 + 0.94 * completed as f32 / regions.len() as f32);
        }
        for handle in handles {
            if handle.join().is_err() && first_error.is_none() {
                first_error = Some("GPUメッシュ生成ワーカーが異常終了しました".into());
            }
        }
    });
    if let Some(error) = first_error {
        return Err(error);
    }
    progress(0.99);
    Ok(())
}

fn classify_regions(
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
        let values = sdf.evaluate(&centers, false)?;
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
fn inset_smooth_corner(
    samples: &[([f32; 3], [f32; 3])],
    position: &mut [f32; 3],
    lower: &mut [f32; 3],
    upper: &mut [f32; 3],
) {
    if !(0..3).all(|axis| position[axis] == lower[axis] || position[axis] == upper[axis]) {
        return;
    }
    let normal = samples[0].1;
    if dot(normal, normal) < 0.99 || !samples.iter().all(|&(_, n)| dot(normal, n) >= 0.98) {
        return;
    }
    let dominant = (1..3).fold(0, |a, b| {
        if normal[a].abs() >= normal[b].abs() {
            a
        } else {
            b
        }
    });
    for axis in 0..3 {
        if axis != dominant {
            let inset = (upper[axis] - lower[axis]) * 0.01;
            lower[axis] += inset;
            upper[axis] -= inset;
            position[axis] = position[axis].clamp(lower[axis], upper[axis]);
        }
    }
}

fn build_tile(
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
        .evaluate(&node_points, false)?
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
    let refined_roots = sdf.refine_roots(&roots)?;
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
    sdf.project_vertices(&mut vertices, &vertex_bounds, min_spacing * 0.5)?;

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
fn feature_bounds(
    samples: &[([f32; 3], [f32; 3])],
    mut lower: [f32; 3],
    mut upper: [f32; 3],
) -> ([f32; 3], [f32; 3]) {
    const NORMAL_COS_MIN: f32 = -0.85;
    const NORMAL_COS_MAX: f32 = 0.65;
    const FEATURE_SLACK: f32 = 0.30;

    let sharp = samples.iter().enumerate().any(|(i, (_, n))| {
        dot(*n, *n) > 0.5
            && samples[..i].iter().any(|(_, m)| {
                // Near-opposite normals alone do not support an intersection
                // line and may describe separate sheets in a thin part.
                dot(*m, *m) > 0.5 && (NORMAL_COS_MIN..NORMAL_COS_MAX).contains(&dot(*m, *n))
            })
    });
    if sharp {
        for i in 0..3 {
            let margin = (upper[i] - lower[i]) * FEATURE_SLACK;
            lower[i] -= margin;
            upper[i] += margin;
        }
    }
    (lower, upper)
}

fn solve_qef(samples: &[([f32; 3], [f32; 3])], lower: [f32; 3], upper: [f32; 3]) -> [f32; 3] {
    let center =
        std::array::from_fn::<_, 3, _>(|i| (f64::from(lower[i]) + f64::from(upper[i])) * 0.5);
    let lo = std::array::from_fn::<_, 3, _>(|i| f64::from(lower[i]) - center[i]);
    let hi = std::array::from_fn::<_, 3, _>(|i| f64::from(upper[i]) - center[i]);
    let dot64 = |a: [f64; 3], b: [f64; 3]| (0..3).map(|i| a[i] * b[i]).sum::<f64>();
    let mut matrix = [[0.0_f64; 4]; 3];
    for (point, normal) in samples {
        let n = normal.map(f64::from);
        let d = dot64(n, std::array::from_fn(|i| f64::from(point[i]) - center[i]));
        for i in 0..3 {
            for j in 0..3 {
                matrix[i][j] += n[i] * n[j];
            }
            matrix[i][3] += n[i] * d;
        }
    }
    for (i, row) in matrix.iter_mut().enumerate() {
        row[i] += 1.0e-6;
    }

    // Most cells have an interior minimizer. Only search the box boundary
    // when the unconstrained solution lies outside it.
    let unconstrained = solve_3x3(matrix);
    let inside = |v: [f64; 3]| (0..3).all(|i| (lo[i]..=hi[i]).contains(&v[i]));
    let solution = if inside(unconstrained) {
        unconstrained
    } else {
        let mut best = [0.0; 3];
        let mut best_error = f64::INFINITY;
        let mut consider = |v: [f64; 3]| {
            if inside(v) {
                // The additive constant in the QEF is independent of v.
                let error = (0..3)
                    .map(|i| {
                        v[i] * ((0..3).map(|j| matrix[i][j] * v[j]).sum::<f64>()
                            - 2.0 * matrix[i][3])
                    })
                    .sum::<f64>();
                if error < best_error {
                    (best, best_error) = (v, error);
                }
            }
        };
        for i in 0..3 {
            let j = (i + 1) % 3;
            let k = (i + 2) % 3;
            let (a, b, c) = (matrix[j][j], matrix[j][k], matrix[k][k]);
            let determinant = a * c - b * b;
            for bound in [lo[i], hi[i]] {
                let u = matrix[j][3] - matrix[j][i] * bound;
                let w = matrix[k][3] - matrix[k][i] * bound;
                let mut v = [0.0; 3];
                v[i] = bound;
                // Face interior: solve its 2D quadratic without clamping.
                v[j] = (c * u - b * w) / determinant;
                v[k] = (a * w - b * u) / determinant;
                consider(v);

                // Each edge is a 1D solve. Its clamp also covers corners.
                for edge in [lo[j], hi[j]] {
                    v[j] = edge;
                    v[k] = ((w - b * edge) / c).clamp(lo[k], hi[k]);
                    consider(v);
                }
                for edge in [lo[k], hi[k]] {
                    v[j] = ((u - b * edge) / a).clamp(lo[j], hi[j]);
                    v[k] = edge;
                    consider(v);
                }
            }
        }
        best
    };
    std::array::from_fn(|i| (solution[i] + center[i]) as f32)
}

fn solve_3x3(mut matrix: [[f64; 4]; 3]) -> [f64; 3] {
    for column in 0..3 {
        let pivot = (column..3)
            .max_by(|&a, &b| matrix[a][column].abs().total_cmp(&matrix[b][column].abs()))
            .unwrap();
        matrix.swap(column, pivot);
        let divisor = matrix[column][column];
        for j in column..4 {
            matrix[column][j] /= divisor;
        }
        for row in 0..3 {
            if row != column {
                let factor = matrix[row][column];
                for j in column..4 {
                    matrix[row][j] -= factor * matrix[column][j];
                }
            }
        }
    }
    std::array::from_fn(|i| matrix[i][3])
}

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

fn write_stl_triangle<W: Write>(writer: &mut W, triangle: [[f32; 3]; 3]) -> Result<(), String> {
    let normal = normalize(cross(
        sub(triangle[1], triangle[0]),
        sub(triangle[2], triangle[0]),
    ));
    for value in normal.into_iter().chain(triangle.into_iter().flatten()) {
        writer.write_all(&value.to_le_bytes()).map_err(io_error)?;
    }
    writer.write_all(&0_u16.to_le_bytes()).map_err(io_error)
}

fn append_vec4(buffer: &mut Vec<u8>, values: [f32; 4]) {
    for value in values {
        buffer.extend_from_slice(&value.to_ne_bytes());
    }
}

fn decode_vec4(bytes: &[u8]) -> [f32; 4] {
    [
        f32::from_ne_bytes(bytes[0..4].try_into().unwrap()),
        f32::from_ne_bytes(bytes[4..8].try_into().unwrap()),
        f32::from_ne_bytes(bytes[8..12].try_into().unwrap()),
        f32::from_ne_bytes(bytes[12..16].try_into().unwrap()),
    ]
}

fn checked_product(values: [usize; 3], label: &str) -> Result<usize, String> {
    values[0]
        .checked_mul(values[1])
        .and_then(|value| value.checked_mul(values[2]))
        .ok_or_else(|| format!("{label}数が大きすぎます"))
}

fn io_error(error: std::io::Error) -> String {
    error.to_string()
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

fn triangle_area2(a: [f32; 3], b: [f32; 3], c: [f32; 3]) -> f32 {
    let area = cross(sub(b, a), sub(c, a));
    dot(area, area)
}

fn storage_layout_entry(binding: u32, read_only: bool) -> wgpu::BindGroupLayoutEntry {
    wgpu::BindGroupLayoutEntry {
        binding,
        visibility: wgpu::ShaderStages::COMPUTE,
        ty: wgpu::BindingType::Buffer {
            ty: wgpu::BufferBindingType::Storage { read_only },
            has_dynamic_offset: false,
            min_binding_size: None,
        },
        count: None,
    }
}
