use crate::{atomic_write, PathBuf};
#[cfg(target_os = "android")]
use crate::fs;

pub struct SelectedFiles {
    pub paths: Vec<PathBuf>,
    #[cfg(target_os = "android")]
    _staging: tempfile::TempDir,
}

#[cfg(not(target_os = "android"))]
pub async fn open(
    _app: &tauri::AppHandle, directory: bool, multi: bool, extensions: &[&str],
) -> Result<Option<SelectedFiles>, String> {
    let dialog = rfd::AsyncFileDialog::new().add_filter("零感卷轴", extensions);
    let picked = if directory {
        dialog.pick_folder().await.map(|file| vec![file])
    } else if multi {
        dialog.pick_files().await
    } else {
        dialog.pick_file().await.map(|file| vec![file])
    };
    Ok(picked.map(|files| SelectedFiles { paths: files.iter().map(|file| file.path().to_path_buf()).collect() }))
}

#[cfg(not(target_os = "android"))]
pub async fn save(
    _app: &tauri::AppHandle, filename: &str, mime: &str, bytes: &[u8],
) -> Result<bool, String> {
    let _ = mime;
    let extension = filename.rsplit('.').next().unwrap_or("txt");
    let target = rfd::AsyncFileDialog::new()
        .set_file_name(filename).add_filter("零感卷轴", &[extension]).save_file().await;
    let Some(file) = target else { return Ok(false); };
    atomic_write(&file.path().to_path_buf(), bytes)?;
    Ok(true)
}

#[cfg(target_os = "android")]
use tauri::{plugin::{Builder, PluginHandle, TauriPlugin}, Manager, Wry};
#[cfg(target_os = "android")]
use serde_json::json;

#[cfg(target_os = "android")]
pub fn android_plugin() -> TauriPlugin<Wry> {
    Builder::new("zerosense-files").setup(|app, api| {
        app.manage(api.register_android_plugin("cn.zerosensescroll.writer", "FilesPlugin")?);
        Ok(())
    }).build()
}

#[cfg(target_os = "android")]
fn staging(app: &tauri::AppHandle) -> Result<tempfile::TempDir, String> {
    let cache = app.path().app_cache_dir().map_err(|_| "应用缓存不可用")?;
    fs::create_dir_all(&cache).map_err(|_| "无法创建缓存目录")?;
    tempfile::tempdir_in(cache).map_err(|_| "无法创建文件暂存目录".into())
}

#[cfg(target_os = "android")]
pub async fn open(
    app: &tauri::AppHandle, directory: bool, multi: bool, extensions: &[&str],
) -> Result<Option<SelectedFiles>, String> {
    #[derive(serde::Deserialize)]
    struct ResultFile { selected: bool, paths: Vec<PathBuf> }
    let temp = staging(app)?;
    let result: ResultFile = app.state::<PluginHandle<Wry>>().run_mobile_plugin_async(
        "openFiles", json!({"staging": temp.path(), "directory": directory, "multiple": multi, "extensions": extensions}),
    ).await.map_err(|error| error.to_string())?;
    Ok(result.selected.then_some(SelectedFiles { paths: result.paths, _staging: temp }))
}

#[cfg(target_os = "android")]
pub async fn save(app: &tauri::AppHandle, filename: &str, mime: &str, bytes: &[u8]) -> Result<bool, String> {
    #[derive(serde::Deserialize)]
    struct ResultFile { selected: bool }
    let temp = staging(app)?;
    let path = temp.path().join("document");
    atomic_write(&path, bytes)?;
    let result: ResultFile = app.state::<PluginHandle<Wry>>().run_mobile_plugin_async(
        "saveFile", json!({"source": path, "filename": filename, "mime": mime}),
    ).await.map_err(|error| error.to_string())?;
    Ok(result.selected)
}

#[derive(serde::Serialize, serde::Deserialize)]
pub struct BackupDirectory {
    pub label: String,
    destination: String,
}

#[cfg(not(target_os = "android"))]
pub async fn choose_backup(_app: &tauri::AppHandle) -> Result<Option<BackupDirectory>, String> {
    let selected = rfd::AsyncFileDialog::new().set_title("选择云同步下载备份目录").pick_folder().await;
    let Some(selected) = selected else { return Ok(None); };
    let path = selected.path();
    let destination = path.to_str().ok_or("备份目录路径无法保存")?.to_owned();
    if !path.is_absolute() || !path.is_dir() { return Err("请选择有效的备份目录".into()); }
    tempfile::NamedTempFile::new_in(path).map_err(|_| "备份目录不可写")?;
    Ok(Some(BackupDirectory { label: destination.clone(), destination }))
}

#[cfg(not(target_os = "android"))]
pub async fn write_backup(
    _app: &tauri::AppHandle, directory: &BackupDirectory, name: &str, bytes: &[u8],
) -> Result<String, String> {
    let path = PathBuf::from(&directory.destination).join(name);
    atomic_write(&path, bytes).map_err(|error| format!("下载前备份失败，请检查备份目录（{error}）"))?;
    Ok(path.display().to_string())
}

#[cfg(target_os = "android")]
pub async fn mobile_command<T: serde::de::DeserializeOwned>(
    app: &tauri::AppHandle, command: &str, args: serde_json::Value,
) -> Result<T, String> {
    app.state::<PluginHandle<Wry>>().run_mobile_plugin_async(command, args)
        .await.map_err(|error| error.to_string())
}

#[cfg(target_os = "android")]
pub async fn choose_backup(app: &tauri::AppHandle) -> Result<Option<BackupDirectory>, String> {
    #[derive(serde::Deserialize)]
    struct Selection { directory: Option<BackupDirectory> }
    let result: Selection = mobile_command(app, "chooseBackup", json!({})).await?;
    Ok(result.directory)
}

#[cfg(target_os = "android")]
pub async fn write_backup(
    app: &tauri::AppHandle, directory: &BackupDirectory, name: &str, bytes: &[u8],
) -> Result<String, String> {
    #[derive(serde::Deserialize)]
    struct Saved { filename: String }
    let temp = staging(app)?;
    let path = temp.path().join("backup.zsv");
    atomic_write(&path, bytes)?;
    let saved: Saved = mobile_command(app, "writeBackup", json!({
        "source": path, "filename": name, "mime": "application/octet-stream", "destination": directory.destination,
    })).await.map_err(|error| format!("下载前备份失败，请检查备份目录（{error}）"))?;
    Ok(format!("{} / {}", directory.label, saved.filename))
}
