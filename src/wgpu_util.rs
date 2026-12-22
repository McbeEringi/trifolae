const GLYPH_ATLAS_WIDTH: u32 = 576;
const GLYPH_CELL_WIDTH: u32 = 32;
const GLYPH_CELL_HEIGHT: u32 = 40;

pub(crate) fn create_glyph_atlas(
    device: &wgpu::Device,
    queue: &wgpu::Queue,
) -> (wgpu::Texture, wgpu::TextureView) {
    let atlas = rasterize_glyph_atlas();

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
    (texture, view)
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn create_glyph_sampler(device: &wgpu::Device) -> wgpu::Sampler {
    device.create_sampler(&wgpu::SamplerDescriptor {
        label: Some("coordinate glyph sampler"),
        address_mode_u: wgpu::AddressMode::ClampToEdge,
        address_mode_v: wgpu::AddressMode::ClampToEdge,
        mag_filter: wgpu::FilterMode::Linear,
        min_filter: wgpu::FilterMode::Linear,
        ..Default::default()
    })
}

#[cfg(not(target_arch = "wasm32"))]
pub(crate) fn export_glyph_atlas_png(atlas: &[u8]) -> Result<Vec<u8>, Box<dyn std::error::Error>> {
    let mut bytes = Vec::new();
    {
        let mut encoder = png::Encoder::new(&mut bytes, GLYPH_ATLAS_WIDTH, GLYPH_CELL_HEIGHT);
        encoder.set_color(png::ColorType::Grayscale);
        encoder.set_depth(png::BitDepth::Eight);
        let mut writer = encoder.write_header()?;
        writer.write_image_data(atlas)?;
        writer.finish()?;
    }
    Ok(bytes)
}

pub(crate) fn rasterize_glyph_atlas() -> Vec<u8> {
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
    let (scale, left, top) = (3, 8, 9);
    let mut atlas = vec![0; (GLYPH_ATLAS_WIDTH * GLYPH_CELL_HEIGHT) as usize];
    for (glyph, rows) in DIGITS.iter().enumerate() {
        for (y, bits) in rows.iter().enumerate() {
            for x in 0..5 {
                if bits & (1 << (4 - x)) != 0 {
                    let px = glyph as u32 * GLYPH_CELL_WIDTH + x * scale + left;
                    let py = y as u32 * scale + top;
                    for row in py..py + scale {
                        let start = (row * GLYPH_ATLAS_WIDTH + px) as usize;
                        atlas[start..start + scale as usize].fill(255);
                    }
                }
            }
        }
    }
    atlas
}
