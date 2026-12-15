use std::{
    fs::{self, OpenOptions},
    future::Future,
    io::{BufWriter, Seek, SeekFrom, Write},
    path::{Path, PathBuf},
    sync::{
        OnceLock,
        atomic::{AtomicU64, Ordering},
    },
    time::SystemTime,
};

static OUTPUT_TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

pub struct BinaryOutput {
    writer: Option<BufWriter<std::fs::File>>,
    target_path: PathBuf,
    temp_path: PathBuf,
    committed: bool,
}

impl BinaryOutput {
    pub fn finish(mut self) -> Result<(), String> {
        let mut writer = self.writer.take().expect("binary output writer exists");
        writer
            .flush()
            .map_err(|error| format!("出力を確定できません: {error}"))?;
        let file = writer
            .into_inner()
            .map_err(|error| format!("出力を確定できません: {}", error.into_error()))?;
        drop(file);
        if let Err(error) = fs::rename(&self.temp_path, &self.target_path) {
            if self.target_path.exists() {
                fs::remove_file(&self.target_path).map_err(|remove_error| {
                    format!("既存ファイルを置き換えられません: {remove_error}")
                })?;
                fs::rename(&self.temp_path, &self.target_path).map_err(|rename_error| {
                    format!("出力ファイルを配置できません: {rename_error}")
                })?;
            } else {
                return Err(format!("出力ファイルを配置できません: {error}"));
            }
        }
        self.committed = true;
        Ok(())
    }
}

impl Write for BinaryOutput {
    fn write(&mut self, buffer: &[u8]) -> std::io::Result<usize> {
        self.writer
            .as_mut()
            .expect("binary output writer exists")
            .write(buffer)
    }

    fn flush(&mut self) -> std::io::Result<()> {
        self.writer
            .as_mut()
            .expect("binary output writer exists")
            .flush()
    }
}

impl Seek for BinaryOutput {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        self.writer
            .as_mut()
            .expect("binary output writer exists")
            .seek(position)
    }
}

impl Drop for BinaryOutput {
    fn drop(&mut self) {
        if !self.committed {
            let _ = fs::remove_file(&self.temp_path);
        }
    }
}

pub fn create_binary_output(path: &Path) -> Result<BinaryOutput, String> {
    let directory = path
        .parent()
        .filter(|value| !value.as_os_str().is_empty())
        .unwrap_or(Path::new("."));
    let name = path
        .file_name()
        .ok_or_else(|| "出力先のファイル名がありません".to_owned())?;
    for _ in 0..32 {
        let sequence = OUTPUT_TEMP_COUNTER.fetch_add(1, Ordering::Relaxed);
        let temp_name = format!(
            ".{}.{}.{}.tmp",
            name.to_string_lossy(),
            std::process::id(),
            sequence
        );
        let temp_path = directory.join(temp_name);
        match OpenOptions::new()
            .write(true)
            .read(true)
            .create_new(true)
            .open(&temp_path)
        {
            Ok(file) => {
                return Ok(BinaryOutput {
                    writer: Some(BufWriter::new(file)),
                    target_path: path.to_path_buf(),
                    temp_path,
                    committed: false,
                });
            }
            Err(error) if error.kind() == std::io::ErrorKind::AlreadyExists => continue,
            Err(error) => return Err(format!("{}に書き出せません: {error}", path.display())),
        }
    }
    Err(format!("{}の一時出力先を作成できません", path.display()))
}

const DEFAULT_SCENE: &str = "// Trifolae scene\nsphere(10);\n";

pub struct SceneInput {
    path: Option<PathBuf>,
    stamp: Option<(SystemTime, u64)>,
    source: String,
}

impl SceneInput {
    pub fn initial_source(&self) -> &str {
        &self.source
    }

    pub fn display_name(&self) -> String {
        self.path
            .as_ref()
            .map(|path| path.display().to_string())
            .unwrap_or_else(|| "無題.rhai".to_string())
    }

    pub fn has_path(&self) -> bool {
        self.path.is_some()
    }

    pub fn poll_update(&mut self) -> Result<Option<String>, String> {
        let Some(path) = &self.path else {
            return Ok(None);
        };
        let metadata = fs::metadata(path)
            .map_err(|error| format!("{}の状態を確認できません: {error}", path.display()))?;
        let stamp = (
            metadata.modified().map_err(|error| {
                format!("{}の更新時刻を確認できません: {error}", path.display())
            })?,
            metadata.len(),
        );
        if self.stamp == Some(stamp) {
            return Ok(None);
        }

        let source = fs::read_to_string(path)
            .map_err(|error| format!("{}の読み込みに失敗: {error}", path.display()))?;
        self.stamp = Some(stamp);
        if source == self.source {
            return Ok(None);
        }
        self.source = source.clone();
        Ok(Some(source))
    }
}

pub fn open_scene(path: Option<PathBuf>) -> Result<SceneInput, String> {
    let Some(path) = path else {
        return Ok(SceneInput {
            path: None,
            stamp: None,
            source: DEFAULT_SCENE.to_string(),
        });
    };
    load_scene_input(path)
}

fn load_scene_input(path: PathBuf) -> Result<SceneInput, String> {
    let metadata = fs::metadata(&path)
        .map_err(|error| format!("{}を監視できません: {error}", path.display()))?;
    if !metadata.is_file() {
        return Err(format!("{}はファイルではありません", path.display()));
    }
    let source = fs::read_to_string(&path)
        .map_err(|error| format!("{}の読み込みに失敗: {error}", path.display()))?;
    let modified = metadata
        .modified()
        .map_err(|error| format!("{}の更新時刻を確認できません: {error}", path.display()))?;
    Ok(SceneInput {
        path: Some(path),
        stamp: Some((modified, metadata.len())),
        source,
    })
}

pub fn default_scene_source() -> &'static str {
    DEFAULT_SCENE
}

pub fn choose_scene_file()
-> impl Future<Output = Result<Option<SceneInput>, String>> + Send + 'static {
    let dialog = rfd::AsyncFileDialog::new()
        .set_title("シーンファイルを開く")
        .add_filter("Rhai script", &["rhai"]);
    async move {
        let Some(file) = dialog.pick_file().await else {
            return Ok(None);
        };
        load_scene_input(file.path().to_path_buf()).map(Some)
    }
}

pub fn create_scene_file(
    input: &SceneInput,
) -> impl Future<Output = Result<Option<SceneInput>, String>> + Send + 'static {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title("新規シーンを保存")
        .set_file_name("scene.rhai")
        .add_filter("Rhai script", &["rhai"]);
    let source = input.initial_source().to_owned();
    if let Some(directory) = input
        .path
        .as_ref()
        .and_then(|path| path.parent())
        .filter(|directory| !directory.as_os_str().is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
    {
        dialog = dialog.set_directory(directory);
    }
    async move {
        let Some(file_handle) = dialog.save_file().await else {
            return Ok(None);
        };
        let mut path = file_handle.path().to_path_buf();
        if path.extension().is_none_or(|extension| extension != "rhai") {
            path.set_extension("rhai");
        }
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .open(&path)
            .map_err(|error| format!("{}を新規作成できません: {error}", path.display()))?;
        file.write_all(source.as_bytes())
            .map_err(|error| format!("{}へ初期内容を書き込めません: {error}", path.display()))?;
        load_scene_input(path).map(Some)
    }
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

pub fn default_export_path(input: &SceneInput, extension: &str) -> PathBuf {
    let stem = input
        .path
        .as_deref()
        .and_then(Path::file_stem)
        .unwrap_or("scene".as_ref());
    let mut name = stem.to_os_string();
    name.push(".");
    name.push(extension);
    resolve_export_path(input, Path::new(&name))
}

pub fn resolve_export_path(input: &SceneInput, path: &Path) -> PathBuf {
    if path.is_absolute() {
        return path.to_path_buf();
    }
    let scene_dir = input
        .path
        .as_deref()
        .and_then(Path::parent)
        .unwrap_or(Path::new(""));
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(scene_dir)
        .join(path)
}

pub fn export_destination_exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => Err("保存先にはファイル名を指定してください".into()),
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("保存先を確認できません: {error}")),
    }
}

pub fn choose_export_file(
    suggested: &Path,
    extension: &str,
) -> impl Future<Output = Option<PathBuf>> + Send + 'static {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title("エクスポート先を選択")
        .add_filter(
            &format!("{} file", extension.to_ascii_uppercase()),
            &[extension],
        );
    if let Some(name) = suggested.file_name() {
        dialog = dialog.set_file_name(name.to_string_lossy());
    }
    if let Some(directory) = suggested.parent() {
        dialog = dialog.set_directory(directory);
    }
    async move {
        dialog
            .save_file()
            .await
            .map(|file| file.path().to_path_buf())
    }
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
