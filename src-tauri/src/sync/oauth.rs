use super::{cloud::{check_response, client, network_error, AccountContext, Provider, Settings}, *};
use std::time::Instant;
use zeroize::Zeroize;

pub(super) const ONEDRIVE_CLIENT: Option<&str> = option_env!("ZEROSENSE_ONEDRIVE_CLIENT_ID");
const MICROSOFT: &str = "https://login.microsoftonline.com/common/oauth2/v2.0";
const GOOGLE_TOKEN: &str = "https://oauth2.googleapis.com/token";
const GOOGLE_SCOPE: &str = "https://www.googleapis.com/auth/drive.appdata";

#[derive(Serialize, Deserialize)]
pub(super) struct Grant {
    id: String,
    pub label: String,
    client_id: String,
    client_secret: String,
    refresh_token: String,
    google_user: Option<String>,
}

impl Drop for Grant {
    fn drop(&mut self) {
        self.client_secret.zeroize();
        self.refresh_token.zeroize();
    }
}

pub(super) fn google_defaults() -> Option<(&'static str, &'static str)> {
    let id = option_env!("ZEROSENSE_GOOGLE_CLIENT_ID").filter(|id| !id.is_empty())?;
    let secret = option_env!("ZEROSENSE_GOOGLE_CLIENT_SECRET").filter(|secret| !secret.is_empty())?;
    Some((id, secret))
}

#[derive(Deserialize)]
struct Token {
    access_token: String,
    refresh_token: Option<String>,
}

impl Drop for Token {
    fn drop(&mut self) {
        self.access_token.zeroize();
        self.refresh_token.zeroize();
    }
}

async fn run_blocking<T: Send + 'static>(run: impl FnOnce() -> Result<T, String> + Send + 'static) -> Result<T, String> {
    tauri::async_runtime::spawn_blocking(run).await.map_err(|_| "授权任务中断")?
}

fn accept_token(response: Response, provider: &str) -> Result<Token, String> {
    match response.status() {
        StatusCode::BAD_REQUEST | StatusCode::UNAUTHORIZED => Err(format!("{provider} 授权无效或已过期，请重新登录")),
        _ => {
            check_response(&response, provider)?;
            response.json().map_err(network_error)
        }
    }
}

fn google_user(token: &str) -> Result<(String, String), String> {
    let response = client()?.get("https://www.googleapis.com/drive/v3/about")
        .query(&[("fields", "user(permissionId,emailAddress)")])
        .bearer_auth(token).send().map_err(network_error)?;
    check_response(&response, "Google 云端硬盘")?;
    let data: Value = response.json().map_err(network_error)?;
    let user = &data["user"];
    let id = user["permissionId"].as_str().filter(|value| !value.is_empty()).ok_or("无法识别 Google 帐号")?;
    Ok((id.to_owned(), user["emailAddress"].as_str().unwrap_or("已授权").to_owned()))
}

#[cfg(not(target_os = "android"))]
async fn open_browser(_app: &tauri::AppHandle, url: &str) -> Result<(), String> {
    open::that(url).map_err(|_| "无法打开系统浏览器".into())
}

#[cfg(target_os = "android")]
async fn open_browser(app: &tauri::AppHandle, url: &str) -> Result<(), String> {
    files::mobile_command::<()>(app, "openBrowser", json!({"url": url})).await
}

#[derive(Deserialize)]
struct DeviceCode {
    device_code: String,
    user_code: String,
    verification_uri: String,
    expires_in: u64,
    interval: u64,
}

struct PendingDevice {
    code: Zeroizing<String>,
    url: Url,
    id: String,
    client_id: String,
    session: String,
    deadline: Instant,
    poll_at: Instant,
    interval: Duration,
}

#[derive(Default)]
pub struct DeviceAuthorization(Mutex<Option<PendingDevice>>);

fn onedrive_client(value: Option<String>) -> Result<String, String> {
    let id = value.filter(|value| !value.trim().is_empty())
        .or_else(|| ONEDRIVE_CLIENT.map(str::to_owned)).ok_or("请填写 OneDrive 应用客户端 ID")?;
    let id = id.trim();
    if id.len() != 36 || !id.bytes().all(|c| c.is_ascii_hexdigit() || c == b'-') {
        return Err("OneDrive 应用客户端 ID 格式无效".into());
    }
    Ok(id.to_owned())
}

#[tauri::command]
pub async fn sync_onedrive_begin(
    app: tauri::AppHandle, state: tauri::State<'_, AppState>, pending: tauri::State<'_, DeviceAuthorization>,
    account_id: String, session_token: String, client_id: Option<String>,
) -> Result<Value, String> {
    let account = AccountContext { dir: data_dir(&app)?, state: &state, account: &account_id, token: &session_token };
    account.settings()?;
    let client_id = onedrive_client(client_id)?;
    let request_id = client_id.clone();
    let code = run_blocking(move || {
        let response = client()?.post(format!("{MICROSOFT}/devicecode")).form(&[
            ("client_id", request_id.as_str()), ("scope", "offline_access Files.ReadWrite.AppFolder"),
        ]).send().map_err(network_error)?;
        check_response(&response, "OneDrive 登录")?;
        response.json::<DeviceCode>().map_err(network_error)
    }).await?;
    let url = Url::parse(&code.verification_uri).map_err(|_| "OneDrive 登录地址无效")?;
    if url.scheme() != "https" || !matches!(url.host_str(), Some("microsoft.com" | "www.microsoft.com" | "login.microsoftonline.com"))
        || !url.username().is_empty() || url.password().is_some() {
        return Err("OneDrive 登录地址无效".into());
    }
    account.settings()?;
    let id = uuid();
    let now = Instant::now();
    let interval = Duration::from_secs(code.interval.clamp(1, 60));
    let deadline = now + Duration::from_secs(code.expires_in.min(900));
    *pending.0.lock().map_err(|_| "OneDrive 登录状态不可用")? = Some(PendingDevice {
        code: Zeroizing::new(code.device_code), id: id.clone(), url, client_id, session: session_token, deadline,
        poll_at: now + interval, interval,
    });
    Ok(json!({"id": id, "code": code.user_code, "interval": interval.as_secs()}))
}

#[tauri::command]
pub async fn sync_onedrive_open(
    app: tauri::AppHandle, pending: tauri::State<'_, DeviceAuthorization>, id: String, session_token: String,
) -> Result<(), String> {
    let url = pending.0.lock().map_err(|_| "OneDrive 登录状态不可用")?.as_ref()
        .filter(|auth| auth.id == id && auth.session == session_token)
        .map(|auth| auth.url.clone()).ok_or("OneDrive 登录已结束，请重新开始")?;
    open_browser(&app, url.as_str()).await
}

#[tauri::command]
pub async fn sync_onedrive_poll(
    app: tauri::AppHandle, state: tauri::State<'_, AppState>, pending: tauri::State<'_, DeviceAuthorization>,
    account_id: String, session_token: String, id: String,
) -> Result<Value, String> {
    let account = AccountContext { dir: data_dir(&app)?, state: &state, account: &account_id, token: &session_token };
    account.settings()?;
    let (code, client_id) = {
        let mut pending = pending.0.lock().map_err(|_| "OneDrive 登录状态不可用")?;
        let authorization = pending.as_mut().filter(|auth| auth.id == id && auth.session == session_token)
            .ok_or("OneDrive 登录已结束，请重新开始")?;
        let now = Instant::now();
        if now >= authorization.deadline {
            *pending = None;
            return Err("OneDrive 登录已超时，请重新开始".into());
        }
        if now < authorization.poll_at {
            return Ok(json!({"retry": (authorization.poll_at - now).as_secs() + 1}));
        }
        authorization.poll_at = now + authorization.interval;
        (authorization.code.clone(), authorization.client_id.clone())
    };
    let request_id = client_id.clone();
    let result = run_blocking(move || {
        let response = client()?.post(format!("{MICROSOFT}/token")).form(&[
            ("client_id", request_id.as_str()),
            ("grant_type", "urn:ietf:params:oauth:grant-type:device_code"),
            ("device_code", code.as_str()),
        ]).send().map_err(network_error)?;
        if response.status().is_success() {
            return Ok(Ok(response.json::<Token>().map_err(network_error)?));
        }
        let error: Value = response.json().map_err(network_error)?;
        Ok(Err(error["error"].as_str().unwrap_or_default().to_owned()))
    }).await?;
    let mut pending_slot = pending.0.lock().map_err(|_| "OneDrive 登录状态不可用")?;
    let authorization = pending_slot.as_mut().filter(|auth| auth.id == id && auth.session == session_token)
        .ok_or("OneDrive 登录已取消")?;
    let mut token = match result {
        Ok(token) => token,
        Err(code) if code == "authorization_pending" || code == "slow_down" => {
            if code == "slow_down" {
                authorization.interval += Duration::from_secs(5);
                authorization.poll_at = Instant::now() + authorization.interval;
            }
            return Ok(json!({"retry": authorization.interval.as_secs()}));
        }
        Err(_) => {
            *pending_slot = None;
            return Err("OneDrive 登录未完成或授权已过期，请重试".into());
        }
    };
    *pending_slot = None;
    let grant = Grant {
        id: uuid(), label: "已授权".into(), client_id, client_secret: String::new(),
        refresh_token: token.refresh_token.take().ok_or("OneDrive 未返回可保存的授权")?, google_user: None,
    };
    account.update(|settings| settings.set_grant(Provider::Onedrive, Some(grant)))?;
    Ok(json!({"connected": true}))
}

#[tauri::command]
pub fn sync_onedrive_cancel(pending: tauri::State<'_, DeviceAuthorization>, id: String, session_token: String) {
    if let Ok(mut slot) = pending.0.lock() {
        if slot.as_ref().is_some_and(|auth| auth.id == id && auth.session == session_token) { *slot = None; }
    }
}

#[cfg(not(target_os = "android"))]
fn google_desktop(id: String, secret: Zeroizing<String>) -> Result<Grant, String> {
    use base64::{engine::general_purpose::URL_SAFE_NO_PAD, Engine};
    use std::net::TcpListener;

    let listener = TcpListener::bind(("127.0.0.1", 0)).map_err(|_| "无法启动 Google 登录回调")?;
    listener.set_nonblocking(true).map_err(|_| "无法启动 Google 登录回调")?;
    let redirect = format!("http://{}/oauth/callback", listener.local_addr().map_err(|_| "本机回调地址不可用")?);
    let state = hex(&random_bytes::<32>());
    let verifier = Zeroizing::new(URL_SAFE_NO_PAD.encode(random_bytes::<32>()));
    let challenge = URL_SAFE_NO_PAD.encode(Sha256::digest(verifier.as_bytes()));
    let mut url = Url::parse("https://accounts.google.com/o/oauth2/v2/auth").map_err(|_| "Google 登录地址无效")?;
    url.query_pairs_mut().extend_pairs([
        ("client_id", id.as_str()), ("redirect_uri", redirect.as_str()), ("response_type", "code"),
        ("scope", GOOGLE_SCOPE), ("state", state.as_str()), ("code_challenge", challenge.as_str()),
        ("code_challenge_method", "S256"), ("access_type", "offline"), ("prompt", "consent select_account"),
    ]);
    open::that(url.as_str()).map_err(|_| "无法打开系统浏览器")?;
    let code = Zeroizing::new(receive_google_code(listener, &redirect, &state)?);
    let response = client()?.post(GOOGLE_TOKEN).form(&[
        ("client_id", id.as_str()), ("client_secret", secret.as_str()), ("redirect_uri", redirect.as_str()),
        ("code_verifier", verifier.as_str()), ("grant_type", "authorization_code"), ("code", code.as_str()),
    ]).send().map_err(network_error)?;
    let mut token = accept_token(response, "Google")?;
    let (user, label) = google_user(&token.access_token)?;
    Ok(Grant {
        id: uuid(), label, client_id: id, client_secret: secret.to_string(),
        refresh_token: token.refresh_token.take().ok_or("Google 未返回可保存的授权，请重新同意访问")?,
        google_user: Some(user),
    })
}

#[cfg(not(target_os = "android"))]
fn callback_query(request: &str, redirect: &str, state: &str) -> Option<Result<String, String>> {
    let mut parts = request.split_ascii_whitespace();
    if parts.next()? != "GET" { return None; }
    let query = parts.next()?.strip_prefix("/oauth/callback?")?;
    let url = Url::parse(&format!("{redirect}?{query}")).ok()?;
    let values: std::collections::HashMap<_, _> = url.query_pairs().collect();
    if values.get("state")?.as_ref() != state { return None; }
    Some(values.get("code").filter(|code| !code.is_empty()).map(|code| code.to_string())
        .ok_or_else(|| "Google 登录已取消或授权失败".into()))
}

#[cfg(not(target_os = "android"))]
fn receive_google_code(listener: std::net::TcpListener, redirect: &str, state: &str) -> Result<String, String> {
    use std::io::{BufRead, BufReader};
    let deadline = Instant::now() + Duration::from_secs(180);
    while Instant::now() < deadline {
        let mut stream = match listener.accept() {
            Ok((stream, _)) => stream,
            Err(error) if error.kind() == std::io::ErrorKind::WouldBlock => {
                std::thread::sleep(Duration::from_millis(100));
                continue;
            }
            Err(_) => return Err("Google 登录回调中断".into()),
        };
        if stream.set_read_timeout(Some(Duration::from_secs(2))).is_err()
            || stream.set_write_timeout(Some(Duration::from_secs(2))).is_err() { continue; }
        let mut request = String::new();
        if BufReader::new((&mut stream).take(4096)).read_line(&mut request).is_err() { continue; }
        let result = callback_query(&request, redirect, state);
        let (status, body) = match &result {
            Some(Ok(_)) => ("200 OK", "已收到 Google 授权，请返回零感卷轴完成连接。"),
            Some(Err(_)) => ("200 OK", "Google 授权未完成，请返回零感卷轴。"),
            None => ("400 Bad Request", "Google 登录回调无效。"),
        };
        let _ = write!(stream, "HTTP/1.1 {status}\r\nContent-Type: text/plain; charset=utf-8\r\nCache-Control: no-store\r\nReferrer-Policy: no-referrer\r\nConnection: close\r\nContent-Length: {}\r\n\r\n{body}", body.len());
        if let Some(result) = result { return result; }
    }
    Err("Google 登录超时，请重试".into())
}

#[cfg(target_os = "android")]
async fn google_android(app: &tauri::AppHandle, interactive: bool, email: Option<&str>) -> Result<Zeroizing<String>, String> {
    #[derive(Deserialize)]
    struct Access { token: String }
    let access: Access = files::mobile_command(app, "googleAuthorize", json!({
        "interactive": interactive, "scope": GOOGLE_SCOPE, "email": email
    })).await?;
    Ok(Zeroizing::new(access.token))
}

#[tauri::command]
pub async fn sync_google_connect(
    app: tauri::AppHandle, state: tauri::State<'_, AppState>, account_id: String, session_token: String,
    client_id: Option<String>, client_secret: Option<String>,
) -> Result<(), String> {
    let account = AccountContext { dir: data_dir(&app)?, state: &state, account: &account_id, token: &session_token };
    account.settings()?;
    #[cfg(not(target_os = "android"))]
    let grant = {
        let (id, secret) = match (client_id, client_secret) {
            (Some(id), Some(secret)) if !id.trim().is_empty() && !secret.trim().is_empty() => (id, secret),
            _ => google_defaults().map(|(id, secret)| (id.to_owned(), secret.to_owned()))
                .ok_or("请填写 Google 桌面 OAuth 客户端 ID 和密钥")?,
        };
        let secret = Zeroizing::new(secret);
        run_blocking(move || google_desktop(id.trim().to_owned(), secret)).await?
    };
    #[cfg(target_os = "android")]
    let grant = {
        let _ = (client_id, client_secret);
        let token = google_android(&app, true, None).await?;
        let (user, label) = run_blocking(move || google_user(&token)).await?;
        if !label.contains('@') { return Err("无法识别 Google 帐号邮箱".into()); }
        Grant {
            id: uuid(), label, google_user: Some(user), refresh_token: String::new(),
            client_id: String::new(), client_secret: String::new(),
        }
    };
    account.update(|settings| settings.set_grant(Provider::Google, Some(grant)))?;
    Ok(())
}

pub(super) async fn authorized_token(
    _app: &tauri::AppHandle, account: &AccountContext<'_>, provider: Provider, settings: &Settings,
) -> Result<Zeroizing<String>, String> {
    let grant = settings.grant(provider).ok_or("请先登录并授权云盘")?;
    #[cfg(target_os = "android")]
    if provider == Provider::Google {
        let access = google_android(_app, false, Some(&grant.label)).await?;
        let verify = access.clone();
        let (user, _) = run_blocking(move || google_user(&verify)).await?;
        if grant.google_user.as_deref() != Some(user.as_str()) {
            return Err("Google 帐号已切换，请重新授权".into());
        }
        return Ok(access);
    }

    let id = grant.client_id.clone();
    let secret = Zeroizing::new(grant.client_secret.clone());
    let refresh = Zeroizing::new(grant.refresh_token.clone());
    let mut token = run_blocking(move || {
        let (endpoint, label) = if provider == Provider::Onedrive {
            (format!("{MICROSOFT}/token"), "OneDrive")
        } else { (GOOGLE_TOKEN.to_owned(), "Google") };
        let mut form = vec![("client_id", id.as_str()), ("refresh_token", refresh.as_str()), ("grant_type", "refresh_token")];
        if provider == Provider::Google { form.push(("client_secret", secret.as_str())); }
        let response = client()?.post(endpoint).form(&form).send().map_err(network_error)?;
        accept_token(response, label)
    }).await?;
    account.update(|settings| {
        let current = match provider {
            Provider::Onedrive => settings.onedrive.as_mut(),
            Provider::Google => settings.google.as_mut(),
            Provider::Webdav => None,
        }.filter(|saved| saved.id == grant.id && saved.refresh_token == grant.refresh_token)
            .ok_or("云盘授权已变化，请重试")?;
        if let Some(refresh) = token.refresh_token.take() {
            current.refresh_token.zeroize();
            current.refresh_token = refresh;
        }
        Ok(())
    })?;
    Ok(Zeroizing::new(std::mem::take(&mut token.access_token)))
}

#[tauri::command]
pub async fn sync_disconnect(
    app: tauri::AppHandle, state: tauri::State<'_, AppState>, account_id: String, session_token: String, provider: Provider,
) -> Result<(), String> {
    let account = AccountContext { dir: data_dir(&app)?, state: &state, account: &account_id, token: &session_token };
    let settings = account.settings()?;
    let Some(grant) = settings.grant(provider) else { return Ok(()); };
    if provider == Provider::Google {
        #[cfg(target_os = "android")]
        files::mobile_command::<()>(&app, "googleRevoke", json!({"scope": GOOGLE_SCOPE, "email": grant.label})).await?;
        #[cfg(not(target_os = "android"))]
        {
            let refresh = Zeroizing::new(grant.refresh_token.clone());
            run_blocking(move || {
                let response = client()?.post("https://oauth2.googleapis.com/revoke")
                    .form(&[("token", refresh.as_str())]).send().map_err(network_error)?;
                if response.status() == StatusCode::BAD_REQUEST { return Ok(()); }
                check_response(&response, "Google")
            }).await?;
        }
    }
    account.update(|settings| {
        if settings.grant(provider).is_some_and(|saved| saved.id == grant.id) {
            settings.set_grant(provider, None)?;
        }
        Ok(())
    })?;
    Ok(())
}

#[cfg(all(test, not(target_os = "android")))]
mod tests {
    use super::*;

    #[test]
    fn google_callback_requires_matching_state_and_path() {
        let redirect = "http://127.0.0.1:1234/oauth/callback";
        assert!(callback_query("GET /oauth/callback?code=abc&state=wrong HTTP/1.1", redirect, "right").is_none());
        assert!(callback_query("GET /other?code=abc&state=right HTTP/1.1", redirect, "right").is_none());
        assert_eq!(callback_query("GET /oauth/callback?code=a%2Bb&state=right HTTP/1.1", redirect, "right").unwrap().unwrap(), "a+b");
    }
}
