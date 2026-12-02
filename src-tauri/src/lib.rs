use aes_gcm::{aead::{Aead, KeyInit}, Aes256Gcm, Nonce};
use pbkdf2::pbkdf2_hmac;
use rand::{rngs::OsRng, RngCore};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::Sha256;
use std::{fs, io::Write, path::PathBuf, sync::Mutex};
use tauri::Manager;
use zeroize::Zeroizing;
mod transfer;
mod book_export;
mod files;
mod sync;

const KDF_ROUNDS: u32 = 600_000;
const MAX_PASSWORD: usize = 256;
const MAX_VAULT_BYTES: usize = 64 * 1024 * 1024;

#[derive(Default)]
struct Session {
    username: String,
    account_id: String,
    token: String,
    last_snapshot: u64,
    key: Option<Zeroizing<[u8; 32]>>,
}

#[derive(Default)]
struct AppState(Mutex<Option<Session>>);

#[derive(Clone, Serialize, Deserialize)]
struct Account {
    username: String,
    id: String,
    salt: String,
    wrapped_key: String,
    recovery_salt: String,
    wrapped_recovery: String,
}

fn data_dir(app: &tauri::AppHandle) -> Result<PathBuf, String> {
    let dir = app.path().app_local_data_dir().map_err(|_| "无法读取本机数据目录")?.join("vaults");
    fs::create_dir_all(&dir).map_err(|_| "无法创建本机数据目录")?;
    Ok(dir)
}

fn accounts_path(dir: &PathBuf) -> PathBuf { dir.join("accounts.json") }

fn read_accounts(dir: &PathBuf) -> Result<Vec<Account>, String> {
    let path = accounts_path(dir);
    if !path.exists() { return Ok(Vec::new()); }
    let bytes = fs::read(path).map_err(|_| "无法读取账户索引")?;
    serde_json::from_slice(&bytes).map_err(|_| "账户索引损坏".to_string())
}

fn atomic_write(path: &PathBuf, bytes: &[u8]) -> Result<(), String> {
    let parent = path.parent().ok_or("数据路径无效")?;
    let mut temp = tempfile::NamedTempFile::new_in(parent).map_err(|_| "无法创建临时文件")?;
    temp.write_all(bytes).map_err(|_| "无法写入数据")?;
    temp.as_file().sync_all().map_err(|_| "无法刷新数据")?;
    for attempt in 0..=6 {
        match temp.persist(path) {
            Ok(_) => return Ok(()),
            Err(error) => {
                let temporarily_locked = cfg!(windows) && matches!(error.error.raw_os_error(), Some(5 | 32 | 33));
                if attempt == 6 || !temporarily_locked {
                    return Err(format!("无法安全保存数据（{}）", error.error));
                }
                temp = error.file;
                std::thread::sleep(std::time::Duration::from_millis(40 * (attempt + 1)));
            }
        }
    }
    unreachable!()
}

fn random_bytes<const N: usize>() -> [u8; N] {
    let mut bytes = [0u8; N];
    OsRng.fill_bytes(&mut bytes);
    bytes
}

fn derive(password: &str, salt: &[u8]) -> Zeroizing<[u8; 32]> {
    let mut key = Zeroizing::new([0u8; 32]);
    pbkdf2_hmac::<Sha256>(password.as_bytes(), salt, KDF_ROUNDS, &mut *key);
    key
}

fn encrypt(key: &[u8; 32], aad: &[u8], plain: &[u8]) -> Result<Vec<u8>, String> {
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| "加密初始化失败")?;
    let nonce = random_bytes::<12>();
    let body = cipher.encrypt(Nonce::from_slice(&nonce), aes_gcm::aead::Payload { msg: plain, aad })
        .map_err(|_| "加密失败")?;
    let mut result = Vec::with_capacity(12 + body.len());
    result.extend_from_slice(&nonce);
    result.extend_from_slice(&body);
    Ok(result)
}

fn decrypt(key: &[u8; 32], aad: &[u8], sealed: &[u8]) -> Result<Vec<u8>, String> {
    if sealed.len() < 28 { return Err("账号或密码错误，或数据已损坏".into()); }
    let cipher = Aes256Gcm::new_from_slice(key).map_err(|_| "账号或密码错误")?;
    cipher.decrypt(Nonce::from_slice(&sealed[..12]), aes_gcm::aead::Payload { msg: &sealed[12..], aad })
        .map_err(|_| "账号或密码错误，或数据已损坏".into())
}

fn validate_user(user: &str) -> Result<String, String> {
    let name = user.trim();
    let count = name.chars().count();
    if !(2..=40).contains(&count) || !name.chars().all(|c| c.is_alphanumeric() || c == '_' || c == '-') {
        return Err("用户名须为 2 至 40 个汉字、字母、数字、下划线或连字符".into());
    }
    Ok(name.to_owned())
}

fn validate_password(password: &str) -> Result<(), String> {
    if password.chars().count() < 8 || password.len() > MAX_PASSWORD {
        return Err("密码须至少 8 个字符，最多 256 字节".into());
    }
    Ok(())
}

fn vault_path(dir: &PathBuf, id: &str) -> PathBuf { dir.join(format!("{id}.vault")) }
fn aad(id: &str) -> Vec<u8> { format!("zerosense-scroll:v1:{id}").into_bytes() }

#[tauri::command]
fn register(app: tauri::AppHandle, state: tauri::State<AppState>, username: String, password: String) -> Result<Value, String> {
    let username = validate_user(&username)?;
    validate_password(&password)?;
    let mut active = state.0.lock().map_err(|_| "账户状态不可用")?;
    if active.is_some() { return Err("请先退出当前账号".into()); }
    let dir = data_dir(&app)?;
    let mut accounts = read_accounts(&dir)?;
    if accounts.iter().any(|a| a.username.eq_ignore_ascii_case(&username)) { return Err("此用户名已存在".into()); }

    let id = uuid();
    let salt = random_bytes::<16>();
    let vault_key = Zeroizing::new(random_bytes::<32>());
    let wrapping_key = derive(&password, &salt);
    let wrapped_key = encrypt(&wrapping_key, id.as_bytes(), &*vault_key)?;
    let recovery_code = hex(&random_bytes::<32>());
    let recovery_salt = random_bytes::<16>();
    let recovery_key = derive(&recovery_code, &recovery_salt);
    let wrapped_recovery = encrypt(&recovery_key, format!("recovery:{id}").as_bytes(), &*vault_key)?;
    let initial = json!({"version":1,"folders":[],"documents":[]});
    let plain = serde_json::to_vec(&initial).map_err(|_| "无法初始化账户数据")?;
    let sealed = encrypt(&vault_key, &aad(&id), &plain)?;
    atomic_write(&vault_path(&dir, &id), &sealed)?;
    accounts.push(Account { username: username.clone(), id: id.clone(), salt: hex(&salt), wrapped_key: hex(&wrapped_key),
        recovery_salt: hex(&recovery_salt), wrapped_recovery: hex(&wrapped_recovery) });
    let bytes = serde_json::to_vec(&accounts).map_err(|_| "无法保存账户索引")?;
    atomic_write(&accounts_path(&dir), &bytes)?;
    *active = Some(Session { username: username.clone(), account_id: id, token: uuid(), last_snapshot: 0, key: Some(vault_key) });
    Ok(json!({"username":username,"recovery_code":recovery_code}))
}

#[tauri::command]
fn login(app: tauri::AppHandle, state: tauri::State<AppState>, username: String, password: String) -> Result<Value, String> {
    if password.len() > MAX_PASSWORD { return Err("账号或密码错误".into()); }
    let mut active = state.0.lock().map_err(|_| "账户状态不可用")?;
    if active.is_some() { return Err("请先退出当前账号".into()); }
    let dir = data_dir(&app)?;
    let accounts = read_accounts(&dir)?;
    let account = accounts.into_iter().find(|a| a.username.eq_ignore_ascii_case(username.trim()))
        .ok_or_else(|| "账号或密码错误".to_string())?;
    let salt = unhex(&account.salt)?;
    let wrapped = unhex(&account.wrapped_key)?;
    let wrapping_key = derive(&password, &salt);
    let key: Zeroizing<[u8; 32]> = Zeroizing::new(decrypt(&wrapping_key, account.id.as_bytes(), &wrapped)
        .map_err(|_| "账号或密码错误".to_string())?.try_into().map_err(|_| "账号或密码错误")?);
    let sealed = fs::read(vault_path(&dir, &account.id)).map_err(|_| "加密文库不可用")?;
    let plain = decrypt(&key, &aad(&account.id), &sealed)?;
    let data: Value = serde_json::from_slice(&plain).map_err(|_| "加密文库损坏")?;
    validate_data(&data)?;
    *active = Some(Session { username: account.username.clone(), account_id: account.id, token: uuid(), last_snapshot: 0, key: Some(key) });
    Ok(json!({"username":account.username}))
}

#[tauri::command]
fn get_data(app: tauri::AppHandle, state: tauri::State<AppState>) -> Result<Value, String> {
    let active = state.0.lock().map_err(|_| "账户状态不可用")?;
    let session = active.as_ref().ok_or("请先登录")?;
    let key = session.key.as_ref().ok_or("请先登录")?;
    let dir = data_dir(&app)?;
    let sealed = fs::read(vault_path(&dir, &session.account_id)).map_err(|_| "加密文库不可用")?;
    let plain = decrypt(key, &aad(&session.account_id), &sealed)?;
    let mut data: Value = serde_json::from_slice(&plain).map_err(|_| "加密文库损坏")?;
    validate_data(&data)?;
    data["account"] = json!({"username":session.username});
    data["account_id"] = json!(session.account_id);
    data["session_token"] = json!(session.token);
    Ok(data)
}

#[tauri::command]
fn save_data(app: tauri::AppHandle, state: tauri::State<AppState>, data: Value, account_id: String, session_token: String) -> Result<(), String> {
    let mut active = state.0.lock().map_err(|_| "账户状态不可用")?;
    let session = active.as_mut().ok_or("请先登录")?;
    verify_session(session, &account_id, &session_token)?;
    let key = session.key.as_ref().ok_or("请先登录")?;
    let mut clean = data;
    if let Some(obj) = clean.as_object_mut() { obj.remove("account"); obj.remove("account_id"); obj.remove("session_token"); }
    validate_data(&clean)?;
    let plain = serde_json::to_vec(&clean).map_err(|_| "文库数据无效")?;
    if plain.len() > MAX_VAULT_BYTES { return Err("加密文库超过 64 MiB".into()); }
    let sealed = encrypt(key, &aad(&session.account_id), &plain)?;
    let dir = data_dir(&app)?;
    atomic_write(&vault_path(&dir, &session.account_id), &sealed)?;
    if transfer::now().saturating_sub(session.last_snapshot) >= 900 {
        transfer::create_snapshot(&dir, session)?;
        session.last_snapshot = transfer::now();
    }
    Ok(())
}

#[tauri::command]
fn logout(state: tauri::State<AppState>) -> Result<(), String> {
    let mut active = state.0.lock().map_err(|_| "账户状态不可用")?;
    *active = None;
    Ok(())
}

#[tauri::command]
fn reset_password(app: tauri::AppHandle, state: tauri::State<AppState>, username: String, recovery_code: String, new_password: String) -> Result<Value, String> {
    validate_password(&new_password)?;
    let active = state.0.lock().map_err(|_| "账户状态不可用")?;
    if recovery_code.len() != 64 || active.is_some() {
        return Err("请先退出账户，并核对恢复密钥".into());
    }
    let dir = data_dir(&app)?;
    let mut accounts = read_accounts(&dir)?;
    let account = accounts.iter_mut().find(|a| a.username.eq_ignore_ascii_case(username.trim()))
        .ok_or_else(|| "恢复密钥无效".to_string())?;
    let salt = unhex(&account.recovery_salt)?;
    let wrapped = unhex(&account.wrapped_recovery)?;
    let recovery_key = derive(&recovery_code, &salt);
    let vault_key: Zeroizing<[u8; 32]> = Zeroizing::new(decrypt(&recovery_key, format!("recovery:{}",account.id).as_bytes(), &wrapped)
        .map_err(|_| "恢复密钥无效".to_string())?.try_into().map_err(|_| "恢复密钥无效")?);
    let new_salt = random_bytes::<16>();
    let password_key = derive(&new_password, &new_salt);
    let new_wrapped = encrypt(&password_key, account.id.as_bytes(), &*vault_key)?;
    account.salt = hex(&new_salt);
    account.wrapped_key = hex(&new_wrapped);
    let next_recovery_code = rotate_recovery(account, &vault_key)?;
    let bytes = serde_json::to_vec(&accounts).map_err(|_| "无法保存账户索引")?;
    atomic_write(&accounts_path(&dir), &bytes)?;
    Ok(json!({"recovery_code":next_recovery_code}))
}

fn rotate_recovery(account: &mut Account, vault_key: &[u8; 32]) -> Result<String, String> {
    let code = hex(&random_bytes::<32>());
    let salt = random_bytes::<16>();
    let key = derive(&code, &salt);
    account.recovery_salt = hex(&salt);
    account.wrapped_recovery = hex(&encrypt(&key, format!("recovery:{}",account.id).as_bytes(), vault_key)?);
    Ok(code)
}

fn validate_data(data: &Value) -> Result<(), String> {
    if data.get("version").and_then(Value::as_u64) != Some(1)
        || !data.get("folders").is_some_and(Value::is_array)
        || !data.get("documents").is_some_and(Value::is_array) {
        return Err("文库格式无效".into());
    }
    let documents = data["documents"].as_array().ok_or("文库格式无效")?;
    let mut ids = std::collections::HashSet::new();
    for doc in documents {
        let id = doc["id"].as_str().ok_or("文稿标识无效")?;
        if id.is_empty() || !ids.insert(id) || !matches!(doc["kind"].as_str(), Some("note" | "book" | "chapter"))
            || !doc["title"].is_string() || !doc["body"].is_string() {
            return Err("文稿字段无效或重复".into());
        }
    }
    for doc in documents.iter().filter(|doc| doc["kind"] == "chapter") {
        if !documents.iter().any(|book| book["kind"] == "book" && book["id"] == doc["bookId"]) {
            return Err("章节所属作品不存在".into());
        }
    }
    Ok(())
}

fn verify_session(session: &Session, account_id: &str, token: &str) -> Result<(), String> {
    if session.account_id != account_id || session.token != token {
        return Err("账户会话已更改，文稿保存已取消".into());
    }
    Ok(())
}

#[tauri::command]
fn change_password(app: tauri::AppHandle, state: tauri::State<AppState>, current_password: String, new_password: String) -> Result<(), String> {
    validate_password(&new_password)?;
    if current_password.len() > MAX_PASSWORD { return Err("当前密码不正确".into()); }
    let active = state.0.lock().map_err(|_| "账户状态不可用")?;
    let session = active.as_ref().ok_or("请先登录")?;
    let session_key = session.key.as_ref().ok_or("请先登录")?;
    let dir = data_dir(&app)?;
    let mut accounts = read_accounts(&dir)?;
    let account = accounts.iter_mut().find(|a| a.id == session.account_id).ok_or("账户索引损坏")?;
    let old_key = derive(&current_password, &unhex(&account.salt)?);
    let opened = Zeroizing::new(decrypt(&old_key, account.id.as_bytes(), &unhex(&account.wrapped_key)?)
        .map_err(|_| "当前密码不正确".to_string())?);
    if opened.as_slice() != &session_key[..] { return Err("当前账户会话无效".into()); }
    let salt = random_bytes::<16>();
    let wrapping_key = derive(&new_password, &salt);
    let wrapped_key = encrypt(&wrapping_key, account.id.as_bytes(), &session_key[..])?;
    account.salt = hex(&salt);
    account.wrapped_key = hex(&wrapped_key);
    atomic_write(&accounts_path(&dir), &serde_json::to_vec(&accounts).map_err(|_| "无法保存账户索引")?)
}

fn uuid() -> String {
    let mut b = random_bytes::<16>();
    b[6] = (b[6] & 0x0f) | 0x40;
    b[8] = (b[8] & 0x3f) | 0x80;
    let h = hex(&b);
    format!("{}-{}-{}-{}-{}", &h[0..8], &h[8..12], &h[12..16], &h[16..20], &h[20..32])
}
fn hex(bytes: &[u8]) -> String { bytes.iter().map(|b| format!("{b:02x}")).collect() }
fn unhex(value: &str) -> Result<Vec<u8>, String> {
    if !value.is_ascii() || value.len() % 2 != 0 { return Err("账户索引损坏".into()); }
    (0..value.len()).step_by(2).map(|i| u8::from_str_radix(&value[i..i+2],16).map_err(|_| "账户索引损坏".into())).collect()
}

#[cfg_attr(mobile, tauri::mobile_entry_point)]
pub fn run() {
    let builder = tauri::Builder::default();
    #[cfg(target_os = "android")]
    let builder = builder.plugin(files::android_plugin());
    builder
        .manage(AppState::default())
        .manage(sync::DeviceAuthorization::default())
        .invoke_handler(tauri::generate_handler![register, login, get_data, save_data, logout, reset_password, change_password,
            transfer::snapshot_create, transfer::snapshot_list, transfer::snapshot_restore, transfer::export_documents, transfer::import_documents,
            sync::sync_export, sync::sync_import, sync::cloud::sync_settings, sync::cloud::sync_choose_backup,
            sync::cloud::sync_save_webdav, sync::cloud::sync_cloud, sync::oauth::sync_onedrive_begin, sync::oauth::sync_onedrive_open,
            sync::oauth::sync_onedrive_poll, sync::oauth::sync_onedrive_cancel, sync::oauth::sync_google_connect, sync::oauth::sync_disconnect])
        .run(tauri::generate_context!())
        .expect("error while running Zero Sense Scroll");
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn stale_and_cross_account_sessions_are_rejected() {
        let session = Session { username: "test".into(), account_id: "account-A".into(), token: "new-unlock".into(), last_snapshot:0, key: Some(Zeroizing::new(random_bytes::<32>())) };
        assert!(verify_session(&session, "account-A", "new-unlock").is_ok());
        assert!(verify_session(&session, "account-B", "new-unlock").is_err());
        assert!(verify_session(&session, "account-A", "old-unlock").is_err());
    }

    #[test]
    fn authenticated_cipher_rejects_other_account_and_tampering() {
        let key = random_bytes::<32>();
        let plain = "第十二章：风起\n**中文与 English**".as_bytes();
        let mut sealed = encrypt(&key, &aad("account-A"), plain).unwrap();
        assert_eq!(decrypt(&key, &aad("account-A"), &sealed).unwrap(), plain);
        assert!(decrypt(&key, &aad("account-B"), &sealed).is_err());
        assert!(decrypt(&random_bytes::<32>(), &aad("account-A"), &sealed).is_err());
        sealed[15] ^= 1;
        assert!(decrypt(&key, &aad("account-A"), &sealed).is_err());
    }

    #[test]
    fn recovery_rotation_invalidates_old_code_and_preserves_vault_key() {
        let key = random_bytes::<32>();
        let mut account = Account { username: "测试".into(), id: uuid(), salt: String::new(), wrapped_key: String::new(), recovery_salt: String::new(), wrapped_recovery: String::new() };
        let old_code = rotate_recovery(&mut account, &key).unwrap();
        let next_code = rotate_recovery(&mut account, &key).unwrap();
        let salt = unhex(&account.recovery_salt).unwrap();
        let sealed = unhex(&account.wrapped_recovery).unwrap();
        let label = format!("recovery:{}", account.id);
        assert!(decrypt(&derive(&old_code, &salt), label.as_bytes(), &sealed).is_err());
        assert_eq!(decrypt(&derive(&next_code, &salt), label.as_bytes(), &sealed).unwrap(), key);
    }

    #[test]
    fn atomic_replace_keeps_complete_ciphertext_on_disk() {
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.vault");
        let key = random_bytes::<32>();
        let old = encrypt(&key, b"vault", b"old").unwrap();
        let next = encrypt(&key, b"vault", b"new content").unwrap();
        atomic_write(&file, &old).unwrap();
        atomic_write(&file, &next).unwrap();
        assert_eq!(decrypt(&key, b"vault", &fs::read(file).unwrap()).unwrap(), b"new content");
        assert_eq!(fs::read_dir(dir.path()).unwrap().count(), 1);
    }

    #[cfg(windows)]
    #[test]
    fn atomic_replace_retries_a_temporary_windows_sharing_violation() {
        use std::os::windows::fs::OpenOptionsExt;
        use std::{thread, time::Duration};
        let dir = tempfile::tempdir().unwrap();
        let file = dir.path().join("test.vault");
        atomic_write(&file, b"old").unwrap();
        let locked = fs::OpenOptions::new().read(true).share_mode(0x1 | 0x2).open(&file).unwrap();
        let unlock = thread::spawn(move || {
            thread::sleep(Duration::from_millis(120));
            drop(locked);
        });
        atomic_write(&file, b"new").unwrap();
        unlock.join().unwrap();
        assert_eq!(fs::read(file).unwrap(), b"new");
    }

    #[test]
    fn invalid_library_is_rejected_before_replacing_vault() {
        assert!(validate_data(&json!({"version":1,"folders":[],"documents":[]})).is_ok());
        assert!(validate_data(&json!({"version":1,"folders":[],"documents":[{"id":"a","kind":"chapter","title":"章节","body":"正文","bookId":"missing"}]})).is_err());
        assert!(validate_data(&Value::Null).is_err());
        assert!(unhex("中文").is_err());
    }
}
