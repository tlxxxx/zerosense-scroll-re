use super::*;
use reqwest::{
    blocking::{Client, Response},
    header::{CONTENT_TYPE, ETAG, IF_MATCH, IF_NONE_MATCH},
    StatusCode, Url,
};
use sha2::Digest;

pub(crate) mod cloud;
pub(crate) mod oauth;
pub use oauth::DeviceAuthorization;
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
    dir: &PathBuf, state: &AppState, account: &str, token: &str, expected: &str, data: &Value, renew_session: bool,
) -> Result<(), String> {
    let mut active = state.0.lock().map_err(|_| "账户状态不可用")?;
    let session = active.as_mut().ok_or("请先登录")?;
    verify_session(session, account, token)?;
    let current = transfer::load(dir, session)?;
    if document_digest(&current)? != expected { return Err("本机文库已变化，请重新同步".into()); }
    if current != *data {
        transfer::create_snapshot(dir, session)?;
        transfer::store(dir, session, data)?;
    }
    if renew_session { session.token = uuid(); }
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
    replace_library(&dir, &state, &account_id, &session_token, &expected, &data, false)?;
    Ok(true)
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

}
