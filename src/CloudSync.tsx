import { useEffect, useRef, useState, type MutableRefObject } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Cloud, X } from "lucide-react";
import Modal from "./Modal";

type Provider = "local" | "webdav" | "onedrive" | "google";
type Action = "upload" | "download" | "import";
type Connection = { url: string; username: string };
type Settings = {
  backup: string | null;
  webdav: Connection | null;
  onedrive: string | null;
  google: string | null;
  onedriveConfigured: boolean;
  googleConfigured: boolean;
};
type DeviceLogin = { id: string; code: string; interval: number };
type Notice = { title: string; message: string; retry?: () => void };
type Props = {
  accountId: string;
  sessionToken: string;
  flush: () => Promise<void>;
  reload: () => Promise<void>;
  busyRef: MutableRefObject<boolean>;
};

export default function CloudSync({ accountId, sessionToken, flush, reload, busyRef }: Props) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [provider, setProvider] = useState<Provider>("local");
  const [settings, setSettings] = useState<Settings | null>(null);
  const [remind, setRemind] = useState(false);
  const [passphrase, setPassphrase] = useState("");
  const [url, setUrl] = useState("");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [clientId, setClientId] = useState("");
  const [clientSecret, setClientSecret] = useState("");
  const [notice, setNotice] = useState<Notice | null>(null);
  const [confirm, setConfirm] = useState<Action | null>(null);
  const [device, setDevice] = useState<DeviceLogin | null>(null);
  const activeDevice = useRef<string | null>(null);
  const credentials = { accountId, sessionToken };

  function applySettings(value: Settings) {
    setSettings(value);
    setUrl(value.webdav?.url ?? "");
    setUsername(value.webdav?.username ?? "");
  }

  useEffect(() => {
    let active = true;
    setSettings(null);
    setRemind(false);
    void invoke<Settings>("sync_settings", { accountId, sessionToken }).then((value) => {
      if (!active || !value) return;
      applySettings(value);
      setRemind(!value.backup);
    }).catch((error: unknown) => {
      if (active) setNotice({ title: "读取云同步设置失败", message: String(error) });
    });
    return () => {
      active = false;
      if (activeDevice.current) {
        void invoke("sync_onedrive_cancel", { id: activeDevice.current, sessionToken }).catch(() => {});
        activeDevice.current = null;
      }
    };
  }, [accountId, sessionToken]);

  useEffect(() => {
    if (!device) return;
    let active = true;
    let timer: ReturnType<typeof setTimeout>;
    async function poll() {
      if (!device || !active) return;
      try {
        const result = await invoke<{ connected?: boolean; retry?: number }>("sync_onedrive_poll", {
          accountId, sessionToken, id: device.id,
        });
        if (!active) return;
        if (!result.connected) {
          timer = setTimeout(() => void poll(), (result.retry ?? device.interval) * 1000);
          return;
        }
        const updated = await invoke<Settings>("sync_settings", { accountId, sessionToken });
        if (!active) return;
        setSettings(updated);
        if (active) setNotice({ title: "授权成功", message: "已保存 OneDrive 授权，可以上传和下载。" });
      } catch (error) {
        if (active) setNotice({ title: "OneDrive 登录失败", message: String(error) });
      }
      if (active) {
        activeDevice.current = null;
        setDevice(null);
      }
    }
    timer = setTimeout(() => void poll(), device.interval * 1000);
    return () => { active = false; clearTimeout(timer); };
  }, [accountId, sessionToken, device]);

  async function task(title: string, operation: () => Promise<void>) {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    try {
      await operation();
    } catch (error) {
      setNotice({ title, message: String(error) });
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  }

  function close() {
    if (busyRef.current) return;
    if (activeDevice.current) {
      void invoke("sync_onedrive_cancel", { id: activeDevice.current, sessionToken }).catch(() => {});
      activeDevice.current = null;
      setDevice(null);
    }
    setOpen(false);
    setPassword("");
    setPassphrase("");
    setClientId("");
    setClientSecret("");
    setConfirm(null);
    if (settings) applySettings(settings);
  }

  function chooseBackup() {
    void task("设置备份目录失败", async () => {
      const updated = await invoke<Settings | null>("sync_choose_backup", credentials);
      if (!updated) return;
      setSettings(updated);
      setRemind(false);
    });
  }

  function saveWebdav() {
    void task("保存 WebDAV 失败", async () => {
      const updated = await invoke<Settings>("sync_save_webdav", {
        ...credentials, url, username, password: password || null,
      });
      applySettings(updated);
      setPassword("");
      setNotice({ title: "连接信息已保存", message: "可以使用此 WebDAV 连接上传和下载。" });
    });
  }

  function openOneDrive() {
    void task("打开 OneDrive 登录页失败", async () => {
      await invoke("sync_onedrive_open", { id: activeDevice.current, sessionToken });
    });
  }

  function authorize() {
    void task("云盘授权失败", async () => {
      if (provider === "onedrive") {
        const login = await invoke<DeviceLogin>("sync_onedrive_begin", { ...credentials, clientId: clientId || null });
        activeDevice.current = login.id;
        setDevice(login);
        await invoke("sync_onedrive_open", { id: login.id, sessionToken });
        return;
      }
      await invoke("sync_google_connect", { ...credentials, clientId: clientId || null, clientSecret: clientSecret || null });
      setSettings(await invoke<Settings>("sync_settings", credentials));
      setClientSecret("");
      setNotice({ title: "授权成功", message: "已保存 Google 云端硬盘授权，可以上传和下载。" });
    });
  }

  function disconnect() {
    void task("取消授权失败", async () => {
      await invoke("sync_disconnect", { ...credentials, provider });
      setSettings(await invoke<Settings>("sync_settings", credentials));
    });
  }

  async function finishDownload(backup: string | null) {
    try {
      await reload();
      setNotice({ title: "下载完成", message: "已更新本机文库。下载前的加密备份保存在 " + backup + "。" });
    } catch (error) {
      setNotice({
        title: "下载已完成，界面刷新失败",
        message: "备份保存在 " + backup + "。请重试加载已写入本机的文库。" + String(error),
        retry: () => void task("界面刷新失败", () => finishDownload(backup)),
      });
    }
  }

  function transfer(action: Action | "export") {
    setConfirm(null);
    const labels = { upload: "上传", download: "下载", import: "导入", export: "导出" };
    const label = labels[action];
    void task(label + "失败", async () => {
      await flush();
      if (action === "import" || action === "export") {
        const done = await invoke<boolean>(`sync_${action}`, { ...credentials, passphrase });
        if (!done) return;
        if (action === "import") await reload();
        setNotice({
          title: label + "完成",
          message: action === "import" ? "已导入加密文库，原文库已保存为本机快照。" : "已导出加密同步包。",
        });
        return;
      }
      const backup = await invoke<string | null>("sync_cloud", { ...credentials, provider, direction: action, passphrase });
      if (action === "download") await finishDownload(backup);
      else setNotice({ title: "上传完成", message: "已上传加密文库。" });
    });
  }

  const davChanged = url !== (settings?.webdav?.url ?? "") ||
    username !== (settings?.webdav?.username ?? "") || !!password;
  const cloudProvider = provider === "onedrive" || provider === "google" ? provider : null;
  const grant = cloudProvider ? settings?.[cloudProvider] : null;
  const requiresClient = cloudProvider === "onedrive" ? !settings?.onedriveConfigured : !settings?.googleConfigured;
  const ready = [...passphrase].length >= 8 && (provider === "local" ||
    (provider === "webdav" ? !!settings?.webdav && !davChanged : !!grant));

  return <>
    <button className="vault-tools-button" onClick={() => setOpen(true)}><Cloud size={14} />多端同步</button>
    {remind && !open && <Modal label="设置下载备份目录" onCancel={() => { if (!busy) setRemind(false); }}>
      <section className="vault-tools-dialog sync-dialog">
        <h2>设置下载备份目录</h2>
        <p>从云端下载会替换本机文库。请先选择目录，以便在替换前保存加密备份。</p>
        <div className="tools-controls">
          <button className="primary-button" disabled={busy} onClick={chooseBackup}>选择目录</button>
          <button className="secondary-button" disabled={busy} onClick={() => setRemind(false)}>稍后设置</button>
        </div>
      </section>
    </Modal>}
    {open && <Modal label="多端同步" onCancel={close}>
      <section className="vault-tools-dialog sync-dialog">
        <button className="dialog-close" aria-label="关闭" disabled={busy} onClick={close}><X size={16} /></button>
        <h2>多端同步</h2>
        <p className="tools-description">同步包包含文稿、小说、章节、分组和快捷键。请在每台设备使用同一个同步口令。</p>
        <fieldset disabled={busy || !!device || !!confirm}>
          <legend>同步方式</legend>
          <div className="sync-fields">
            <label>方式<select value={provider} onChange={(event) => {
              setProvider(event.target.value as Provider);
              setClientId("");
              setClientSecret("");
            }}>
              <option value="local">本地加密导入导出</option>
              <option value="webdav">WebDAV</option>
              <option value="onedrive">OneDrive</option>
              <option value="google">Google 云端硬盘</option>
            </select></label>
            {provider === "webdav" && <>
              <label>WebDAV 文件地址<input value={url} type="url" placeholder="https://…/zerosense.zsv"
                onChange={(event) => setUrl(event.target.value)} /></label>
              <label>WebDAV 用户名<input value={username} autoComplete="off"
                onChange={(event) => setUsername(event.target.value)} /></label>
              <label>WebDAV 密码<input value={password} type="password" autoComplete="off"
                placeholder={settings?.webdav ? "留空沿用原密码（地址和用户名相同）" : ""}
                onChange={(event) => setPassword(event.target.value)} /></label>
              <button type="button" className="secondary-button" disabled={!settings || !url.trim() || !davChanged}
                onClick={saveWebdav}>保存连接信息</button>
            </>}
            {cloudProvider && <>
              <p>{grant ? `已连接 · ${grant === "已授权" ? (cloudProvider === "onedrive" ? "OneDrive" : "Google 云端硬盘") : grant}` : "请登录云盘并授权访问应用的同步目录。"}</p>
              {requiresClient && !grant && <>
                <label>OAuth 客户端 ID<input value={clientId} autoComplete="off" onChange={(event) => setClientId(event.target.value)} /></label>
                {cloudProvider === "google" && <label>桌面 OAuth 客户端密钥<input type="password" value={clientSecret} autoComplete="off"
                  onChange={(event) => setClientSecret(event.target.value)} /></label>}
              </>}
              <div className="tools-controls">
                {grant
                  ? <button type="button" className="secondary-button" onClick={disconnect}>取消授权</button>
                  : <button type="button" className="secondary-button"
                    disabled={!settings || (requiresClient && (!clientId.trim() || (cloudProvider === "google" && !clientSecret.trim())))}
                    onClick={authorize}>登录并授权</button>}
              </div>
            </>}
            <label>同步口令<input value={passphrase} type="password" autoComplete="new-password"
              minLength={8} placeholder="至少 8 个字符" onChange={(event) => setPassphrase(event.target.value)} /></label>
            {provider !== "local" && <div>
              <p>下载备份目录：{settings?.backup ?? "尚未设置"}</p>
              <button type="button" className="secondary-button" onClick={chooseBackup}>{settings?.backup ? "更改目录" : "选择目录"}</button>
            </div>}
          </div>
          <div className="tools-controls">
            {provider === "local" ? <>
              <button type="button" className="primary-button" disabled={!ready} onClick={() => transfer("export")}>导出同步包</button>
              <button type="button" className="secondary-button" disabled={!ready} onClick={() => setConfirm("import")}>导入同步包</button>
            </> : <>
              <button type="button" className="primary-button" disabled={!ready} onClick={() => setConfirm("upload")}>上传</button>
              <button type="button" className="secondary-button" disabled={!ready || !settings?.backup} onClick={() => setConfirm("download")}>下载</button>
            </>}
          </div>
        </fieldset>
        {device && <div className="restore-confirm">
          <strong>在浏览器输入 OneDrive 登录代码</strong>
          <p><code>{device.code}</code></p>
          <div className="tools-controls">
            <button className="secondary-button" disabled={busy} onClick={openOneDrive}>重新打开登录页</button>
            <button className="secondary-button" disabled={busy} onClick={() => {
              void invoke("sync_onedrive_cancel", { id: device.id, sessionToken }).catch(() => {});
              activeDevice.current = null;
              setDevice(null);
            }}>取消登录</button>
          </div>
        </div>}
        {confirm && <div className="restore-confirm">
          <strong>{confirm === "upload" ? "上传本机文库并覆盖云端同步包？" : "替换本机文库？"}</strong>
          {confirm !== "upload" && <p>{confirm === "import" ? "导入前会创建本机快照。" : `下载前的加密备份将保存到 ${settings?.backup}。`}</p>}
          <button className="primary-button" disabled={busy} onClick={() => transfer(confirm)}>确认{confirm === "upload" ? "上传" : confirm === "download" ? "下载" : "导入"}</button>
          <button className="secondary-button" disabled={busy} onClick={() => setConfirm(null)}>取消</button>
        </div>}
        {busy && <p role="status">正在处理…</p>}
      </section>
    </Modal>}
    {notice && <Modal label={notice.title} onCancel={() => { if (!notice.retry) setNotice(null); }}>
      <section className="vault-tools-dialog sync-dialog">
        <h2>{notice.title}</h2>
        <p role="status" style={{ overflowWrap: "anywhere" }}>{notice.message}</p>
        <button className="primary-button" disabled={busy} onClick={notice.retry ?? (() => setNotice(null))}>{notice.retry ? "重试刷新" : "确定"}</button>
      </section>
    </Modal>}
  </>;
}
