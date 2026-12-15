#[cfg(not(target_arch = "wasm32"))]
use crate::time::{Duration, Instant};
#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
static OUTPUT_TEMP_COUNTER: AtomicU64 = AtomicU64::new(0);

#[cfg(not(target_arch = "wasm32"))]
struct BinaryOutput {
    writer: Option<BufWriter<std::fs::File>>,
    target_path: PathBuf,
    temp_path: PathBuf,
    committed: bool,
}

#[cfg(not(target_arch = "wasm32"))]
impl BinaryOutput {
    fn finish(mut self) -> Result<(), String> {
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

#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
impl Seek for BinaryOutput {
    fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
        self.writer
            .as_mut()
            .expect("binary output writer exists")
            .seek(position)
    }
}

#[cfg(not(target_arch = "wasm32"))]
impl Drop for BinaryOutput {
    fn drop(&mut self) {
        if !self.committed {
            drop(self.writer.take());
            let _ = fs::remove_file(&self.temp_path);
        }
    }
}

#[cfg(not(target_arch = "wasm32"))]
fn create_binary_output(path: &Path) -> Result<BinaryOutput, String> {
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

#[cfg(not(target_arch = "wasm32"))]
pub trait OutputWriter: Write + Seek {}

#[cfg(not(target_arch = "wasm32"))]
impl<W: Write + Seek> OutputWriter for W {}

/// Publish a complete file only after the serializer succeeds.
#[cfg(not(target_arch = "wasm32"))]
pub fn write_output<T>(
    path: &Path,
    write: impl FnOnce(&mut dyn OutputWriter) -> Result<T, String>,
) -> Result<T, String> {
    let mut output = create_binary_output(path)?;
    let result = write(&mut output)?;
    output.finish()?;
    Ok(result)
}

const DEFAULT_SCENE: &str = "// Trifolae scene\nsphere(10);\n";
#[cfg(not(target_arch = "wasm32"))]
const SCENE_POLL_INTERVAL: Duration = Duration::from_millis(200);

pub struct SceneSource {
    pub name: String,
    pub text: String,
}

pub struct SceneInput {
    source: SceneSource,
    #[cfg(not(target_arch = "wasm32"))]
    file: Option<WatchedFile>,
}

#[cfg(not(target_arch = "wasm32"))]
struct WatchedFile {
    path: PathBuf,
    stamp: (SystemTime, u64),
    next_poll_at: Instant,
}

impl SceneInput {
    #[cfg(target_arch = "wasm32")]
    pub fn from_text(name: String, text: String) -> Self {
        Self {
            source: SceneSource { name, text },
        }
    }

    pub fn source(&self) -> &SceneSource {
        &self.source
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn has_document(&self) -> bool {
        self.file.is_some()
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn next_poll_at(&self) -> Option<Instant> {
        self.file.as_ref().map(|file| file.next_poll_at)
    }

    #[cfg(not(target_arch = "wasm32"))]
    pub fn poll_update(&mut self) -> Result<Option<&SceneSource>, String> {
        let Some(file) = &mut self.file else {
            return Ok(None);
        };
        let now = Instant::now();
        if now < file.next_poll_at {
            return Ok(None);
        }
        file.next_poll_at = now + SCENE_POLL_INTERVAL;

        let stamp = scene_file_stamp(&file.path)?;
        if file.stamp == stamp {
            return Ok(None);
        }

        let text = read_text(&file.path)?;
        file.stamp = stamp;
        if text == self.source.text {
            return Ok(None);
        }
        self.source.text = text;
        Ok(Some(&self.source))
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn default_scene() -> SceneInput {
    SceneInput {
        file: None,
        source: SceneSource {
            name: "無題.rhai".to_owned(),
            text: DEFAULT_SCENE.to_owned(),
        },
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn is_rhai_scene_file(path: &Path) -> bool {
    path.extension()
        .and_then(std::ffi::OsStr::to_str)
        .is_some_and(|extension| extension.eq_ignore_ascii_case("rhai"))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn open_scene(path: PathBuf) -> Result<SceneInput, String> {
    let stamp = scene_file_stamp(&path)?;
    let text = read_text(&path)?;
    Ok(SceneInput {
        source: SceneSource {
            name: path.display().to_string(),
            text,
        },
        file: Some(WatchedFile {
            path,
            stamp,
            next_poll_at: Instant::now() + SCENE_POLL_INTERVAL,
        }),
    })
}

#[cfg(not(target_arch = "wasm32"))]
fn scene_file_stamp(path: &Path) -> Result<(SystemTime, u64), String> {
    let metadata = fs::metadata(path)
        .map_err(|error| format!("{}の状態を確認できません: {error}", path.display()))?;
    if !metadata.is_file() {
        return Err(format!("{}はファイルではありません", path.display()));
    }
    let modified = metadata
        .modified()
        .map_err(|error| format!("{}の更新時刻を確認できません: {error}", path.display()))?;
    Ok((modified, metadata.len()))
}

pub fn default_scene_source() -> &'static str {
    DEFAULT_SCENE
}

#[cfg(not(target_arch = "wasm32"))]
pub fn choose_scene_file(
    complete: impl FnOnce(Result<Option<SceneInput>, String>) + Send + 'static,
) {
    let dialog = rfd::AsyncFileDialog::new()
        .set_title("シーンファイルを開く")
        .add_filter("Rhai script", &["rhai"]);
    run_dialog(
        async move {
            let Some(file) = dialog.pick_file().await else {
                return Ok(None);
            };
            open_scene(file.path().to_path_buf()).map(Some)
        },
        complete,
    );
}

#[cfg(not(target_arch = "wasm32"))]
pub fn create_scene_file(
    input: &SceneInput,
    complete: impl FnOnce(Result<Option<SceneInput>, String>) + Send + 'static,
) {
    let mut dialog = rfd::AsyncFileDialog::new()
        .set_title("新規シーンを保存")
        .set_file_name("scene.rhai")
        .add_filter("Rhai script", &["rhai"]);
    let source = input.source.text.clone();
    if let Some(directory) = input
        .file
        .as_ref()
        .and_then(|file| file.path.parent())
        .filter(|directory| !directory.as_os_str().is_empty())
        .map(PathBuf::from)
        .or_else(|| std::env::current_dir().ok())
    {
        dialog = dialog.set_directory(directory);
    }
    run_dialog(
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
            file.write_all(source.as_bytes()).map_err(|error| {
                format!("{}へ初期内容を書き込めません: {error}", path.display())
            })?;
            open_scene(path).map(Some)
        },
        complete,
    );
}

#[cfg(not(target_arch = "wasm32"))]
pub fn read_text(path: &Path) -> Result<String, String> {
    fs::read_to_string(path).map_err(|error| format!("{}の読み込みに失敗: {error}", path.display()))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn save_binary(path: &Path, bytes: &[u8]) -> Result<(), String> {
    fs::write(path, bytes).map_err(|error| format!("{}の保存に失敗: {error}", path.display()))
}

#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
pub fn default_export_path(input: &SceneInput, extension: &str) -> PathBuf {
    let stem = input
        .file
        .as_ref()
        .and_then(|file| file.path.file_stem())
        .unwrap_or("scene".as_ref());
    let mut name = stem.to_os_string();
    name.push(".");
    name.push(extension);
    resolve_export_path(input, Path::new(&name))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn resolve_export_path(input: &SceneInput, path: &Path) -> PathBuf {
    if path.is_absolute() {
        return path.to_path_buf();
    }
    let scene_dir = input
        .file
        .as_ref()
        .and_then(|file| file.path.parent())
        .unwrap_or(Path::new(""));
    std::env::current_dir()
        .unwrap_or_else(|_| PathBuf::from("."))
        .join(scene_dir)
        .join(path)
}

#[cfg(not(target_arch = "wasm32"))]
pub fn export_destination_exists(path: &Path) -> Result<bool, String> {
    match fs::symlink_metadata(path) {
        Ok(metadata) if metadata.is_dir() => Err("保存先にはファイル名を指定してください".into()),
        Ok(_) => Ok(true),
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(format!("保存先を確認できません: {error}")),
    }
}

#[cfg(not(target_arch = "wasm32"))]
pub fn choose_export_file(
    suggested: &Path,
    extension: &str,
    complete: impl FnOnce(Option<PathBuf>) + Send + 'static,
) {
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
    run_dialog(
        async move {
            dialog
                .save_file()
                .await
                .map(|file| file.path().to_path_buf())
        },
        complete,
    );
}

#[cfg(not(target_arch = "wasm32"))]
fn run_dialog<T: 'static>(
    dialog: impl Future<Output = T> + Send + 'static,
    complete: impl FnOnce(T) + Send + 'static,
) {
    std::thread::spawn(move || complete(pollster::block_on(dialog)));
}

pub struct FontSource {
    pub name: String,
    pub index: u32,
    pub bytes: Vec<u8>,
}

#[cfg(not(target_arch = "wasm32"))]
pub fn system_japanese_fonts() -> impl Iterator<Item = FontSource> {
    static FONTS: OnceLock<Vec<(PathBuf, u32)>> = OnceLock::new();
    FONTS
        .get_or_init(resolve_japanese_fonts)
        .iter()
        .filter_map(|(path, index)| {
            Some(FontSource {
                name: path.display().to_string(),
                index: *index,
                bytes: fs::read(path).ok()?,
            })
        })
}

#[cfg(not(target_arch = "wasm32"))]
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

#[cfg(not(target_arch = "wasm32"))]
struct EditorConfig {
    executable: String,
    args: Vec<String>,
}

#[cfg(not(target_arch = "wasm32"))]
fn editor_config_path() -> Option<PathBuf> {
    #[cfg(target_os = "windows")]
    let base = std::env::var_os("APPDATA").map(PathBuf::from);

    #[cfg(target_os = "macos")]
    let base = std::env::var_os("HOME")
        .map(PathBuf::from)
        .map(|home| home.join("Library").join("Application Support"));

    #[cfg(target_os = "linux")]
    let base = std::env::var_os("XDG_CONFIG_HOME")
        .map(PathBuf::from)
        .or_else(|| std::env::var_os("HOME").map(|home| PathBuf::from(home).join(".config")));

    #[cfg(not(any(target_os = "windows", target_os = "macos", target_os = "linux")))]
    let base = None::<PathBuf>;

    base.map(|directory| directory.join("trifolae").join("editor.toml"))
}

#[cfg(not(target_arch = "wasm32"))]
fn read_editor_config() -> Result<Option<EditorConfig>, String> {
    let Some(path) = editor_config_path() else {
        return Ok(None);
    };
    let text = match fs::read_to_string(&path) {
        Ok(text) => text,
        Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
        Err(error) => return Err(format!("{}を読み込めません: {error}", path.display())),
    };
    let value: toml::Value = text
        .parse()
        .map_err(|error| format!("{}の形式が不正です: {error}", path.display()))?;
    let executable = value
        .get("executable")
        .and_then(toml::Value::as_str)
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| format!("{}にexecutable文字列が必要です", path.display()))?
        .to_owned();
    let args = match value.get("args") {
        None => Vec::new(),
        Some(value) => value
            .as_array()
            .ok_or_else(|| format!("{}のargsは文字列配列で指定してください", path.display()))?
            .iter()
            .map(|argument| {
                argument
                    .as_str()
                    .map(str::to_owned)
                    .ok_or_else(|| format!("{}のargsには文字列のみ指定できます", path.display()))
            })
            .collect::<Result<Vec<_>, _>>()?,
    };
    Ok(Some(EditorConfig { executable, args }))
}

#[cfg(not(target_arch = "wasm32"))]
pub fn open_external_editor(path: &Path) -> Result<Option<String>, String> {
    let Some(config) = read_editor_config()? else {
        return Ok(None);
    };
    let scene_path = path.to_string_lossy();
    let has_file_placeholder = config
        .args
        .iter()
        .any(|argument| argument.contains("{file}"));
    let mut command = std::process::Command::new(&config.executable);
    for argument in &config.args {
        command.arg(argument.replace("{file}", &scene_path));
    }
    if !has_file_placeholder {
        command.arg(path);
    }
    command.spawn().map_err(|error| {
        format!(
            "外部エディタを起動できません ({}): {error}",
            config.executable
        )
    })?;
    Ok(Some(config.executable))
}


#[cfg(target_arch = "wasm32")]
static WEB_FONT: std::sync::OnceLock<Vec<u8>> = std::sync::OnceLock::new();

#[cfg(target_arch = "wasm32")]
pub fn set_web_font(bytes: Vec<u8>) {
    if !bytes.is_empty() {
        let _ = WEB_FONT.set(bytes);
    }
}

#[cfg(target_arch = "wasm32")]
pub fn system_japanese_fonts() -> impl Iterator<Item = FontSource> {
    WEB_FONT
        .get()
        .map(|bytes| FontSource {
            name: "Zen Maru Gothic".to_owned(),
            index: 0,
            bytes: bytes.clone(),
        })
        .into_iter()
}
