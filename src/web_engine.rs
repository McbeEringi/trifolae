// The native application and the browser compile the same scene and shader.
mod rhai_scene;
#[allow(dead_code)] // Also provides the native mesh bounds and Lipschitz helpers.
mod scene;
#[allow(dead_code)] // Also composes native presentation and mesh shaders.
mod shader;

#[cfg(target_arch = "wasm32")]
use wasm_bindgen::prelude::*;

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub struct CompiledScene {
    shader: String,
    bounds: [f32; 6],
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
impl CompiledScene {
    pub fn take_shader(&mut self) -> String {
        std::mem::take(&mut self.shader)
    }

    pub fn bounds(&self) -> Vec<f32> {
        self.bounds.to_vec()
    }
}

#[cfg_attr(target_arch = "wasm32", wasm_bindgen)]
pub fn compile(source: &str) -> Result<CompiledScene, String> {
    let scene = rhai_scene::compile(source)?;
    let (min, max) = scene.bounds();
    if !min.iter().chain(&max).all(|bound| bound.is_finite()) {
        return Err("シーンの寸法が有限ではありません".to_owned());
    }
    let functions = scene.wgsl();
    Ok(CompiledScene {
        shader: shader::compose(&functions, &functions)?,
        bounds: [min[0], min[1], min[2], max[0], max[1], max[2]],
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn compiles_rhai_and_composes_the_preview_shader() {
        let mut output = compile("sphere(3).move([1, 2, 3]);").unwrap();
        assert_eq!(output.bounds(), [-2.0, -1.0, 0.0, 4.0, 5.0, 6.0]);
        let shader = output.take_shader();
        assert!(shader.contains("fn vs_main("));
        assert!(shader.contains("fn fs_main("));
    }

    #[test]
    fn reports_script_errors() {
        let error = compile("sphere(").err().unwrap();
        assert!(error.starts_with("Rhai:"));
    }
}
