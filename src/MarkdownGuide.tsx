import { X } from "lucide-react";
import Modal from "./Modal";
import { markdownSnippets, type MarkdownSnippet } from "./markdownSnippets";
import { shortcutKey, type ShortcutOverrides } from "./shortcuts";

export default function MarkdownGuide({ onClose, onInsert, shortcuts }: {
  onClose: () => void;
  onInsert: (snippet: MarkdownSnippet) => void;
  shortcuts?: ShortcutOverrides;
}) {
  return <Modal label="Markdown 语法速查" onCancel={onClose}>
    <section className="markdown-guide">
      <header className="markdown-guide-header">
        <button className="dialog-close" aria-label="关闭" onClick={onClose}><X size={16} /></button>
        <h2>Markdown 语法速查</h2>
        <p>选择一个示例插入正文。粗体、斜体等格式可直接应用于选中文字。</p>
      </header>
      <div className="markdown-guide-grid">
        {markdownSnippets.map(({ id, label, preview }) => <article key={id} className="markdown-guide-item">
          <div className="markdown-guide-item-title">
            <h3>{label}</h3>
            <button className="secondary-button" aria-label={`插入${label}`}
              title={shortcutKey(shortcuts, id) || undefined}
              aria-keyshortcuts={shortcutKey(shortcuts, id).replace(/^Ctrl\+/, "Control+") || undefined}
              onClick={() => onInsert(id)}>插入</button>
          </div>
          <pre><code>{preview}</code></pre>
        </article>)}
      </div>
      <p className="markdown-guide-note">高亮、公式和目录可在即时渲染或阅读模式查看。</p>
    </section>
  </Modal>;
}
