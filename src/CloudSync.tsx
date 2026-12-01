import { useState, type MutableRefObject } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Cloud, X } from "lucide-react";
import Modal from "./Modal";

type Result = {
  status: "uploaded" | "downloaded" | "equal" | "conflict";
  localHash: string;
  remoteHash: string | null;
  baselineRecorded: boolean;
};
type Props = {
  accountId: string;
  sessionToken: string;
  flush: () => Promise<void>;
  reload: () => Promise<void>;
  busyRef: MutableRefObject<boolean>;
};
const messages = {
  uploaded: "已上传加密文库。",
  downloaded: "已同步到本机，并备份了同步前的文库。",
  equal: "本机与云端内容一致。",
};

export default function CloudSync({ accountId, sessionToken, flush, reload, busyRef }: Props) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [provider, setProvider] = useState("local");
  const [passphrase, setPassphrase] = useState("");
  const [url, setUrl] = useState("");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [notice, setNotice] = useState("");
  const [confirm, setConfirm] = useState(false);
  const [conflict, setConflict] = useState<Result | null>(null);
  const credentials = { accountId, sessionToken };

  async function task(operation: () => Promise<void>) {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    setNotice("");
    try {
      await flush();
      await operation();
    } catch (error) { setNotice(String(error)); }
    finally { busyRef.current = false; setBusy(false); }
  }

  function close() {
    if (busyRef.current) return;
    setOpen(false);
    setPassword("");
    setPassphrase("");
    setConflict(null);
    setConfirm(false);
    setNotice("");
  }

  function webdav(choice?: "local" | "remote") {
    void task(async () => {
      const result = await invoke<Result>("sync_webdav", {
        ...credentials,
        request: { url, username, password, passphrase, choice, expectedLocal: conflict?.localHash, expectedRemote: conflict?.remoteHash },
      });
      if (result.status === "conflict") { setConflict(result); return; }
      setConflict(null);
      if (result.status === "downloaded") await reload();
      setNotice(messages[result.status] + (result.baselineRecorded ? "" : " 同步基线未保存，下次可能需要重新确认。"));
    });
  }

  function transfer(direction: "export" | "import") {
    void task(async () => {
      const done = await invoke<boolean>(`sync_${direction}`, { ...credentials, passphrase });
      setConfirm(false);
      if (!done) { setNotice("已取消文件选择。"); return; }
      if (direction === "import") await reload();
      setNotice(direction === "import" ? "已导入加密文库，同步前的内容已备份。" : "已导出加密同步包。");
    });
  }

  function clearChoice() { setConflict(null); setConfirm(false); setNotice(""); }

  return <>
    <button className="vault-tools-button" onClick={() => setOpen(true)}><Cloud size={14} />多端同步</button>
    {open && <Modal label="多端同步" onCancel={close}>
      <section className="vault-tools-dialog sync-dialog">
        <button className="dialog-close" aria-label="关闭" disabled={busy} onClick={close}><X size={16} /></button>
        <h2>多端同步</h2>
        <p className="tools-description">同步包包含小说、章节、分组和快捷键。请在每台设备使用同一个同步口令。</p>
        <fieldset disabled={busy}>
          <legend>同步方式</legend>
          <div className="sync-fields">
            <label>方式<select value={provider} onChange={(event) => { setProvider(event.target.value); clearChoice(); }}>
              <option value="local">本地加密导入导出</option>
              <option value="webdav">WebDAV</option>
              <option value="onedrive">OneDrive 文件目录</option>
              <option value="google">Google 云端硬盘文件目录</option>
            </select></label>
            {provider === "webdav" && <>
              <label>WebDAV 文件地址<input value={url} type="url" placeholder="https://…/零感卷轴.zsv" onChange={(event) => { setUrl(event.target.value); clearChoice(); }} /></label>
              <label>WebDAV 用户名<input value={username} autoComplete="off" onChange={(event) => { setUsername(event.target.value); clearChoice(); }} /></label>
              <label>WebDAV 密码<input value={password} type="password" autoComplete="off" onChange={(event) => { setPassword(event.target.value); clearChoice(); }} /></label>
            </>}
            <label>同步口令<input value={passphrase} type="password" autoComplete="new-password"
              minLength={8} placeholder="至少 8 个字符" onChange={(event) => { setPassphrase(event.target.value); clearChoice(); }} /></label>
          </div>
          {provider === "onedrive" || provider === "google" ? <p>
            请先登录{provider === "onedrive" ? " OneDrive " : " Google 云端硬盘"}客户端，再在文件选择器中选中它的同步目录。换设备后，从同一个目录导入该同步包。
          </p> : null}
          {provider === "webdav"
            ? <button type="button" className="primary-button" disabled={!url.trim() || passphrase.length < 8 || !!conflict} onClick={() => webdav()}>立即同步</button>
            : <div className="tools-controls">
              <button type="button" className="primary-button" disabled={passphrase.length < 8} onClick={() => transfer("export")}>导出同步包</button>
              <button type="button" className="secondary-button" disabled={passphrase.length < 8} onClick={() => setConfirm(true)}>导入同步包</button>
            </div>}
        </fieldset>
        {confirm && <div className="restore-confirm">
          <strong>从同步包替换本机文库？</strong><p>导入前会创建一份本机快照。</p>
          <button className="primary-button" disabled={busy} onClick={() => transfer("import")}>确认导入</button>
          <button className="secondary-button" disabled={busy} onClick={() => setConfirm(false)}>取消</button>
        </div>}
        {conflict && <div className="restore-confirm">
          <strong>本机与云端都存在不同内容</strong><p>请选择要保留的版本。使用云端前会备份本机。</p>
          <button className="primary-button" disabled={busy} onClick={() => webdav("local")}>保留本机并上传</button>
          <button className="secondary-button" disabled={busy} onClick={() => webdav("remote")}>使用云端版本</button>
          <button className="secondary-button" disabled={busy} onClick={() => setConflict(null)}>取消</button>
        </div>}
        {busy && <p className="tools-notice" role="status">正在同步，请稍候…</p>}
        {notice && <p className="tools-notice" role="status">{notice}</p>}
      </section>
    </Modal>}
  </>;
}
