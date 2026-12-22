use wasm_bindgen::prelude::*;

#[wasm_bindgen(raw_module = "../scene-pipeline.js")]
extern "C" {
    #[derive(Clone)]
    pub(crate) type ScenePipeline;

    #[derive(Clone)]
    pub(crate) type ScenePipelineContext;

    #[wasm_bindgen(catch, js_name = createScenePipelineContext)]
    fn new_context(
        device: &wgpu::webgpu::GpuDevice,
        format: &str,
        resolution: &wgpu::webgpu::GpuBuffer,
        glyph_view: &wgpu::webgpu::GpuTextureView,
    ) -> Result<ScenePipelineContext, JsValue>;

    #[wasm_bindgen(catch, js_name = createScenePipeline)]
    async fn create_pipeline(
        context: &ScenePipelineContext,
        source: &str,
    ) -> Result<ScenePipeline, JsValue>;

    #[wasm_bindgen(js_name = drawScene)]
    fn draw_scene(
        context: &ScenePipelineContext,
        pipeline: &ScenePipeline,
        view: &wgpu::webgpu::GpuTextureView,
    );
}

impl ScenePipelineContext {
    pub(crate) fn new(
        device: &wgpu::Device,
        format: wgpu::TextureFormat,
        resolution: &wgpu::Buffer,
        glyph_view: &wgpu::TextureView,
    ) -> Result<Self, String> {
        let format = match format {
            wgpu::TextureFormat::Bgra8UnormSrgb => "bgra8unorm-srgb",
            wgpu::TextureFormat::Rgba8UnormSrgb => "rgba8unorm-srgb",
            _ => return Err(format!("未対応のWebGPU描画形式: {format:?}")),
        };
        new_context(
            device.as_webgpu().expect("browser WebGPU device"),
            format,
            resolution.as_webgpu().expect("browser WebGPU buffer"),
            glyph_view.as_webgpu().expect("browser WebGPU atlas view"),
        )
        .map_err(error_message)
    }

    pub(crate) async fn create(&self, source: &str) -> Result<ScenePipeline, String> {
        create_pipeline(self, source).await.map_err(error_message)
    }

    pub(crate) fn draw(&self, pipeline: &ScenePipeline, view: &wgpu::TextureView) {
        draw_scene(
            self,
            pipeline,
            view.as_webgpu().expect("browser WebGPU color view"),
        );
    }
}

fn error_message(error: JsValue) -> String {
    js_sys::Reflect::get(&error, &JsValue::from_str("message"))
        .ok()
        .and_then(|message| message.as_string())
        .or_else(|| error.as_string())
        .unwrap_or_else(|| format!("{error:?}"))
}
