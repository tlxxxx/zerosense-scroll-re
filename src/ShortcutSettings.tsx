import { useState } from "react";
import { X } from "lucide-react";
import Modal from "./Modal";
import { changedShortcut, shortcutCatalog, shortcutFromEvent, shortcutKey, type ShortcutCommand, type ShortcutOverrides } from "./shortcuts";

export default function ShortcutSettings({ shortcuts, onSave, onClose }: {
  shortcuts?: ShortcutOverrides;
  onSave: (next: ShortcutOverrides) => void;
  onClose: () => void;
}) {
  const [command, setCommand] = useState<ShortcutCommand>("guide");
  const [value, setValue] = useState(shortcutKey(shortcuts, "guide"));
  const [message, setMessage] = useState("");
  const [error, setError] = useState(false);

  function save(next: string) {
    try {
      const updated = changedShortcut(shortcuts, command, next);
      onSave(updated);
      setValue(shortcutKey(updated, command));
      setError(false);
      setMessage("快捷键已更新。");
    } catch (reason) {
      setError(true);
      setMessage(reason instanceof Error ? reason.message : String(reason));
    }
  }

  return <Modal label="快捷键" onCancel={onClose}>
    <section className="shortcut-settings">
      <button className="dialog-close" aria-label="关闭" onClick={onClose}><X size={16} /></button>
      <h2>快捷键</h2>
      <form className="shortcut-settings-form" onSubmit={(event) => { event.preventDefault(); save(value); }}>
        <label>命令<select value={command} onChange={(event) => {
          const next = event.target.value as ShortcutCommand;
          setCommand(next);
          setValue(shortcutKey(shortcuts, next));
          setMessage("");
        }}>
          {shortcutCatalog.map(({ id, label }) => <option value={id} key={id}>{label}</option>)}
        </select></label>
        <label>快捷键<input aria-describedby="shortcut-instructions" value={value} spellCheck={false} maxLength={48}
          placeholder="例如 Ctrl+Alt+M" onChange={(event) => setValue(event.target.value)}
          onKeyDown={(event) => {
            if (!event.ctrlKey && !event.altKey && !/^F[0-9]/.test(event.key)) return;
            if (event.nativeEvent.isComposing || event.getModifierState("AltGraph") || event.metaKey) return;
            const key = shortcutFromEvent(event.nativeEvent);
            if (!key) return;
            event.preventDefault();
            if (!event.repeat) setValue(key);
          }} /></label>
        <p id="shortcut-instructions">直接按组合键或手动输入。清空后保存即可取消绑定。</p>
        <div className="shortcut-settings-actions">
          <button type="submit" className="primary-button">保存快捷键</button>
          <button type="button" className="secondary-button" onClick={() => save(shortcutKey(undefined, command))}>恢复此项默认</button>
          <button type="button" className="secondary-button" onClick={() => {
            onSave({});
            setValue(shortcutKey(undefined, command));
            setError(false);
            setMessage("已恢复全部默认快捷键。");
          }}>恢复全部默认</button>
        </div>
        {message && <p className={error ? "form-error" : "shortcut-status"} role={error ? "alert" : "status"}>{message}</p>}
      </form>
      <dl className="shortcut-list">
        {shortcutCatalog.map(({ id, label }) => <div key={id}><dt>{label}</dt><dd><kbd>{shortcutKey(shortcuts, id).replace(/\+/g, " + ") || "未绑定"}</kbd></dd></div>)}
        <div><dt>退出全屏专注模式</dt><dd><kbd>Esc</kbd></dd></div>
      </dl>
    </section>
  </Modal>;
}
