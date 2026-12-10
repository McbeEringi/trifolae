use std::{path::PathBuf, process::Command};

struct EditorConfig {
    executable: String,
    args: Vec<String>,
}

fn config_path() -> Option<PathBuf> {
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

fn read_config() -> Result<Option<EditorConfig>, String> {
    let Some(path) = config_path() else {
        return Ok(None);
    };
    let text = match std::fs::read_to_string(&path) {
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

pub fn open_scene(path: &std::path::Path) -> Result<Option<String>, String> {
    let Some(config) = read_config()? else {
        return Ok(None);
    };
    let scene_path = path.to_string_lossy();
    let has_file_placeholder = config
        .args
        .iter()
        .any(|argument| argument.contains("{file}"));
    let mut command = Command::new(&config.executable);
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
