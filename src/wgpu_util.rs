use std::{fs, path::PathBuf};

#[cfg(target_os = "linux")]
use std::process::Command;

const GLYPH_ATLAS_WIDTH: u32 = 576;
const GLYPH_CELL_WIDTH: u32 = 32;
const GLYPH_CELL_HEIGHT: u32 = 40;
const GLYPH_FONT_SIZE: f32 = 28.0;

pub(crate) fn create_glyph_atlas(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> (wgpu::Texture, wgpu::TextureView, wgpu::Sampler) {
    let atlas = rasterize_glyph_atlas();
    // if let Err(error) = export_glyph_atlas_png(&atlas) {
    //     eprintln!("グリフテクスチャのPNG出力に失敗しました: {error}");
    // }

    let texture = device.create_texture(&wgpu::TextureDescriptor {
        label: Some("coordinate glyph atlas"),
        size: wgpu::Extent3d {
            width: GLYPH_ATLAS_WIDTH,
            height: GLYPH_CELL_HEIGHT,
            depth_or_array_layers: 1,
        },
        mip_level_count: 1,
        sample_count: 1,
        dimension: wgpu::TextureDimension::D2,
        format: wgpu::TextureFormat::R8Unorm,
        usage: wgpu::TextureUsages::TEXTURE_BINDING | wgpu::TextureUsages::COPY_DST,
        view_formats: &[],
    });
    queue.write_texture(
        wgpu::TexelCopyTextureInfo {
            texture: &texture,
            mip_level: 0,
            origin: wgpu::Origin3d::ZERO,
            aspect: wgpu::TextureAspect::All,
        },
        &atlas,
        wgpu::TexelCopyBufferLayout {
            offset: 0,
            bytes_per_row: Some(GLYPH_ATLAS_WIDTH),
            rows_per_image: Some(GLYPH_CELL_HEIGHT),
        },
        wgpu::Extent3d {
            width: GLYPH_ATLAS_WIDTH,
            height: GLYPH_CELL_HEIGHT,
            depth_or_array_layers: 1,
        },
    );
    let view = texture.create_view(&wgpu::TextureViewDescriptor::default());
    let sampler = device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("coordinate glyph sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    });
    (texture, view, sampler)
}

pub(crate) fn rasterize_glyph_atlas() -> Vec<u8> {
    use ab_glyph::{Font, FontRef, ScaleFont, point};

    let candidates = system_japanese_fonts();
    let mut atlas = vec![0_u8; (GLYPH_ATLAS_WIDTH * GLYPH_CELL_HEIGHT) as usize];
    let mut loaded_fonts = 0;
    let characters: Vec<char> = "0123456789-.".chars().collect();
    let mut rendered = vec![false; characters.len()];
    for (path, index) in candidates {
        let Ok(bytes) = fs::read(&path) else {
            continue;
        };
        let Ok(font) = FontRef::try_from_slice_and_index(&bytes, index) else {
            continue;
        };
        let scaled = font.as_scaled(GLYPH_FONT_SIZE);
        let mut rendered_from_font = false;
        for (glyph_index, character) in characters.iter().copied().enumerate() {
            if rendered[glyph_index] {
                continue;
            }
            let glyph_id = font.glyph_id(character);
            if glyph_id.0 == 0 {
                continue;
            }
            let pen_x = (GLYPH_CELL_WIDTH as f32 - scaled.h_advance(glyph_id)) * 0.5;
            let baseline_y = 30.0;
            let glyph = glyph_id.with_scale_and_position(GLYPH_FONT_SIZE, point(pen_x, baseline_y));
            if let Some(outlined) = scaled.outline_glyph(glyph) {
                rendered_from_font = true;
                rendered[glyph_index] = true;
                let bounds = outlined.px_bounds();
                outlined.draw(|x, y, coverage| {
                    let atlas_x = glyph_index as i32 * GLYPH_CELL_WIDTH as i32
                        + bounds.min.x.floor() as i32
                        + x as i32;
                    let atlas_y = bounds.min.y.floor() as i32 + y as i32;
                    if atlas_x >= glyph_index as i32 * GLYPH_CELL_WIDTH as i32
                        && atlas_x < (glyph_index as u32 + 1) as i32 * GLYPH_CELL_WIDTH as i32
                        && atlas_y >= 0
                        && atlas_y < GLYPH_CELL_HEIGHT as i32
                    {
                        let index = (atlas_y as u32 * GLYPH_ATLAS_WIDTH + atlas_x as u32) as usize;
                        atlas[index] = (coverage.clamp(0.0, 1.0) * 255.0).round() as u8;
                    }
                });
            }
        }
        if rendered_from_font {
            eprintln!("座標ラベル用フォントを読み込みました: {}", path.display());
            loaded_fonts += 1;
            if loaded_fonts == 3 || rendered.iter().all(|&glyph| glyph) {
                break;
            }
        }
    }
    if loaded_fonts == 0 {
        eprintln!("座標ラベル用フォントが見つからず、組み込みの数字を使用します");
        rasterize_builtin_glyphs(&mut atlas);
    }
    atlas
}

pub(crate) fn export_glyph_atlas_png(atlas: &[u8]) -> Result<(), Box<dyn std::error::Error>> {
    let file = fs::File::create("glyph_atlas.png")?;
    let mut encoder = png::Encoder::new(file, GLYPH_ATLAS_WIDTH, GLYPH_CELL_HEIGHT);
    encoder.set_color(png::ColorType::Grayscale);
    encoder.set_depth(png::BitDepth::Eight);
    let mut writer = encoder.write_header()?;
    writer.write_image_data(atlas)?;
    eprintln!("グリフテクスチャをglyph_atlas.pngへ出力しました");
    Ok(())
}

fn rasterize_builtin_glyphs(atlas: &mut [u8]) {
    const DIGITS: [[u8; 7]; 12] = [
        [14, 17, 19, 21, 25, 17, 14],
        [4, 12, 4, 4, 4, 4, 14],
        [14, 17, 1, 2, 4, 8, 31],
        [30, 1, 1, 14, 1, 1, 30],
        [2, 6, 10, 18, 31, 2, 2],
        [31, 16, 16, 30, 1, 1, 30],
        [14, 16, 16, 30, 17, 17, 14],
        [31, 1, 2, 4, 8, 8, 8],
        [14, 17, 17, 14, 17, 17, 14],
        [14, 17, 17, 15, 1, 1, 14],
        [0, 0, 0, 14, 0, 0, 0],
        [0, 0, 0, 0, 0, 12, 12],
    ];
    for (glyph, rows) in DIGITS.iter().enumerate() {
        for (y, bits) in rows.iter().enumerate() {
            for x in 0..5 {
                if bits & (1 << (4 - x)) != 0 {
                    let px = glyph as u32 * GLYPH_CELL_WIDTH + x + 4;
                    let py = y as u32 + 12;
                    atlas[(py * GLYPH_ATLAS_WIDTH + px) as usize] = 255;
                }
            }
        }
    }
}

pub(crate) fn system_japanese_fonts() -> Vec<(PathBuf, u32)> {
    let mut fonts = Vec::new();
    #[cfg(target_os = "linux")]
    if let Ok(output) = Command::new("fc-match")
        .args(["-s", "-f", "%{index}\\n%{file}\\n", "monospace"])
        .output()
    {
        let lines = String::from_utf8_lossy(&output.stdout);
        let mut lines = lines.lines();
        for _ in 0..3 {
            let (Some(index), Some(path)) = (lines.next(), lines.next()) else {
                break;
            };
            let index = index.parse().unwrap_or(0);
            let path = PathBuf::from(path);
            if path.is_file() && !fonts.iter().any(|(candidate, _)| candidate == &path) {
                fonts.push((path, index));
            }
        }
    }

    #[cfg(target_os = "macos")]
    for path in [
        "/System/Library/Fonts/SFMono-Regular.otf",
        "/System/Library/Fonts/Supplemental/Menlo.ttc",
        "/System/Library/Fonts/ヒラギノ角ゴシック W3.ttc",
    ] {
        fonts.push((PathBuf::from(path), 0));
    }

    #[cfg(target_os = "windows")]
    if let Some(windows_dir) = std::env::var_os("WINDIR") {
        for name in ["consola.ttf", "lucon.ttf", "msgothic.ttc"] {
            fonts.push((PathBuf::from(&windows_dir).join("Fonts").join(name), 0));
        }
    }

    fonts
}
