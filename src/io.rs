use rfd::FileDialog;
use std::{fs, path::PathBuf, sync::OnceLock, time::SystemTime};

pub struct SceneInput {
    path: PathBuf,
    stamp: Option<(SystemTime, u64)>,
    source: String,
}

impl SceneInput {
    pub fn initial_source(&self) -> &str {
        &self.source
    }

    pub fn display_name(&self) -> String {
        self.path.display().to_string()
    }

    pub fn poll_update(&mut self) -> Result<Option<String>, String> {
        let metadata = fs::metadata(&self.path)
            .map_err(|error| format!("{}の状態を確認できません: {error}", self.path.display()))?;
        let stamp = metadata
            .modified()
            .ok()
            .map(|modified| (modified, metadata.len()));
        if stamp == self.stamp {
            return Ok(None);
        }

        let source = fs::read_to_string(&self.path)
            .map_err(|error| format!("{}の読み込みに失敗: {error}", self.path.display()))?;
        self.stamp = stamp;
        if source == self.source {
            return Ok(None);
        }
        self.source = source.clone();
        Ok(Some(source))
    }
}

pub fn open_scene(path: Option<PathBuf>) -> Result<Option<SceneInput>, String> {
    let path = match path {
        Some(path) => path,
        None => match choose_scene_file() {
            Some(path) => path,
            None => return Ok(None),
        },
    };
    let source = fs::read_to_string(&path)
        .map_err(|error| format!("{}の読み込みに失敗: {error}", path.display()))?;
    let stamp = fs::metadata(&path).ok().and_then(|metadata| {
        metadata
            .modified()
            .ok()
            .map(|modified| (modified, metadata.len()))
    });
    Ok(Some(SceneInput {
        path,
        stamp,
        source,
    }))
}

pub fn read_text(path: &std::path::Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}の読み込みに失敗: {error}", path.display()))
}

pub fn read_binary(path: &std::path::Path) -> Result<Vec<u8>, String> {
    fs::read(path).map_err(|error| format!("{}の読み込みに失敗: {error}", path.display()))
}

pub fn save_binary(path: &std::path::Path, bytes: &[u8]) -> Result<(), String> {
    fs::write(path, bytes).map_err(|error| format!("{}の保存に失敗: {error}", path.display()))
}

pub fn copy_image_to_clipboard(rgba: &[u8], width: u32, height: u32) -> Result<(), String> {
    if width == 0 || height == 0 || rgba.len() != width as usize * height as usize * 4 {
        return Err("クリップボード画像のサイズが不正です".to_string());
    }

    #[cfg(target_os = "linux")]
    {
        use wl_clipboard_rs::copy::{MimeType, Options, Source};

        let mut png_bytes = Vec::new();
        {
            let mut encoder = png::Encoder::new(&mut png_bytes, width, height);
            encoder.set_color(png::ColorType::Rgba);
            encoder.set_depth(png::BitDepth::Eight);
            let mut writer = encoder
                .write_header()
                .map_err(|error| format!("クリップボード画像を作成できません: {error}"))?;
            writer
                .write_image_data(rgba)
                .map_err(|error| format!("クリップボード画像を作成できません: {error}"))?;
            writer
                .finish()
                .map_err(|error| format!("クリップボード画像を確定できません: {error}"))?;
        }
        Options::new()
            .copy(
                Source::Bytes(png_bytes.into_boxed_slice()),
                MimeType::Specific("image/png".to_string()),
            )
            .map_err(|error| format!("Waylandクリップボードへ画像を渡せません: {error}"))
    }

    #[cfg(not(target_os = "linux"))]
    {
        use std::borrow::Cow;

        let mut clipboard = arboard::Clipboard::new()
            .map_err(|error| format!("クリップボードを開けません: {error}"))?;
        clipboard
            .set_image(arboard::ImageData {
                width: width as usize,
                height: height as usize,
                bytes: Cow::Borrowed(rgba),
            })
            .map_err(|error| format!("クリップボードへ画像を渡せません: {error}"))
    }
}

pub fn choose_export_file(input: &SceneInput, extension: &str) -> Option<PathBuf> {
    let stem = input
        .path
        .file_stem()
        .unwrap_or(std::ffi::OsStr::new("scene"))
        .to_string_lossy();
    let file_name = format!("{stem}.{extension}");
    let mut dialog = FileDialog::new()
        .set_title("エクスポート先を選択")
        .set_file_name(&file_name)
        .add_filter(
            &format!("{} file", extension.to_ascii_uppercase()),
            &[extension],
        );
    if let Some(parent) = input
        .path
        .parent()
        .filter(|parent| !parent.as_os_str().is_empty())
    {
        dialog = dialog.set_directory(parent);
    }
    dialog.save_file()
}

pub fn system_japanese_fonts() -> Vec<(PathBuf, u32)> {
    static FONTS: OnceLock<Vec<(PathBuf, u32)>> = OnceLock::new();
    FONTS.get_or_init(resolve_japanese_fonts).clone()
}

fn resolve_japanese_fonts() -> Vec<(PathBuf, u32)> {
    let mut fonts = Vec::new();
    #[cfg(target_os = "linux")]
    if let Ok(output) = std::process::Command::new("fc-match")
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

fn choose_scene_file() -> Option<PathBuf> {
    FileDialog::new()
        .set_title("シーンファイルを選択")
        .add_filter("Rhai script", &["rhai"])
        .pick_file()
}
