const FOCAL_SCALE = 1 / Math.tan(55 * Math.PI / 360);
const clamp = (value, min, max) => Math.max(min, Math.min(max, value));

function smoothstep(start, end, value) {
  const t = clamp((value - start) / (end - start), 0, 1);
  return t * t * (3 - 2 * t);
}

function createGlyphAtlas(device) {
  const canvas = document.createElement("canvas");
  canvas.width = 576;
  canvas.height = 40;
  const ctx = canvas.getContext("2d");
  ctx.font = "28px monospace";
  ctx.textAlign = "center";
  ctx.textBaseline = "alphabetic";
  [..."0123456789-."].forEach((character, i) => ctx.fillText(character, i * 32 + 16, 30));
  const pixels = ctx.getImageData(0, 0, canvas.width, canvas.height).data;
  const alpha = new Uint8Array(canvas.width * canvas.height);
  for (let i = 0; i < alpha.length; i++) alpha[i] = pixels[4 * i + 3];
  const texture = device.createTexture({
    size: [canvas.width, canvas.height],
    format: "r8unorm",
    usage: GPUTextureUsage.TEXTURE_BINDING | GPUTextureUsage.COPY_DST,
  });
  device.queue.writeTexture(
    { texture }, alpha, { bytesPerRow: canvas.width }, [canvas.width, canvas.height],
  );
  return texture;
}

export async function createPreview(canvas, onDeviceLost) {
  const gpu = navigator.gpu;
  if (!gpu) throw new Error("WebGPU 対応のブラウザが必要です。");
  const adapter = await gpu.requestAdapter();
  if (!adapter) throw new Error("WebGPU アダプターを取得できません。");
  const device = await adapter.requestDevice();
  const context = canvas.getContext("webgpu");
  if (!context) throw new Error("WebGPU の描画先を確保できません。");
  const format = gpu.getPreferredCanvasFormat();
  const viewFormat = `${format}-srgb`;
  context.configure({ device, format, viewFormats: [viewFormat], alphaMode: "opaque" });

  const uniform = device.createBuffer({
    size: 112,
    usage: GPUBufferUsage.UNIFORM | GPUBufferUsage.COPY_DST,
  });
  const atlas = createGlyphAtlas(device);
  const layout = device.createBindGroupLayout({
    entries: [
      { binding: 0, visibility: GPUShaderStage.FRAGMENT, buffer: { type: "uniform" } },
      { binding: 1, visibility: GPUShaderStage.FRAGMENT, texture: { sampleType: "float" } },
      { binding: 2, visibility: GPUShaderStage.FRAGMENT, sampler: { type: "filtering" } },
    ],
  });
  const bindings = device.createBindGroup({
    layout,
    entries: [
      { binding: 0, resource: { buffer: uniform } },
      { binding: 1, resource: atlas.createView() },
      { binding: 2, resource: device.createSampler({ minFilter: "linear", magFilter: "linear" }) },
    ],
  });
  const pipelineLayout = device.createPipelineLayout({ bindGroupLayouts: [layout] });

  let pipeline;
  let bounds;
  let target = [0, 0, 0];
  let yaw = Math.PI / 4;
  let pitch = 0.35;
  let distance = 80;
  let frame = 0;
  let lost = false;

  function draw() {
    frame = 0;
    if (!pipeline || lost || canvas.clientWidth === 0 || canvas.clientHeight === 0) return;
    const ratio = Math.min(window.devicePixelRatio || 1, 2);
    const limit = device.limits.maxTextureDimension2D;
    const width = clamp(Math.round(canvas.clientWidth * ratio), 1, limit);
    const height = clamp(Math.round(canvas.clientHeight * ratio), 1, limit);
    if (canvas.width !== width) canvas.width = width;
    if (canvas.height !== height) canvas.height = height;

    const spacing = Math.max(0.01, 2 * distance * 64 / (FOCAL_SCALE * height));
    const decade = 10 ** Math.floor(Math.log10(spacing));
    const scale = spacing / decade;
    const [label, nextLabel, labelBlend] = scale < 2
      ? [decade, decade * 2, smoothstep(1.2, 1.8, scale)]
      : [decade * 2, decade * 10, smoothstep(2.6, 4, scale)];
    device.queue.writeBuffer(uniform, 0, new Float32Array([
      width, height, yaw, pitch,
      distance, FOCAL_SCALE, 0, 1,
      decade, Math.max(distance * 2.5, decade * 8), label, smoothstep(1.4, 4, scale),
      labelBlend, decade * 10, nextLabel, 1,
      ...target, distance / FOCAL_SCALE,
      0, 0.026, 0.035, 0.049,
      width, height, 0, 0,
    ]));

    const encoder = device.createCommandEncoder();
    const pass = encoder.beginRenderPass({
      colorAttachments: [{
        view: context.getCurrentTexture().createView({ format: viewFormat }),
        loadOp: "clear",
        storeOp: "store",
        clearValue: [0, 0, 0, 1],
      }],
    });
    pass.setPipeline(pipeline);
    pass.setBindGroup(0, bindings);
    pass.draw(3);
    pass.end();
    device.queue.submit([encoder.finish()]);
  }

  function invalidate() {
    if (!lost && !frame) frame = requestAnimationFrame(draw);
  }

  function fit() {
    if (!bounds) return;
    const extents = [0, 1, 2].map(i => bounds[i + 3] - bounds[i]);
    target = [0, 1, 2].map(i => bounds[i] + extents[i] / 2);
    const radius = Math.max(0.5, Math.hypot(...extents) / 2);
    const aspect = canvas.clientWidth / Math.max(canvas.clientHeight, 1);
    yaw = Math.PI / 4;
    pitch = 0.35;
    distance = radius * (1 + FOCAL_SCALE / clamp(aspect, 0.05, 1));
    invalidate();
  }

  const pointers = new Map();
  let touchStart;
  canvas.addEventListener("pointerdown", event => {
    const touch = event.pointerType === "touch";
    if (!touch && event.button !== 0) return;
    if (pointers.size >= 2) return;
    if (pointers.size === 1 && (!touch || !pointers.values().next().value.touch)) return;
    pointers.set(event.pointerId, { x: event.clientX, y: event.clientY, touch });
    if (pointers.size === 2) {
      const [first, second] = pointers.values();
      touchStart = {
        x: (first.x + second.x) / 2,
        y: (first.y + second.y) / 2,
        span: Math.max(Math.hypot(first.x - second.x, first.y - second.y), 4),
        distance,
        target,
      };
    }
    canvas.setPointerCapture(event.pointerId);
  });
  canvas.addEventListener("pointermove", event => {
    const previous = pointers.get(event.pointerId);
    if (!previous) return;
    const { clientX: x, clientY: y } = event;
    const dx = x - previous.x;
    const dy = y - previous.y;
    if (dx === 0 && dy === 0) return;
    pointers.set(event.pointerId, { x, y, touch: previous.touch });

    if (touchStart) {
      const [first, second] = pointers.values();
      const span = Math.max(Math.hypot(first.x - second.x, first.y - second.y), 4);
      const panX = (first.x + second.x) / 2 - touchStart.x;
      const panY = (first.y + second.y) / 2 - touchStart.y;
      const pixelScale = 2 * touchStart.distance / (FOCAL_SCALE * Math.max(canvas.clientHeight, 1));
      const right = [-Math.sin(yaw), Math.cos(yaw), 0];
      const up = [-Math.cos(yaw) * Math.sin(pitch), -Math.sin(yaw) * Math.sin(pitch), Math.cos(pitch)];
      target = touchStart.target.map((value, axis) => value + (-right[axis] * panX + up[axis] * panY) * pixelScale);
      distance = clamp(touchStart.distance * touchStart.span / span, 0.01, 1e8);
    } else {
      yaw -= dx * 0.008;
      pitch = clamp(pitch + dy * 0.008, -Math.PI / 2, Math.PI / 2);
    }
    invalidate();
  });
  const releasePointer = event => {
    if (pointers.delete(event.pointerId)) touchStart = undefined;
  };
  for (const type of ["pointerup", "pointercancel", "lostpointercapture"]) {
    canvas.addEventListener(type, releasePointer);
  }
  canvas.addEventListener("wheel", event => {
    event.preventDefault();
    const unit = event.deltaMode === 1 ? 16 : event.deltaMode === 2 ? canvas.clientHeight : 1;
    distance = clamp(distance * Math.exp(clamp(event.deltaY * unit * 0.001, -1, 1)), 0.01, 1e8);
    invalidate();
  }, { passive: false });
  new ResizeObserver(invalidate).observe(canvas);
  window.addEventListener("resize", invalidate);
  device.lost.then(({ message }) => {
    lost = true;
    onDeviceLost(message || "WebGPU デバイスが切断されました。");
  });

  return {
    async prepare(source) {
      const module = device.createShaderModule({ code: source });
      const { messages } = await module.getCompilationInfo();
      const errors = messages.filter(message => message.type === "error");
      if (errors.length) throw new Error(errors.map(error => error.message).join("\n"));
      return device.createRenderPipelineAsync({
        layout: pipelineLayout,
        vertex: { module, entryPoint: "vs_main" },
        fragment: { module, entryPoint: "fs_main", targets: [{ format: viewFormat }] },
      });
    },
    show(prepared, nextBounds, fitCamera) {
      pipeline = prepared;
      bounds = nextBounds;
      if (fitCamera) fit();
      invalidate();
    },
    fit,
  };
}
