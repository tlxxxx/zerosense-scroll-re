import { useCallback, useEffect, useState, type MutableRefObject } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Archive, X } from "lucide-react";
import Modal from "./Modal";
import CloudSync from "./CloudSync";

type Props = { accountId: string; sessionToken: string; flush: () => Promise<void>; reload: () => Promise<void>; busyRef: MutableRefObject<boolean>; currentId: string; bookId: string; folderId: string; folders: { id: string; title: string }[]; books: { id: string; title: string }[] };
export default function VaultTools(p: Props) {
  const [open, setOpen] = useState(false);
  const [busy, setBusy] = useState(false);
  const [notice, setNotice] = useState("");
  const [snapshots, setSnapshots] = useState<string[]>([]);
  const [confirmRestore, setConfirmRestore] = useState("");
  const [scope, setScope] = useState("document");
  const [format, setFormat] = useState("md");
  const [folder, setFolder] = useState(p.folderId);
  const [book, setBook] = useState(p.bookId);
  const [importFolder, setImportFolder] = useState(p.folderId);
  const [importBook, setImportBook] = useState("");
  const credentials = { accountId: p.accountId, sessionToken: p.sessionToken };
  const list = useCallback(async () => setSnapshots(await invoke<string[]>("snapshot_list", { accountId: p.accountId, sessionToken: p.sessionToken })), [p.accountId, p.sessionToken]);
  const task = async (operation: () => Promise<void>) => {
    if (p.busyRef.current) return;
    p.busyRef.current = true;
    setBusy(true); setNotice("");
    try { await p.flush(); await operation(); }
    catch (error) { setNotice(String(error)); }
    finally { p.busyRef.current = false; setBusy(false); }
  };
  const dismiss = () => {
    if (p.busyRef.current) return;
    setOpen(false);
    setConfirmRestore("");
  };
  useEffect(() => {
    const timer = setInterval(() => {
      if (!p.busyRef.current) void p.flush().catch((error) => setNotice(`定时备份失败：${String(error)}`));
    }, 15*60*1000);
    return () => clearInterval(timer);
  }, [p.accountId, p.sessionToken, p.flush, p.busyRef]);
  return <>
    <button className="vault-tools-button" onClick={() => {
      setOpen(true); setNotice(""); setFolder(p.folderId); setBook(p.bookId);
      setImportFolder(p.folderId); setImportBook(p.bookId);
      void list().catch((error) => setNotice(String(error)));
    }}><Archive size={14} />备份与导入导出</button>
    <CloudSync accountId={p.accountId} sessionToken={p.sessionToken} flush={p.flush} reload={p.reload} busyRef={p.busyRef} />
    {open && <Modal label="备份与导入导出" onCancel={() => confirmRestore && !busy ? setConfirmRestore("") : dismiss()}><section className="vault-tools-dialog">
      <button className="dialog-close" aria-label="关闭" disabled={busy} onClick={dismiss}><X size={16} /></button>
      <h2>备份与导入导出</h2>
      <p className="tools-description">快照保持加密，属于当前账户；导出文件为可直接阅读的明文。</p>
      {notice && <p className="tools-notice" role="status">{notice}</p>}
      {busy && <p className="tools-notice" role="status">正在处理，请稍候…</p>}
      <fieldset disabled={busy}>
        <legend>加密快照</legend>
        <p>每 15 分钟自动备份，保留最近 20 份。恢复前会另存当前文库。</p>
        <button className="primary-button" onClick={() => void task(async () => { await invoke("snapshot_create", credentials); await list(); setNotice("加密快照已保存"); })}>立即备份</button>
        <div className="snapshot-list">{snapshots.length === 0 && <span>尚无快照</span>}{snapshots.map((name) => <div key={name}><span>{new Date(Number(name.split("-")[0])*1000).toLocaleString("zh-CN")}<small>{name.slice(21,29)}</small></span><button className="secondary-button" onClick={() => setConfirmRestore(name)}>恢复</button></div>)}</div>
      </fieldset>
      <fieldset disabled={busy}>
        <legend>导出文稿</legend>
        <div className="tools-controls"><select aria-label="导出范围" value={scope} onChange={(e) => setScope(e.target.value)}><option value="document">当前文稿 / 章节</option><option value="book">整部小说</option><option value="folder">指定分组</option><option value="all">全部正文</option></select>
          {scope === "book" && <select aria-label="导出作品" value={book} onChange={(e) => setBook(e.target.value)}><option value="">选择小说</option>{p.books.map((b) => <option key={b.id} value={b.id}>{b.title}</option>)}</select>}
          {scope === "folder" && <select aria-label="导出分组" value={folder} onChange={(e) => setFolder(e.target.value)}><option value="">选择分组</option>{p.folders.map((f) => <option key={f.id} value={f.id}>{f.title}</option>)}</select>}
          <select aria-label="导出格式" value={format} onChange={(e) => setFormat(e.target.value)}><option value="md">Markdown (.md)</option><option value="txt">文本 (.txt)</option><option value="html">网页 (.html)</option></select>
          <button className="primary-button" onClick={() => void task(async () => { const target=scope === "book" ? book : scope === "folder" ? folder : p.currentId; if(scope !== "all" && !target) throw Error("请先选择导出内容"); const done=await invoke<boolean>("export_documents", { ...credentials, scope, target, format }); if(done) setNotice("文稿已导出"); })}>导出明文文件</button>
        </div>
      </fieldset>
      <fieldset disabled={busy}>
        <legend>批量导入</legend>
        <p>支持 UTF-8 的 .md、.txt、.html；HTML 转为 Markdown。文件夹递归导入，每个文件成为独立文稿或章节。</p>
        <div className="tools-controls"><select aria-label="导入到作品" value={importBook} onChange={(e) => setImportBook(e.target.value)}><option value="">作为普通文稿</option>{p.books.map((b) => <option key={b.id} value={b.id}>作为章节：{b.title}</option>)}</select><select aria-label="导入到分组" value={importFolder} onChange={(e) => setImportFolder(e.target.value)}><option value="">{importBook ? "跟随小说分组" : "未分组"}</option>{p.folders.map((f) => <option key={f.id} value={f.id}>{f.title}</option>)}</select>
        {[false,true].map((directory) => <button key={String(directory)} className="secondary-button" onClick={() => void task(async () => { const count=await invoke<number>("import_documents", { ...credentials, directory, bookId: importBook, folderId: importFolder }); if(count){await p.reload(); setNotice(`已导入 ${count} 篇内容，并保存到加密文库`);} })}>{directory ? "导入文件夹" : "选择多个文件"}</button>)}</div>
      </fieldset>
      {confirmRestore && <div className="restore-confirm"><strong>将当前文库恢复至所选快照？</strong><p>恢复前会创建当前文库快照，可再次恢复。</p><button className="primary-button" disabled={busy} onClick={() => void task(async () => { await invoke("snapshot_restore", { ...credentials, name: confirmRestore }); await p.reload(); setConfirmRestore(""); await list(); setNotice("文库已恢复"); })}>确认恢复</button><button className="secondary-button" disabled={busy} onClick={() => setConfirmRestore("")}>取消</button></div>}
    </section></Modal>}
    {!open && notice.startsWith("定时备份失败") && <div className="toast" role="alert">{notice}</div>}
  </>;
}
