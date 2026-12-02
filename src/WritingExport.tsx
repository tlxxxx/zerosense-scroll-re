import { useState, type MutableRefObject } from "react";
import { invoke } from "@tauri-apps/api/core";
import { Download, X } from "lucide-react";
import Modal from "./Modal";

const formats = [
  { value: "epub", label: "EPUB (.epub)" },
  { value: "txt", label: "文本 (.txt)" },
  { value: "md", label: "Markdown (.md)" },
  { value: "pdf", label: "PDF (.pdf)" },
  { value: "docx", label: "Word (.docx)" },
] as const;

type Format = (typeof formats)[number]["value"];
export type ExportFormat = Format | "html";

export function ExportFormatSelect({ value, onChange, includeHtml }: {
  value: ExportFormat;
  onChange: (format: ExportFormat) => void;
  includeHtml?: boolean;
}) {
  return <select aria-label="导出格式" value={value} onChange={(event) => onChange(event.target.value as ExportFormat)}>
    {formats.map((format) => <option key={format.value} value={format.value}>{format.label}</option>)}
    {includeHtml && <option value="html">网页 (.html)</option>}
  </select>;
}

type Props = {
  accountId: string;
  sessionToken: string;
  entry: { id: string; kind: "note" | "chapter" | "book" };
  book?: { id: string; title: string };
  flush: () => Promise<void>;
  busyRef: MutableRefObject<boolean>;
  notify: (message: string) => void;
};

export default function WritingExport({ accountId, sessionToken, entry, book, flush, busyRef, notify }: Props) {
  const [open, setOpen] = useState(false);
  const [scope, setScope] = useState(book ? "book" : "document");
  const [format, setFormat] = useState<ExportFormat>(book ? "epub" : "md");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const exportBook = scope === "book" ? book : undefined;

  const save = async () => {
    if (busyRef.current) return;
    busyRef.current = true;
    setBusy(true);
    setError("");
    try {
      await flush();
      const done = await invoke<boolean>("export_documents", {
        accountId, sessionToken, scope: exportBook ? "book" : "document", target: exportBook?.id ?? entry.id, format,
      });
      if (done) {
        setOpen(false);
        notify(exportBook ? "书本已导出" : "文件已导出");
      }
    } catch (reason) {
      setError(String(reason));
    } finally {
      busyRef.current = false;
      setBusy(false);
    }
  };

  const close = () => { if (!busy) setOpen(false); };
  const label = entry.kind === "book" ? "导出书本" : entry.kind === "chapter" ? "导出章节或书本" : "导出文稿";

  return <>
    <button type="button" className="tool-button" aria-label={label} title={label} onClick={() => {
      if (!busyRef.current) { setError(""); setOpen(true); }
    }}><Download size={16} /></button>
    {open && <Modal label={label} onCancel={close}>
      <section className="vault-tools-dialog writing-export-dialog">
        <button type="button" className="dialog-close" aria-label="关闭" disabled={busy} onClick={close}><X size={16} /></button>
        <h2>{label}</h2>
        {exportBook && <p className="tools-description">{exportBook.title}</p>}
        <fieldset disabled={busy}>
          <legend>导出选项</legend>
          <div className="tools-controls">
            {entry.kind === "chapter" && book && <select aria-label="导出范围" value={scope} onChange={(event) => setScope(event.target.value)}>
              <option value="book">整部小说</option>
              <option value="document">当前章节</option>
            </select>}
            <ExportFormatSelect value={format} onChange={setFormat} />
            <button type="button" className="primary-button" onClick={() => void save()}>选择位置并导出</button>
          </div>
          {exportBook && (format === "txt" || format === "md") && <p>章节识别取决于阅读器对{format === "txt" ? "「第 N 章」标题" : " Markdown 标题"}的支持。</p>}
        </fieldset>
        {busy && <p className="tools-notice" role="status">正在导出，请稍候…</p>}
        {error && <p className="tools-notice" role="alert">{error}</p>}
      </section>
    </Modal>}
  </>;
}
