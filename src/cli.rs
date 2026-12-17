use std::path::PathBuf;

#[cfg(target_os = "windows")]
use crate::platform;
use crate::{app, capture, io, mesh, rhai_scene, scene, shader, wgpu_util};

fn load_scene(path: &std::path::Path) -> scene::Scene {
    let source = io::read_text(path).expect("read scene");
    rhai_scene::compile(&source).expect("compile scene")
}

#[cfg(feature = "rhai-lsp-definitions")]
fn write_lsp_definitions(path: &std::path::Path) -> std::io::Result<()> {
    use std::any::type_name;

    use crate::scene::{Shape, Shape2};
    use rhai::{Array, Dynamic, EvalAltResult};

    type EvalResult<T> = Result<T, Box<EvalAltResult>>;
    // The current Rhai LSP suggests swizzle getters as standalone functions.
    let mut engine = rhai_scene::engine_with_scene_api();
    // Rhai 1.27 formats the Rust error type as the return type of fallible registrations.
    for (rust, rhai) in [
        (type_name::<EvalResult<Shape>>(), "Sdf3"),
        (type_name::<EvalResult<Shape2>>(), "Sdf2"),
        (type_name::<EvalResult<Array>>(), "array"),
        (type_name::<EvalResult<Dynamic>>(), "?"),
        (type_name::<EvalResult<f64>>(), "float"),
        (type_name::<EvalResult<rhai::INT>>(), "int"),
        (type_name::<EvalResult<bool>>(), "bool"),
        (type_name::<EvalResult<String>>(), "String"),
        (type_name::<EvalResult<()>>(), "()"),
    ] {
        engine.register_type_with_name_raw(rust, rhai);
    }
    let definitions = engine
        .definitions()
        .single_file()
        .replace(" -> EvalAltResult>>;", " -> ?;");
    std::fs::write(path, definitions)
}

pub(crate) fn run() {
    let mut args = std::env::args().skip(1).collect::<Vec<_>>();
    #[cfg(feature = "rhai-lsp-definitions")]
    if args.first().is_some_and(|arg| arg == "--rhai-definitions") {
        let [_, path] = args.as_slice() else {
            eprintln!("usage: trifolae --rhai-definitions <path.d.rhai>");
            std::process::exit(2);
        };
        if let Err(error) = write_lsp_definitions(std::path::Path::new(path)) {
            eprintln!("Rhai 定義を書き出せません: {error}");
            std::process::exit(1);
        }
        return;
    }
    #[cfg(target_os = "windows")]
    if args.iter().any(|arg| {
        matches!(
            arg.as_str(),
            "--export" | "--capture" | "--validate-shader" | "--export-glyph-atlas"
        )
    }) {
        platform::windows::console::attach_parent();
    }
    let scene_arg = if let Some(index) = args.iter().position(|arg| arg == "--scene") {
        if index + 1 >= args.len() {
            eprintln!("--sceneにはシーンファイルのパスが必要です");
            std::process::exit(2);
        }
        let path = PathBuf::from(args.remove(index + 1));
        args.remove(index);
        Some(path)
    } else if args.first().is_some_and(|arg| !arg.starts_with('-')) {
        Some(PathBuf::from(args.remove(0)))
    } else {
        None
    };
    let cli_scene_path = scene_arg
        .clone()
        .unwrap_or_else(|| PathBuf::from("scene.rhai"));
    if args
        .first()
        .is_some_and(|arg| arg == "--export-glyph-atlas")
    {
        let atlas = wgpu_util::rasterize_glyph_atlas();
        match wgpu_util::export_glyph_atlas_png(&atlas) {
            Ok(bytes) => {
                if let Err(error) = io::save_binary(std::path::Path::new("glyph_atlas.png"), &bytes)
                {
                    eprintln!("glyph atlas export failed: {error}");
                    std::process::exit(1);
                }
                eprintln!("グリフテクスチャをglyph_atlas.pngへ出力しました");
            }
            Err(error) => {
                eprintln!("glyph atlas export failed: {error}");
                std::process::exit(1);
            }
        }
        return;
    }
    if args.first().is_some_and(|arg| arg == "--validate-shader") {
        let functions = load_scene(&cli_scene_path).wgsl();
        let wgsl = shader::compose(&functions, &functions).expect("compose WESL shader");
        let instance = wgpu::Instance::default();
        let adapter = pollster::block_on(instance.request_adapter(&Default::default()))
            .expect("no GPU adapter available for shader validation");
        let (device, _) =
            pollster::block_on(adapter.request_device(&wgpu::DeviceDescriptor::default()))
                .expect("create validation device");
        let validation_scope = device.push_error_scope(wgpu::ErrorFilter::Validation);
        let _shader = device.create_shader_module(wgpu::ShaderModuleDescriptor {
            label: Some("validate SDF preview shader"),
            source: wgpu::ShaderSource::Wgsl(wgsl.into()),
        });
        match pollster::block_on(validation_scope.pop()) {
            Some(error) => {
                eprintln!("WGSL validation failed: {error}");
                std::process::exit(1);
            }
            None => println!("WGSL validation passed"),
        }
        return;
    }
    if args.first().is_some_and(|arg| arg == "--capture") {
        let path = args
            .get(1)
            .map(PathBuf::from)
            .unwrap_or_else(|| PathBuf::from("capture.png"));
        let (width, height) = match capture::parse_dimensions(&args[1..]) {
            Ok(dimensions) => dimensions,
            Err(error) => {
                eprintln!("invalid capture dimensions: {error}");
                std::process::exit(1);
            }
        };
        let scene = load_scene(&cli_scene_path);
        match pollster::block_on(capture::capture_scene(&scene, width, height)) {
            Ok(bytes) => match io::save_binary(&path, &bytes) {
                Ok(()) => println!("{} ({width}x{height})", path.display()),
                Err(error) => {
                    eprintln!("capture failed: {error}");
                    std::process::exit(1);
                }
            },
            Err(error) => {
                eprintln!("capture failed: {error}");
                std::process::exit(1);
            }
        }
        return;
    }
    let simplify_mm = if let Some(index) = args.iter().position(|arg| arg == "--simplify") {
        let value = args.get(index + 1).and_then(|arg| arg.parse::<f32>().ok());
        if !args.first().is_some_and(|arg| arg == "--export")
            || !value.is_some_and(|value| value.is_finite() && value >= 0.0)
            || args.get(1).is_some_and(|arg| arg == "wgsl")
        {
            eprintln!(
                "--simplify <mm> requires STL/OBJ export and a finite, nonnegative tolerance"
            );
            std::process::exit(2);
        }
        args.drain(index..=index + 1);
        if args.get(1).is_some_and(|arg| arg == "wgsl")
            || args.iter().any(|arg| arg == "--simplify")
        {
            eprintln!("--simplify can only be specified once for STL/OBJ export");
            std::process::exit(2);
        }
        value.unwrap()
    } else {
        0.0
    };
    if args.first().is_some_and(|arg| arg == "--export") {
        let format_arg = args.get(1).map(String::as_str);
        if format_arg == Some("wgsl") {
            let scene = load_scene(&cli_scene_path);
            let functions = scene.wgsl();
            let wgsl = match shader::compose(&functions, &functions) {
                Ok(wgsl) => wgsl,
                Err(error) => {
                    eprintln!("WGSL generation failed: {error}");
                    std::process::exit(1);
                }
            };
            let path = PathBuf::from("scene.wgsl");
            match io::save_binary(&path, wgsl.as_bytes()) {
                Ok(()) => println!("{} (WGSL, {} bytes)", path.display(), wgsl.len()),
                Err(error) => {
                    eprintln!("WGSL export failed: {error}");
                    std::process::exit(1);
                }
            }
            return;
        }
        let (format, cell_arg) = match format_arg {
            Some("obj") => (mesh::ExportFormat::Obj, args.get(2).map(String::as_str)),
            Some("stl") => (mesh::ExportFormat::Stl, args.get(2).map(String::as_str)),
            Some(value) if value.parse::<f32>().is_ok() => (mesh::ExportFormat::Stl, Some(value)),
            Some(value) => {
                eprintln!("unknown export format or cell size: {value} (choose stl, obj, or wgsl)");
                std::process::exit(1);
            }
            None => (mesh::ExportFormat::Stl, None),
        };
        let cell_size_mm = match cell_arg {
            Some(value) => match value.parse::<f32>() {
                Ok(value) => value,
                Err(error) => {
                    eprintln!("invalid cell size: {error}");
                    std::process::exit(1);
                }
            },
            None => mesh::DEFAULT_CELL_SIZE_MM,
        };
        let (extension, label) = match format {
            mesh::ExportFormat::Obj => ("obj", "OBJ"),
            mesh::ExportFormat::Stl => ("stl", "binary STL"),
        };
        let path = PathBuf::from(format!("scene.{extension}"));
        let result = io::read_text(&cli_scene_path).and_then(|source| {
            let job = mesh::ExportJob {
                source: mesh::ExportSource::Rhai(&source),
                options: mesh::ExportOptions {
                    format,
                    cell_size_mm,
                    simplify_mm,
                },
            };
            io::write_output(&path, |output| {
                pollster::block_on(job.write_to(output, &mut |event| {
                    if let mesh::ExportEvent::ScriptOutput(messages) = event {
                        for message in messages {
                            eprintln!("{message}");
                        }
                    }
                }))
            })
        });
        match result {
            Ok(summary) => println!(
                "scene.{extension} ({label}): {} vertices, {} triangles",
                summary.vertices, summary.faces
            ),
            Err(error) => {
                eprintln!("mesh export failed: {error}");
                std::process::exit(1);
            }
        }
        return;
    }
    app::run(scene_arg);
}
