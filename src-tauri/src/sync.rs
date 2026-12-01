use super::*;
use reqwest::{
    blocking::{Client, Response},
    header::{CONTENT_TYPE, ETAG, IF_MATCH, IF_NONE_MATCH},
    StatusCode, Url,
};
use sha2::Digest;
use std::{io::Read, time::Duration};

const MAGIC: &[u8; 8] = b"ZSVSYNC1";
const MAX_PACKAGE: usize = MAX_VAULT_BYTES + 128;

fn read_package(input: impl Read) -> Result<Vec<u8>, String> {
    let mut bytes = Vec::new();
    input.take(MAX_PACKAGE as u64 + 1).read_to_end(&mut bytes).map_err(|_| "无法读取同步包")?;
    if bytes.len() > MAX_PACKAGE { return Err("同步包超过大小限制".into()); }
    Ok(bytes)
}

fn seal(data: &Value, password: &str) -> Result<Vec<u8>, String> {
    validate_password(password)?;
    let plain = Zeroizing::new(serde_json::to_vec(data).map_err(|_| "无法打包文库")?);
    if plain.len() > MAX_VAULT_BYTES { return Err("加密文库超过 64 MiB".into()); }
    let salt = random_bytes::<16>();
    let mut bytes = [MAGIC.as_slice(), &salt].concat();
    let key = derive(password, &salt);
    bytes.extend(encrypt(&key, &bytes, &plain)?);
    Ok(bytes)
}

fn unseal(bytes: &[u8], password: &str) -> Result<Value, String> {
    validate_password(password)?;
    if bytes.len() < 52 || bytes.len() > MAX_PACKAGE || !bytes.starts_with(MAGIC) {
        return Err("同步包格式无效".into());
    }
    let key = derive(password, &bytes[8..24]);
    let plain = Zeroizing::new(decrypt(&key, &bytes[..24], &bytes[24..])
        .map_err(|_| "同步口令错误，或同步文件已损坏")?);
    let data: Value = serde_json::from_slice(&plain).map_err(|_| "同步包内容无效")?;
    validate_data(&data)?;
    Ok(data)
}

fn digest(bytes: &[u8]) -> String { hex(&Sha256::digest(bytes)) }

fn document_digest(data: &Value) -> Result<String, String> {
    Ok(digest(&serde_json::to_vec(data).map_err(|_| "无法读取文库内容")?))
}

fn checked_load(
    dir: &PathBuf, state: &AppState, account: &str, token: &str,
) -> Result<Value, String> {
    let active = state.0.lock().map_err(|_| "账户状态不可用")?;
    let session = active.as_ref().ok_or("请先登录")?;
    verify_session(session, account, token)?;
    transfer::load(dir, session)
}

fn replace_library(
    dir: &PathBuf, state: &AppState, account: &str, token: &str, expected: &str, data: &Value,
) -> Result<(), String> {
    let active = state.0.lock().map_err(|_| "账户状态不可用")?;
    let session = active.as_ref().ok_or("请先登录")?;
    verify_session(session, account, token)?;
    let current = transfer::load(dir, session)?;
    if document_digest(&current)? != expected { return Err("本机文库已变化，请重新同步".into()); }
    if current != *data {
        transfer::create_snapshot(dir, session)?;
        transfer::store(dir, session, data)?;
    }
    Ok(())
}

#[tauri::command]
pub async fn sync_export(
    app: tauri::AppHandle, state: tauri::State<'_, AppState>, account_id: String, session_token: String, passphrase: String,
) -> Result<bool, String> {
    let passphrase = Zeroizing::new(passphrase);
    let data = checked_load(&data_dir(&app)?, &state, &account_id, &session_token)?;
    let bytes = tauri::async_runtime::spawn_blocking(move || seal(&data, &passphrase))
        .await.map_err(|_| "无法完成同步包加密")??;
    files::save(&app, "零感卷轴.zsv", "application/octet-stream", &bytes).await
}

#[tauri::command]
pub async fn sync_import(
    app: tauri::AppHandle, state: tauri::State<'_, AppState>, account_id: String, session_token: String, passphrase: String,
) -> Result<bool, String> {
    let passphrase = Zeroizing::new(passphrase);
    validate_password(&passphrase)?;
    let dir = data_dir(&app)?;
    let current = checked_load(&dir, &state, &account_id, &session_token)?;
    let expected = document_digest(&current)?;
    let Some(picked) = files::open(&app, false, false, &["zsv"]).await? else { return Ok(false); };
    let path = picked.paths.first().ok_or("请选择 .zsv 格式的加密同步包")?;
    let file = fs::File::open(path).map_err(|_| "无法读取同步包")?;
    let data = tauri::async_runtime::spawn_blocking(move || unseal(&read_package(file)?, &passphrase))
        .await.map_err(|_| "无法完成同步包解密")??;
    replace_library(&dir, &state, &account_id, &session_token, &expected, &data)?;
    Ok(true)
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct WebDavRequest {
    url: String,
    username: String,
    password: String,
    passphrase: String,
    choice: Option<String>,
    expected_local: Option<String>,
    expected_remote: Option<String>,
}

impl Drop for WebDavRequest {
    fn drop(&mut self) {
        use zeroize::Zeroize;
        self.password.zeroize();
        self.passphrase.zeroize();
    }
}

#[derive(Serialize)]
#[serde(rename_all = "camelCase")]
pub struct SyncResult {
    status: &'static str,
    local_hash: String,
    remote_hash: Option<String>,
    baseline_recorded: bool,
}

fn webdav_url(value: &str) -> Result<Url, String> {
    let url = Url::parse(value.trim()).map_err(|_| "请输入完整的 WebDAV 同步文件地址")?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if !(url.scheme() == "https" || (local && url.scheme() == "http")) ||
        url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() ||
        url.fragment().is_some() || url.path().ends_with('/') {
        return Err("WebDAV 需要 HTTPS 文件地址，账号密码请填在对应输入框".into());
    }
    Ok(url)
}

fn sync_error(error: reqwest::Error) -> String { format!("WebDAV 连接失败（{}）", error.without_url()) }

fn check_response(response: &Response) -> Result<(), String> {
    let status = response.status();
    if status.is_success() { Ok(()) }
    else if status == StatusCode::PRECONDITION_FAILED || status == StatusCode::CONFLICT {
        Err("云端文件已修改或目录不存在，请重新同步".into())
    } else { Err(format!("WebDAV 服务返回 HTTP {}", status.as_u16())) }
}

#[derive(Debug, PartialEq, Eq)]
enum Direction { Equal, Upload, Download, Conflict }

fn direction(local: &str, remote: Option<&str>, baseline: Option<&str>, empty: bool) -> Direction {
    let Some(remote) = remote else { return Direction::Upload; };
    if local == remote { Direction::Equal }
    else if baseline == Some(local) || (baseline.is_none() && empty) { Direction::Download }
    else if baseline == Some(remote) { Direction::Upload }
    else { Direction::Conflict }
}

struct Exchange { result: SyncResult, incoming: Option<Value>, baseline: Option<String> }

fn exchange(request: &WebDavRequest, url: Url, data: Value, baseline: Option<String>) -> Result<Exchange, String> {
    validate_password(&request.passphrase)?;
    let client = Client::builder().redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(12)).timeout(Duration::from_secs(90))
        .build().map_err(sync_error)?;
    let authorize = |builder: reqwest::blocking::RequestBuilder| {
        if request.username.is_empty() { builder } else { builder.basic_auth(&request.username, Some(&request.password)) }
    };
    let response = authorize(client.get(url.clone())).send().map_err(sync_error)?;
    let (cloud, tag) = if response.status() == StatusCode::NOT_FOUND { (None, None) } else {
        check_response(&response)?;
        let etag = response.headers().get(ETAG).cloned().filter(|value|
            value.to_str().is_ok_and(|value| value.starts_with('"') && value.ends_with('"')));
        (Some(unseal(&read_package(response)?, &request.passphrase)?), etag)
    };
    let local = document_digest(&data)?;
    let remote = cloud.as_ref().map(document_digest).transpose()?;
    let empty = data["documents"].as_array().is_some_and(Vec::is_empty)
        && data["folders"].as_array().is_some_and(Vec::is_empty);
    let mut way = direction(&local, remote.as_deref(), baseline.as_deref(), empty);
    if let Some(choice) = &request.choice {
        if request.expected_local.as_deref() != Some(&local) || request.expected_remote != remote {
            return Err("同步确认后内容又发生变化，请重新同步".into());
        }
        way = match choice.as_str() {
            "local" => Direction::Upload,
            "remote" if cloud.is_some() => Direction::Download,
            _ => return Err("同步选项无效".into()),
        };
    }

    let (status, incoming, next_baseline) = match way {
        Direction::Equal => ("equal", None, Some(local.clone())),
        Direction::Conflict => ("conflict", None, None),
        Direction::Download => ("downloaded", cloud, remote.clone()),
        Direction::Upload => {
            let mut upload = authorize(client.put(url)).header(CONTENT_TYPE, "application/octet-stream");
            if remote.is_some() {
                upload = upload.header(IF_MATCH, tag.ok_or("WebDAV 未提供文件版本标记，无法安全覆盖云端")?);
            } else {
                upload = upload.header(IF_NONE_MATCH, "*");
            }
            let response = upload.body(seal(&data, &request.passphrase)?).send().map_err(sync_error)?;
            check_response(&response)?;
            ("uploaded", None, Some(local.clone()))
        }
    };
    Ok(Exchange {
        result: SyncResult { status, local_hash: local, remote_hash: remote, baseline_recorded: true },
        incoming,
        baseline: next_baseline,
    })
}

#[tauri::command]
pub async fn sync_webdav(
    app: tauri::AppHandle, state: tauri::State<'_, AppState>, account_id: String, session_token: String, request: WebDavRequest,
) -> Result<SyncResult, String> {
    let url = webdav_url(&request.url)?;
    let dir = data_dir(&app)?;
    let data = checked_load(&dir, &state, &account_id, &session_token)?;
    let base = dir.join(format!("{account_id}-{}.sync-state", digest(url.as_str().as_bytes())));
    let baseline = fs::read_to_string(&base).ok();
    let mut update = tauri::async_runtime::spawn_blocking(move || exchange(&request, url, data, baseline))
        .await.map_err(|_| "同步任务中断")??;
    if let Some(incoming) = update.incoming.as_ref() {
        replace_library(&dir, &state, &account_id, &session_token, &update.result.local_hash, incoming)?;
    }
    if let Some(value) = update.baseline {
        update.result.baseline_recorded = checked_load(&dir, &state, &account_id, &session_token).is_ok()
            && atomic_write(&base, value.as_bytes()).is_ok();
    }
    Ok(update.result)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn portable_package_authenticates_and_preserves_content() {
        let data = json!({"version":1,"folders":[],"documents":[{"id":"one","kind":"note","title":"跨设备","body":"第二段"}],"shortcuts":{"save":"Ctrl+S"}});
        let password = "Transfer-test-just-a-fixture";
        let mut package = seal(&data, password).unwrap();
        assert!(!String::from_utf8_lossy(&package).contains("跨设备"));
        assert_eq!(unseal(&package, password).unwrap(), data);
        let last = package.len() - 1;
        package[last] ^= 1;
        assert!(unseal(&package, password).is_err());
    }

    #[test]
    fn synchronization_never_overwrites_edits_on_both_ends() {
        assert_eq!(direction("a", None, None, true), Direction::Upload);
        assert_eq!(direction("a", Some("a"), None, false), Direction::Equal);
        assert_eq!(direction("a", Some("b"), None, true), Direction::Download);
        assert_eq!(direction("b", Some("a"), Some("a"), false), Direction::Upload);
        assert_eq!(direction("a", Some("b"), Some("a"), false), Direction::Download);
        assert_eq!(direction("a", Some("b"), Some("c"), false), Direction::Conflict);
        assert_eq!(direction("a", Some("b"), None, false), Direction::Conflict);
        assert!(webdav_url("http://example.org/vault.zsv").is_err());
        assert!(webdav_url("https://user:secret@example.org/vault.zsv").is_err());
    }
}
