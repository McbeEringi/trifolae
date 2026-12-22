export function createScenePipelineContext(device, format, resolution, glyphView) {
  const visibility = GPUShaderStage.FRAGMENT;
  const layout = device.createBindGroupLayout({
    label: "SDF uniforms and coordinate glyph atlas",
    entries: [
      { binding: 0, visibility, buffer: { type: "uniform" } },
      { binding: 1, visibility, texture: { sampleType: "float" } },
      { binding: 2, visibility, sampler: { type: "filtering" } },
    ],
  });
  const sampler = device.createSampler({ magFilter: "linear", minFilter: "linear" });
  const bindings = device.createBindGroup({
    label: "SDF scene bindings",
    layout,
    entries: [
      { binding: 0, resource: { buffer: resolution } },
      { binding: 1, resource: glyphView },
      { binding: 2, resource: sampler },
    ],
  });
  const pipelineLayout = device.createPipelineLayout({ bindGroupLayouts: [layout] });
  return { device, format, bindings, pipelineLayout };
}

export async function createScenePipeline({ device, format, pipelineLayout }, code) {
  device.pushErrorScope("validation");
  const module = device.createShaderModule({ label: "SDF scene shader", code });
  const error = await device.popErrorScope();
  if (error) throw error;

  return device.createRenderPipelineAsync({
    label: "SDF fullscreen pipeline",
    layout: pipelineLayout,
    vertex: { module, entryPoint: "vs_main" },
    fragment: { module, entryPoint: "fs_main", targets: [{ format }] },
  });
}

export function drawScene({ device, bindings }, pipeline, view) {
  const encoder = device.createCommandEncoder({ label: "SDF scene frame" });
  const pass = encoder.beginRenderPass({
    label: "ray-marched SDF",
    colorAttachments: [{ view, clearValue: [0, 0, 0, 1], loadOp: "clear", storeOp: "store" }],
  });
  pass.setPipeline(pipeline);
  pass.setBindGroup(0, bindings);
  pass.draw(3);
  pass.end();
  device.queue.submit([encoder.finish()]);
}
