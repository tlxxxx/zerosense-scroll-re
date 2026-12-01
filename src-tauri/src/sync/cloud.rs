use super::*;
use reqwest::header::LOCATION;
use zeroize::Zeroize;

#[derive(Clone, Copy, Deserialize, Serialize, PartialEq, Eq)]
#[serde(rename_all = "lowercase")]
pub enum Provider { Webdav, Onedrive, Google }

#[derive(Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum Direction { Upload, Download }

#[derive(Serialize, Deserialize)]
pub struct WebDav {
    url: String,
    username: String,
    password: String,
}

impl Drop for WebDav {
    fn drop(&mut self) { self.password.zeroize(); }
}

#[derive(Default, Serialize, Deserialize)]
pub(super) struct Settings {
    pub backup: Option<files::BackupDirectory>,
    webdav: Option<WebDav>,
    pub onedrive: Option<oauth::Grant>,
    pub google: Option<oauth::Grant>,
}

impl Settings {
    pub fn grant(&self, provider: Provider) -> Option<&oauth::Grant> {
        match provider {
            Provider::Onedrive => self.onedrive.as_ref(),
            Provider::Google => self.google.as_ref(),
            Provider::Webdav => None,
        }
    }

    pub fn set_grant(&mut self, provider: Provider, grant: Option<oauth::Grant>) -> Result<(), String> {
        match provider {
            Provider::Onedrive => self.onedrive = grant,
            Provider::Google => self.google = grant,
            Provider::Webdav => return Err("WebDAV 使用连接信息".into()),
        }
        Ok(())
    }
}

pub(super) struct AccountContext<'a> {
    pub dir: PathBuf,
    pub state: &'a AppState,
    pub account: &'a str,
    pub token: &'a str,
}

impl AccountContext<'_> {
    pub fn settings(&self) -> Result<Settings, String> { self.access_settings(|_| Ok(()), false) }

    pub fn update(&self, change: impl FnOnce(&mut Settings) -> Result<(), String>) -> Result<Settings, String> {
        self.access_settings(change, true)
    }

    fn access_settings(&self, change: impl FnOnce(&mut Settings) -> Result<(), String>, write: bool) -> Result<Settings, String> {
        let active = self.state.0.lock().map_err(|_| "账户状态不可用")?;
        let session = active.as_ref().ok_or("请先登录")?;
        verify_session(session, self.account, self.token)?;
        let key = session.key.as_ref().ok_or("请先登录")?;
        let path = self.dir.join(format!("{}.cloud-settings", self.account));
        let label = format!("cloud-settings:{}", self.account);
        let mut settings = match fs::read(&path) {
            Ok(bytes) => {
                let plain = Zeroizing::new(decrypt(key, label.as_bytes(), &bytes)?);
                serde_json::from_slice(&plain).map_err(|_| "云同步设置无法读取")?
            }
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Settings::default(),
            Err(_) => return Err("无法读取云同步设置".into()),
        };
        change(&mut settings)?;
        if write {
            let plain = Zeroizing::new(serde_json::to_vec(&settings).map_err(|_| "无法保存云同步设置")?);
            atomic_write(&path, &encrypt(key, label.as_bytes(), &plain)?)?;
        }
        Ok(settings)
    }
}

fn overview(settings: &Settings) -> Value {
    json!({
        "backup": settings.backup.as_ref().map(|dir| &dir.label),
        "webdav": settings.webdav.as_ref().map(|dav| json!({"url": dav.url, "username": dav.username})),
        "onedrive": settings.onedrive.as_ref().map(|grant| &grant.label),
        "google": settings.google.as_ref().map(|grant| &grant.label),
        "onedriveConfigured": oauth::ONEDRIVE_CLIENT.is_some_and(|id| !id.is_empty()),
        "googleConfigured": cfg!(target_os = "android") || oauth::google_defaults().is_some()
    })
}

#[tauri::command]
pub fn sync_settings(
    app: tauri::AppHandle, state: tauri::State<'_, AppState>, account_id: String, session_token: String,
) -> Result<Value, String> {
    let account = AccountContext { dir: data_dir(&app)?, state: &state, account: &account_id, token: &session_token };
    Ok(overview(&account.settings()?))
}

#[tauri::command]
pub async fn sync_choose_backup(
    app: tauri::AppHandle, state: tauri::State<'_, AppState>, account_id: String, session_token: String,
) -> Result<Option<Value>, String> {
    let account = AccountContext { dir: data_dir(&app)?, state: &state, account: &account_id, token: &session_token };
    account.settings()?;
    let Some(directory) = files::choose_backup(&app).await? else { return Ok(None); };
    let settings = account.update(|settings| { settings.backup = Some(directory); Ok(()) })?;
    Ok(Some(overview(&settings)))
}

fn webdav_url(value: &str) -> Result<Url, String> {
    let url = Url::parse(value.trim()).map_err(|_| "请输入完整的 WebDAV 同步文件地址")?;
    let local = matches!(url.host_str(), Some("localhost" | "127.0.0.1" | "[::1]"));
    if !(url.scheme() == "https" || (local && url.scheme() == "http"))
        || url.host_str().is_none() || !url.username().is_empty() || url.password().is_some()
        || url.fragment().is_some() || url.path().ends_with('/') {
        return Err("WebDAV 需要 HTTPS 文件地址，账号密码请填在对应输入框".into());
    }
    Ok(url)
}

#[tauri::command]
pub fn sync_save_webdav(
    app: tauri::AppHandle, state: tauri::State<'_, AppState>, account_id: String, session_token: String,
    url: String, username: String, password: Option<String>,
) -> Result<Value, String> {
    let url = webdav_url(&url)?.to_string();
    let account = AccountContext { dir: data_dir(&app)?, state: &state, account: &account_id, token: &session_token };
    let settings = account.update(|settings| {
        let password = password.or_else(|| settings.webdav.as_ref()
            .filter(|dav| dav.url == url && dav.username == username)
            .map(|dav| dav.password.clone())).unwrap_or_default();
        settings.webdav = Some(WebDav { url, username, password });
        Ok(())
    })?;
    Ok(overview(&settings))
}

pub(super) fn client() -> Result<Client, String> {
    Client::builder().redirect(reqwest::redirect::Policy::none())
        .connect_timeout(Duration::from_secs(12)).timeout(Duration::from_secs(90))
        .build().map_err(network_error)
}

pub(super) fn network_error(error: reqwest::Error) -> String {
    format!("云服务连接失败（{}）", error.without_url())
}

pub(super) fn check_response(response: &Response, provider: &str) -> Result<(), String> {
    match response.status() {
        status if status.is_success() => Ok(()),
        StatusCode::NOT_FOUND => Err(format!("{provider} 找不到同步包或同步目录")),
        StatusCode::UNAUTHORIZED | StatusCode::FORBIDDEN => Err(format!("{provider} 拒绝访问，请检查连接信息或重新授权")),
        StatusCode::PRECONDITION_FAILED | StatusCode::CONFLICT => Err(format!("{provider} 文件已变化或目录不可用，请重试")),
        status => Err(format!("{provider} 返回 HTTP {}", status.as_u16())),
    }
}

fn strong_etag(response: &Response) -> Option<&reqwest::header::HeaderValue> {
    response.headers().get(ETAG).filter(|tag| {
        tag.to_str().is_ok_and(|value| value.len() >= 2 && value.starts_with('"') && value.ends_with('"'))
    })
}

fn webdav_transfer(client: &Client, dav: &WebDav, upload: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    let url = webdav_url(&dav.url)?;
    let auth = |request: reqwest::blocking::RequestBuilder| {
        if dav.username.is_empty() { request } else { request.basic_auth(&dav.username, Some(&dav.password)) }
    };
    let Some(bytes) = upload else {
        let response = auth(client.get(url)).send().map_err(network_error)?;
        check_response(&response, "WebDAV")?;
        return read_package(response);
    };

    let remote = auth(client.head(url.clone())).send().map_err(network_error)?;
    let remote = if matches!(remote.status(), StatusCode::METHOD_NOT_ALLOWED | StatusCode::NOT_IMPLEMENTED)
        || (remote.status().is_success() && strong_etag(&remote).is_none()) {
        auth(client.get(url.clone())).send().map_err(network_error)?
    } else { remote };
    let mut request = auth(client.put(url)).header(CONTENT_TYPE, "application/octet-stream");
    if remote.status() == StatusCode::NOT_FOUND {
        request = request.header(IF_NONE_MATCH, "*");
    } else {
        check_response(&remote, "WebDAV")?;
        let tag = strong_etag(&remote).ok_or("WebDAV 未提供强 ETag，无法安全覆盖云端文件")?;
        request = request.header(IF_MATCH, tag);
    }
    check_response(&request.body(bytes).send().map_err(network_error)?, "WebDAV")?;
    Ok(Vec::new())
}

const GRAPH_ROOT: &str = "https://graph.microsoft.com/v1.0/me/drive";
const DRIVE_ROOT: &str = "https://www.googleapis.com/drive/v3";
const DRIVE_UPLOAD: &str = "https://www.googleapis.com/upload/drive/v3/files";
const FILENAME: &str = "zerosense.zsv";

fn url_with_segment(root: &str, id: &str) -> Result<Url, String> {
    let mut url = Url::parse(root).map_err(|_| "云端地址无效")?;
    if id.is_empty() { return Err("云端文件标识无效".into()); }
    url.path_segments_mut().map_err(|_| "云端地址无效")?.push(id);
    Ok(url)
}

fn location(response: &Response) -> Result<Url, String> {
    let url = response.headers().get(LOCATION).and_then(|value| value.to_str().ok())
        .and_then(|value| Url::parse(value).ok())
        .ok_or("云服务未返回有效的传输地址")?;
    if url.scheme() != "https" || url.host_str().is_none() || !url.username().is_empty() || url.password().is_some() {
        return Err("云服务传输地址无效".into());
    }
    Ok(url)
}

fn onedrive(client: &Client, token: &str, upload: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    let root = client.get(format!("{GRAPH_ROOT}/special/approot")).bearer_auth(token).send().map_err(network_error)?;
    check_response(&root, "OneDrive")?;
    let root: Value = root.json().map_err(network_error)?;
    let id = root["id"].as_str().ok_or("OneDrive 未返回应用目录标识")?;
    let root = url_with_segment(&format!("{GRAPH_ROOT}/items"), id)?;
    let url = format!("{root}:/{FILENAME}:/content");
    if let Some(bytes) = upload {
        let response = client.put(url).bearer_auth(token).header(CONTENT_TYPE, "application/octet-stream")
            .body(bytes).send().map_err(network_error)?;
        check_response(&response, "OneDrive")?;
        return Ok(Vec::new());
    }
    let mut response = client.get(url).bearer_auth(token).send().map_err(network_error)?;
    if response.status() == StatusCode::FOUND {
        response = client.get(location(&response)?).send().map_err(network_error)?;
    }
    check_response(&response, "OneDrive")?;
    read_package(response)
}

fn google(client: &Client, token: &str, upload: Option<Vec<u8>>) -> Result<Vec<u8>, String> {
    let name_filter = format!("name = '{FILENAME}'");
    let mut page_token = String::new();
    let id = loop {
        let list = client.get(format!("{DRIVE_ROOT}/files")).bearer_auth(token).query(&[
            ("spaces", "appDataFolder"), ("q", &name_filter), ("fields", "nextPageToken,files(id)"),
            ("orderBy", "modifiedTime desc"),
        ]);
        let list = if page_token.is_empty() { list } else { list.query(&[("pageToken", &page_token)]) };
        let list = list.send().map_err(network_error)?;
        check_response(&list, "Google 云端硬盘")?;
        let list: Value = list.json().map_err(network_error)?;
        let files = list["files"].as_array().ok_or("Google 云端硬盘返回的文件列表无效")?;
        if let Some(file) = files.first() {
            break Some(file["id"].as_str().ok_or("Google 云端硬盘返回的文件标识无效")?.to_owned());
        }
        match list["nextPageToken"].as_str() {
            Some(next) if !next.is_empty() && next != page_token => page_token = next.to_owned(),
            _ => break None,
        }
    };
    if let Some(bytes) = upload {
        let request = if let Some(id) = id {
            client.patch(url_with_segment(DRIVE_UPLOAD, &id)?).json(&json!({}))
        } else {
            client.post(DRIVE_UPLOAD).json(&json!({"name": FILENAME, "parents": ["appDataFolder"]}))
        };
        let session = request.bearer_auth(token).query(&[("uploadType", "resumable")])
            .header("X-Upload-Content-Type", "application/octet-stream")
            .header("X-Upload-Content-Length", bytes.len())
            .send().map_err(network_error)?;
        check_response(&session, "Google 云端硬盘")?;
        let endpoint = location(&session)?;
        if endpoint.host_str() != Some("www.googleapis.com") {
            return Err("Google 云端硬盘上传地址无效".into());
        }
        let response = client.put(endpoint).header(CONTENT_TYPE, "application/octet-stream")
            .body(bytes).send().map_err(network_error)?;
        check_response(&response, "Google 云端硬盘")?;
        return Ok(Vec::new());
    }

    let id = id.ok_or("Google 云端硬盘中没有同步包，请先在原设备上传")?;
    let response = client.get(url_with_segment(&format!("{DRIVE_ROOT}/files"), &id)?)
        .query(&[("alt", "media")]).bearer_auth(token).send().map_err(network_error)?;
    check_response(&response, "Google 云端硬盘")?;
    read_package(response)
}

#[tauri::command]
pub async fn sync_cloud(
    app: tauri::AppHandle, state: tauri::State<'_, AppState>, account_id: String, session_token: String,
    provider: Provider, direction: Direction, passphrase: String,
) -> Result<Option<String>, String> {
    let passphrase = Zeroizing::new(passphrase);
    validate_password(&passphrase)?;
    let account = AccountContext { dir: data_dir(&app)?, state: &state, account: &account_id, token: &session_token };
    let mut settings = account.settings()?;
    let downloading = matches!(direction, Direction::Download);
    let backup = if downloading {
        Some(settings.backup.take().ok_or("请先设置下载备份目录")?)
    } else { None };
    if provider == Provider::Webdav && settings.webdav.is_none() { return Err("请先保存 WebDAV 连接信息".into()); }
    let access = if provider == Provider::Webdav { None } else { Some(oauth::authorized_token(&app, &account, provider, &settings).await?) };
    let current = checked_load(&account.dir, &state, &account_id, &session_token)?;
    let expected = if downloading { Some(document_digest(&current)?) } else { None };
    let update = tauri::async_runtime::spawn_blocking(move || {
        let client = client()?;
        let upload = if downloading { None } else { Some(seal(&current, &passphrase)?) };
        let result = match provider {
            Provider::Webdav => webdav_transfer(&client, settings.webdav.as_ref().ok_or("请先保存 WebDAV 连接信息")?, upload),
            Provider::Onedrive => onedrive(&client, access.as_deref().map(String::as_str).ok_or("请先授权 OneDrive")?, upload),
            Provider::Google => google(&client, access.as_deref().map(String::as_str).ok_or("请先授权 Google 云端硬盘")?, upload),
        }?;
        if downloading {
            let incoming = unseal(&result, &passphrase)?;
            Ok::<_, String>(Some((incoming, seal(&current, &passphrase)?)))
        } else { Ok(None) }
    }).await.map_err(|_| "云同步任务中断")??;

    if let (Some((incoming, bytes)), Some(directory), Some(expected)) = (update, backup, expected) {
        let name = format!("零感卷轴-下载前备份-{}-{}.zsv", transfer::now(), uuid());
        let location = files::write_backup(&app, &directory, &name, &bytes).await?;
        replace_library(&account.dir, &state, &account_id, &session_token, &expected, &incoming, true)?;
        return Ok(Some(location));
    }
    Ok(None)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn webdav_address_keeps_credentials_out_of_the_url() {
        assert!(webdav_url("http://example.org/vault.zsv").is_err());
        assert!(webdav_url("https://user:secret@example.org/vault.zsv").is_err());
        assert!(webdav_url("https://dav.example.org/vault.zsv").is_ok());
    }

    #[test]
    fn cloud_item_ids_are_encoded_as_one_path_segment() {
        assert_eq!(url_with_segment(DRIVE_UPLOAD, "one/two?three").unwrap().as_str(),
            "https://www.googleapis.com/upload/drive/v3/files/one%2Ftwo%3Fthree");
    }

    #[test]
    fn webdav_upload_uses_conditional_put_and_download_only_reads() {
        use std::{io::{BufRead, BufReader}, net::TcpListener};

        let listener = TcpListener::bind(("127.0.0.1", 0)).unwrap();
        let dav = WebDav {
            url: format!("http://{}/vault.zsv", listener.local_addr().unwrap()),
            username: "writer".into(), password: "test-only".into(),
        };
        let server = std::thread::spawn(move || {
            for (method, response) in [
                ("HEAD", "HTTP/1.1 200 OK\r\nETag: \"revision-1\"\r\nContent-Length: 4\r\nConnection: close\r\n\r\n"),
                ("PUT", "HTTP/1.1 204 No Content\r\nConnection: close\r\n\r\n"),
                ("GET", "HTTP/1.1 200 OK\r\nContent-Length: 4\r\nConnection: close\r\n\r\npack"),
            ] {
                let (mut stream, _) = listener.accept().unwrap();
                stream.set_read_timeout(Some(Duration::from_secs(5))).unwrap();
                let mut reader = BufReader::new(&mut stream);
                let mut line = String::new();
                reader.read_line(&mut line).unwrap();
                assert_eq!(line, format!("{method} /vault.zsv HTTP/1.1\r\n"));
                let mut headers = String::new();
                loop {
                    line.clear();
                    assert!(reader.read_line(&mut line).unwrap() > 0);
                    if line == "\r\n" { break; }
                    headers.push_str(&line.to_ascii_lowercase());
                }
                assert!(headers.contains("authorization: basic "));
                if method == "PUT" {
                    assert!(headers.contains("if-match: \"revision-1\""));
                    let mut body = [0; 4];
                    reader.read_exact(&mut body).unwrap();
                    assert_eq!(&body, b"pack");
                }
                stream.write_all(response.as_bytes()).unwrap();
            }
        });
        let client = Client::builder()
            .no_proxy()
            .pool_max_idle_per_host(0)
            .timeout(Duration::from_secs(10))
            .build()
            .unwrap();
        webdav_transfer(&client, &dav, Some(b"pack".to_vec())).unwrap();
        assert_eq!(webdav_transfer(&client, &dav, None).unwrap(), b"pack");
        server.join().unwrap();
    }
}
