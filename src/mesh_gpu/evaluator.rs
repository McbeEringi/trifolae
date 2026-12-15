#[cfg(not(target_arch = "wasm32"))]
use std::sync::mpsc;

use wgpu::util::DeviceExt;

use super::{RootSegment, Vertex};

const ROOT_REFINEMENT_STEPS: usize = 12;
const SURFACE_PROJECTION_STEPS: usize = 8;

const BATCH_CAPACITY: usize = 65_536;

struct GpuSdfCore {
    device: wgpu::Device,
    queue: wgpu::Queue,
    pipeline: wgpu::ComputePipeline,
    bind_group_layout: wgpu::BindGroupLayout,
    #[cfg(not(target_arch = "wasm32"))]
    poll_requests: mpsc::Sender<PollRequest>,
}

#[cfg(not(target_arch = "wasm32"))]
struct PollRequest {
    submission: wgpu::SubmissionIndex,
    completion: async_channel::Sender<Result<(), String>>,
}

#[cfg(not(target_arch = "wasm32"))]
fn start_polling(device: wgpu::Device) -> Result<mpsc::Sender<PollRequest>, String> {
    let (sender, receiver) = mpsc::channel::<PollRequest>();
    // The native backend needs a thread to drive mapping callbacks. All slots
    // share the poller, and dropping the evaluator closes the request channel.
    std::thread::Builder::new()
        .name("mesh-gpu-poll".into())
        .spawn(move || {
            while let Ok(request) = receiver.recv() {
                let result = device.poll(wgpu::PollType::Wait {
                    submission_index: Some(request.submission),
                    timeout: None,
                });
                if let Err(error) = result {
                    let _ = request
                        .completion
                        .try_send(Err(format!("GPU SDF評価の完了待ちに失敗しました: {error}")));
                }
            }
        })
        .map_err(|error| format!("GPU完了待ちスレッドを起動できません: {error}"))?;
    Ok(sender)
}

pub(super) struct GpuSdfEvaluator {
    core: std::sync::Arc<GpuSdfCore>,
    bind_group: wgpu::BindGroup,
    point_buffer: wgpu::Buffer,
    value_buffer: wgpu::Buffer,
    readback_buffer: wgpu::Buffer,
    params_buffer: wgpu::Buffer,
}

struct ReadbackMapping<'a>(&'a wgpu::Buffer);

impl Drop for ReadbackMapping<'_> {
    fn drop(&mut self) {
        self.0.unmap();
    }
}

impl GpuSdfEvaluator {
    pub(super) async fn new(scene_functions: &str) -> Result<Self, String> {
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
        #[cfg(target_arch = "wasm32")]
        let validation = device.push_error_scope(wgpu::ErrorFilter::Validation);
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
        #[cfg(target_arch = "wasm32")]
        if let Some(error) = validation.pop().await {
            return Err(format!("メッシュ評価用シェーダーを作成できません: {error}"));
        }

        #[cfg(not(target_arch = "wasm32"))]
        let poll_requests = start_polling(device.clone())?;
        Ok(Self::with_core(std::sync::Arc::new(GpuSdfCore {
            device,
            queue,
            pipeline,
            bind_group_layout,
            #[cfg(not(target_arch = "wasm32"))]
            poll_requests,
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

    #[cfg(not(target_arch = "wasm32"))]
    pub(super) fn new_slot(&self) -> Self {
        Self::with_core(self.core.clone())
    }

    pub(super) async fn evaluate(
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
            let values = self
                .run_batch(&packed, batch.len(), u32::from(gradients), 0, 0.0, 1)
                .await?;
            for value in values.chunks_exact(16) {
                output.push(decode_vec4(value));
            }
        }
        Ok(output)
    }

    pub(super) async fn refine_roots(
        &mut self,
        roots: &[RootSegment],
    ) -> Result<Vec<([f32; 3], [f32; 3])>, String> {
        let max_records = BATCH_CAPACITY / 2;
        let mut output = Vec::with_capacity(roots.len());
        for batch in roots.chunks(max_records) {
            let mut packed = Vec::with_capacity(batch.len() * 32);
            for root in batch {
                append_vec4(&mut packed, [root.lo[0], root.lo[1], root.lo[2], root.d_lo]);
                append_vec4(&mut packed, [root.hi[0], root.hi[1], root.hi[2], 0.0]);
            }
            let values = self
                .run_batch(
                    &packed,
                    batch.len(),
                    2,
                    ROOT_REFINEMENT_STEPS as u32,
                    0.0,
                    2,
                )
                .await?;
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

    pub(super) async fn project_vertices(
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
            let values = self
                .run_batch(
                    &packed,
                    vertex_batch.len(),
                    3,
                    SURFACE_PROJECTION_STEPS as u32,
                    step_limit,
                    2,
                )
                .await?;
            for (vertex, value) in vertices[start..end].iter_mut().zip(values.chunks_exact(32)) {
                let position = decode_vec4(&value[..16]);
                let normal = decode_vec4(&value[16..32]);
                vertex.position = [position[0], position[1], position[2]];
                vertex.normal = [normal[0], normal[1], normal[2]];
            }
        }
        Ok(())
    }

    async fn run_batch(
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
        let submission = self.core.queue.submit([encoder.finish()]);

        let slice = self.readback_buffer.slice(..output_size as u64);
        let (sender, receiver) = async_channel::bounded(1);
        #[cfg(not(target_arch = "wasm32"))]
        let completion = sender.clone();
        slice.map_async(wgpu::MapMode::Read, move |result| {
            let _ = sender.try_send(
                result.map_err(|error| format!("GPU SDF評価結果をマップできません: {error}")),
            );
        });
        let _mapping = ReadbackMapping(&self.readback_buffer);
        #[cfg(not(target_arch = "wasm32"))]
        self.core
            .poll_requests
            .send(PollRequest {
                submission,
                completion,
            })
            .map_err(|_| "GPU完了待ちスレッドは終了しました".to_owned())?;
        #[cfg(target_arch = "wasm32")]
        let _ = submission;
        receiver
            .recv()
            .await
            .map_err(|error| format!("GPU SDF評価を読み戻せません: {error}"))??;

        let mapped = slice
            .get_mapped_range()
            .map_err(|error| format!("GPU SDF評価結果を取得できません: {error}"))?;
        Ok(mapped.to_vec())
    }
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
