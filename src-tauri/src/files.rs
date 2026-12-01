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
