import { useCallback, useEffect, useMemo, useRef, useState, type FormEvent } from "react";
import CodeMirror, { type ReactCodeMirrorRef } from "@uiw/react-codemirror";
import { markdown } from "@codemirror/lang-markdown";
import { EditorView } from "@codemirror/view";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { useVaultSave } from "./useVaultSave";
import { mobile } from "./platform";
import VaultTools from "./VaultTools";
import WritingExport from "./WritingExport";
import Modal from "./Modal";
import MarkdownGuide from "./MarkdownGuide";
import MarkdownReading from "./MarkdownReading";
import LiveMarkdownEditor, { type LiveMarkdownHandle } from "./LiveMarkdownEditor";
import ShortcutSettings from "./ShortcutSettings";
import { readShortcutOverrides, shortcutCatalog, shortcutFromEvent, shortcutKey, type ShortcutCommand, type ShortcutOverrides } from "./shortcuts";
import { markdownSnippetTransaction, type MarkdownSnippet } from "./markdownSnippets";
import {
  Archive, BookOpen, Check, ChevronDown, ChevronRight, Clock3, CodeXml, Command, FilePlus2,
  FileText, Focus, Folder, FolderPlus, KeyRound, LockKeyhole, LogOut, Moon,
  PanelsTopLeft, Pencil, Plus, Search, Settings2, ShieldCheck, Sun, Type, X,
} from "lucide-react";

type EntryKind = "note" | "book" | "chapter";
type Entry = { id: string; kind: EntryKind; title: string; body: string; folderId: string | null; bookId: string | null; updated: number };
type LibraryFolder = { id: string; title: string };
type VaultData = { version: number; folders: LibraryFolder[]; documents: Entry[]; shortcuts?: ShortcutOverrides; account?: { username: string }; account_id?: string; session_token?: string };

const id = () => {
  if (typeof crypto.randomUUID === "function") return crypto.randomUUID();
  const bytes = crypto.getRandomValues(new Uint8Array(16));
  bytes[6] = (bytes[6] & 15) | 64;
  bytes[8] = (bytes[8] & 63) | 128;
  const hex = Array.from(bytes, (byte) => byte.toString(16).padStart(2, "0")).join("");
  return `${hex.slice(0, 8)}-${hex.slice(8, 12)}-${hex.slice(12, 16)}-${hex.slice(16, 20)}-${hex.slice(20)}`;
};
const emptyData: VaultData = { version: 1, folders: [], documents: [] };
const entryLabels = { note: "文稿", book: "小说", chapter: "章节" };
const entryTitle = (entry: Entry) => entry.title.trim() || `未命名${entryLabels[entry.kind]}`;
type NameDialog = { entry?: Entry; bookId?: string; title: string; firstChapter?: string };
type WritingMode = "source" | "live" | "read";

export default function App() {
  const [account, setAccount] = useState<string | null>(null);
  const [sessionAccountId, setSessionAccountId] = useState<string | null>(null);
  const [sessionToken, setSessionToken] = useState<string | null>(null);
  const [formMode, setFormMode] = useState<"login" | "register" | "recover">("login");
  const [username, setUsername] = useState("");
  const [password, setPassword] = useState("");
  const [authBusy, setAuthBusy] = useState(false);
  const [data, setData] = useState<VaultData>(emptyData);
  const [vaultRevision, setVaultRevision] = useState(0);
  const transferBusy = useRef(false);
  const { flush, status: saveStatus, error: saveError } = useVaultSave(data, sessionAccountId, sessionToken, transferBusy);
  const [locking, setLocking] = useState(false);
  const [activeId, setActiveId] = useState<string | null>(null);
  const [mobilePane, setMobilePane] = useState<"library" | "writing">("library");
  useEffect(() => { setMobilePane(activeId ? "writing" : "library"); }, [activeId]);
  const [query, setQuery] = useState("");
  const [section, setSection] = useState("全部文稿");
  const [expandedBooks, setExpandedBooks] = useState<Record<string, boolean>>({});
  const [dark, setDark] = useState(false);
  const [focus, setFocus] = useState(false);
  const fullscreenPending = useRef(false);
  const [typewriter, setTypewriter] = useState(false);
  const [message, setMessage] = useState("");
  const [recoveryCode, setRecoveryCode] = useState<string | null>(null);
  const [recoveryInput, setRecoveryInput] = useState("");
  const [showPasswordDialog, setShowPasswordDialog] = useState(false);
  const [currentPassword, setCurrentPassword] = useState("");
  const [nextPassword, setNextPassword] = useState("");
  const [folderDialog, setFolderDialog] = useState(false);
  const [newFolderTitle, setNewFolderTitle] = useState("");
  const [nameDialog, setNameDialog] = useState<NameDialog | null>(null);
  const [settings, setSettings] = useState<"settings" | "shortcuts" | null>(null);
  const [showMarkdownGuide, setShowMarkdownGuide] = useState(false);
  const [writingMode, setWritingMode] = useState<WritingMode>("source");
  const [compare, setCompare] = useState(false);
  const [comparisonMode, setComparisonMode] = useState<"source" | "read">("read");
  const [comparisonPage, setComparisonPage] = useState<"main" | "other">("main");
  const [passwordError, setPasswordError] = useState("");
  const [passwordBusy, setPasswordBusy] = useState(false);
  const noticeTimer = useRef<number>();
  const searchRef = useRef<HTMLInputElement>(null);
  const editorRef = useRef<ReactCodeMirrorRef>(null);
  const liveRef = useRef<LiveMarkdownHandle>(null);
  const shortcutHandler = useRef<(event: KeyboardEvent) => void>(() => {});
  const current = data.documents.find((entry) => entry.id === activeId) ?? null;
  const hasBody = current !== null && current.kind !== "book";
  const reading = hasBody && writingMode === "read";
  const comparing = hasBody && compare;
  const keyFor = (command: ShortcutCommand) => shortcutKey(data.shortcuts, command);
  const keyHint = (text: string, command: ShortcutCommand) => keyFor(command) ? `${text}（${keyFor(command)}）` : text;
  const books = data.documents.filter((entry) => entry.kind === "book");
  const bookForChapter = current?.kind === "chapter" ? books.find((entry) => entry.id === current.bookId) : undefined;
  const chapterMap = useMemo(() => {
    const map = new Map<string, Entry[]>();
    for (const entry of data.documents) {
      if (entry.kind !== "chapter" || !entry.bookId) continue;
      const siblings = map.get(entry.bookId) ?? [];
      siblings.push(entry);
      map.set(entry.bookId, siblings);
    }
    return map;
  }, [data.documents]);
  const selectedFolder = data.folders.find((folder) => folder.id === section);
  const sectionTitle = selectedFolder?.title ?? section;
  const search = query.trim().toLocaleLowerCase();
  const matches = (entry: Entry) => `${entryTitle(entry)} ${entry.body}`.toLocaleLowerCase().includes(search);
  const filtered = data.documents.flatMap((entry) => {
    if (entry.kind === "chapter" || (section === "小说作品" && entry.kind !== "book") ||
        (section === "普通文稿" && entry.kind !== "note")) return [];
    const children = chapterMap.get(entry.id) ?? [];
    const inFolder = !selectedFolder || entry.folderId === selectedFolder.id;
    const visibleChapters = children.map((chapter, index) => ({ chapter, index })).filter(({ chapter }) =>
      (inFolder || chapter.folderId === selectedFolder?.id) && (matches(entry) || matches(chapter)));
    if (!(inFolder && matches(entry)) && visibleChapters.length === 0) return [];
    const recent = children.reduce((latest, chapter) => Math.max(latest, chapter.updated), entry.updated);
    return [{ entry, children, visibleChapters, recent }];
  });
  if (section === "最近编辑") filtered.sort((a, b) => b.recent - a.recent);

  const notify = useCallback((text: string) => {
    window.clearTimeout(noticeTimer.current);
    setMessage(text);
    noticeTimer.current = window.setTimeout(() => setMessage(""), 2600);
  }, []);

  const addNote = useCallback(() => {
    const entry: Entry = { id: id(), kind: "note", title: "未命名文稿", body: "", folderId: selectedFolder?.id ?? null, bookId: null, updated: Date.now() };
    setData((old) => ({ ...old, documents: [entry, ...old.documents] }));
    setActiveId(entry.id);
    setQuery("");
    setWritingMode((mode) => mode === "read" ? "source" : mode);
    setComparisonPage("main");
    if (section === "小说作品") setSection("全部文稿");
  }, [section, selectedFolder?.id]);

  useEffect(() => {
    const onShortcut = (event: KeyboardEvent) => shortcutHandler.current(event);
    window.addEventListener("keydown", onShortcut, true);
    return () => window.removeEventListener("keydown", onShortcut, true);
  }, []);

  const restore = useCallback(async () => {
    const vault = await invoke<VaultData>("get_data");
    setData({ version: vault.version, folders: vault.folders, documents: vault.documents, shortcuts: readShortcutOverrides(vault.shortcuts) });
    setVaultRevision((revision) => revision + 1);
    setAccount(vault.account?.username ?? "");
    setSessionAccountId(vault.account_id ?? null);
    setSessionToken(vault.session_token ?? null);
    const first = vault.documents.find((entry) => entry.kind !== "book") ?? vault.documents[0];
    setActiveId((previous) => vault.documents.some((entry) => entry.id === previous) ? previous : first?.id ?? null);
    setSection((previous) => ["全部文稿", "普通文稿", "小说作品", "最近编辑"].includes(previous) ||
      vault.folders.some((folder) => folder.id === previous) ? previous : "全部文稿");
  }, []);

  useEffect(() => {
    if (bookForChapter) setExpandedBooks((old) => old[bookForChapter.id] ? old : { ...old, [bookForChapter.id]: true });
  }, [bookForChapter?.id, activeId]);

  async function authenticate(event: FormEvent) {
    event.preventDefault(); setAuthBusy(true); setMessage("");
    try {
      if (formMode === "recover") {
        const recovered = await invoke<{ recovery_code: string }>("reset_password", { username, recoveryCode: recoveryInput.trim(), newPassword: password });
        setRecoveryCode(recovered.recovery_code);
        setPassword(""); setRecoveryInput(""); setFormMode("login"); setMessage("密码已更新，请使用新密码登录");
      } else {
        const result = await invoke<{ recovery_code?: string }>(formMode === "register" ? "register" : "login", { username, password });
        setPassword("");
        if (result.recovery_code) setRecoveryCode(result.recovery_code);
        try { await restore(); }
        catch (error) { await invoke("logout"); throw error; }
      }
    } catch (error) { setMessage(String(error)); }
    finally { setAuthBusy(false); }
  }

  function updateEntry(idToUpdate: string, patch: Partial<Entry>) {
    setData((old) => ({ ...old, documents: old.documents.map((entry) => entry.id === idToUpdate ? { ...entry, ...patch, updated: Date.now() } : entry) }));
  }

  function addBook() {
    setNameDialog({ title: "", firstChapter: "第一章" });
  }
  function addChapter(book: Entry) {
    const siblings = chapterMap.get(book.id) ?? [];
    const titles = new Set(siblings.map(entryTitle));
    let next = siblings.length + 1;
    while (titles.has(`第${next}章`)) next++;
    setNameDialog({ bookId: book.id, title: `第${next}章` });
  }
  function submitName(event: FormEvent) {
    event.preventDefault();
    if (!nameDialog?.title.trim() || nameDialog.firstChapter?.trim() === "") return;
    const { entry, bookId, title, firstChapter } = nameDialog;
    if (entry) {
      updateEntry(entry.id, { title: title.trim() });
    } else {
      const now = Date.now();
      const book: Entry | null = firstChapter === undefined ? null : {
        id: id(), kind: "book", title: title.trim(), body: "", folderId: selectedFolder?.id ?? null, bookId: null, updated: now,
      };
      const chapter: Entry = {
        id: id(), kind: "chapter", title: (firstChapter ?? title).trim(), body: "",
        folderId: book ? null : selectedFolder?.id ?? null, bookId: book?.id ?? bookId ?? null, updated: now,
      };
      setData((old) => ({ ...old, documents: book ? [book, chapter, ...old.documents] : [...old.documents, chapter] }));
      setQuery("");
      if (book && !selectedFolder) setSection("小说作品");
      setActiveId(chapter.id);
      setWritingMode((mode) => mode === "read" ? "source" : mode);
      setComparisonPage("main");
    }
    setNameDialog(null);
  }
  function addFolder() {
    setNewFolderTitle(""); setFolderDialog(true);
  }
  async function signOut() {
    if (locking) return;
    setLocking(true);
    try {
      await flush(); await invoke("logout");
      window.clearTimeout(noticeTimer.current);
      setMessage(""); setFormMode("login"); setAccount(null); setSessionAccountId(null); setSessionToken(null);
      setData(emptyData); setActiveId(null); setSection("全部文稿"); setRecoveryCode(null); setQuery(""); setExpandedBooks({}); setFocus(false);
      setCompare(false); setComparisonPage("main"); setWritingMode("source");
      if (focus) void changeFocus(false);
    }
    catch (error) { notify(String(error)); }
    finally { setLocking(false); }
  }
  async function changePassword(event: FormEvent) {
    event.preventDefault();
    setPasswordBusy(true); setPasswordError("");
    try {
      await invoke("change_password", { currentPassword, newPassword: nextPassword });
      setCurrentPassword(""); setNextPassword(""); setShowPasswordDialog(false); notify("账户密码已更新");
    } catch (error) { setPasswordError(String(error)); }
    finally { setPasswordBusy(false); }
  }

  const editorExtensions = useMemo(() => [
    markdown(), EditorView.lineWrapping,
    ...(typewriter && writingMode === "source" ? [EditorView.updateListener.of((update) => {
      if (!update.docChanged && !update.selectionSet) return;
      requestAnimationFrame(() => {
        if (!update.view.dom.isConnected) return;
        const point = update.view.coordsAtPos(update.view.state.selection.main.head);
        const scroll = update.view.dom.closest(".editor-scroll");
        if (point && scroll) {
          const rect = scroll.getBoundingClientRect();
          scroll.scrollBy({ top: (point.top + point.bottom) / 2 - rect.top - rect.height / 2, behavior: "smooth" });
        }
      });
    })] : []),
  ], [typewriter, writingMode]);
  const rename = (entry: Entry) => setNameDialog({ entry, title: entry.title.trim() });
  const nameLabel = nameDialog?.entry ? `重命名${entryLabels[nameDialog.entry.kind]}` : nameDialog?.bookId ? "新建章节" : "新建小说";
  const nameField = nameDialog?.entry?.kind === "note" ? "文稿标题"
    : nameDialog?.entry?.kind === "chapter" || nameDialog?.bookId ? "章节名称" : "小说名称";

  shortcutHandler.current = (event) => {
    if (!account || locking || recoveryCode || !document.hasFocus() || document.querySelector("dialog[open]") ||
        event.isComposing || event.keyCode === 229 || editorRef.current?.view?.composing) return;
    const binding = shortcutFromEvent(event);
    const command = event.key === "Escape" && focus && !event.metaKey && !event.ctrlKey && !event.altKey && !event.shiftKey ? "focus" : binding
      ? shortcutCatalog.find(({ id }) => keyFor(id) === binding)?.id : undefined;
    if (!command) return;
    const appCommands = {
      search: () => { void (focus ? changeFocus(false) : Promise.resolve()).then(() => requestAnimationFrame(() => searchRef.current?.focus())); },
      newNote: addNote,
      save: () => { void flush().then(() => notify("文库已保存")).catch(() => {}); },
      focus: current ? () => { void changeFocus(!focus); } : undefined,
      compare: hasBody ? toggleComparison : undefined,
      sourceMode: hasBody ? () => changeMode("source") : undefined,
      liveMode: hasBody ? () => changeMode("live") : undefined,
      readMode: hasBody ? () => changeMode("read") : undefined,
      guide: hasBody && !reading ? openGuide : undefined,
    };
    let action: (() => void) | undefined;
    if (command in appCommands) {
      action = appCommands[command as keyof typeof appCommands];
    } else {
      const target = event.target instanceof Element ? event.target : null;
      const inOtherField = target?.closest("input, textarea, [contenteditable='true']") &&
        !target.closest(".markdown-input, .live-markdown-editor");
      if (hasBody && !reading && !inOtherField) action = () => insertMarkdown(command as MarkdownSnippet);
    }
    if (!action) return;
    event.preventDefault();
    event.stopImmediatePropagation();
    if (!event.repeat) action();
  };

  if (!account) return <main className="auth-shell">
    <div className="auth-card">
      <div className="brand-mark"><span className="mark-glyph">卷</span></div>
      <p className="eyebrow">WRITE IN YOUR OWN RHYTHM</p>
      <h1>零感卷轴</h1>
      <p className="auth-subtitle">给文字一处安静、私密的地方。</p>
      <div className="privacy-note"><LockKeyhole size={16} /><span>本机账户独立加密，只有你能解锁文库</span></div>
      <form onSubmit={authenticate} className="auth-form" aria-busy={authBusy}>
        <label>本机用户名<input value={username} onChange={(e) => setUsername(e.target.value)} autoComplete="username" required placeholder="输入用户名" /></label>
        {formMode === "recover" && <label>恢复密钥<input value={recoveryInput} onChange={(e) => setRecoveryInput(e.target.value)} required placeholder="输入创建账户时保存的 64 位密钥" /></label>}
        <label>{formMode === "recover" ? "设置新密码" : "账户密码"}<input value={password} onChange={(e) => setPassword(e.target.value)} type="password" autoComplete={formMode === "login" ? "current-password" : "new-password"} required minLength={formMode !== "login" ? 8 : undefined} placeholder={formMode !== "login" ? "至少 8 个字符" : "输入密码"} /></label>
        {message && <div className="form-error">{message}</div>}
        <button className="primary-button auth-submit" disabled={authBusy}>{authBusy ? "正在处理…" : formMode === "login" ? "解锁我的文库" : formMode === "recover" ? "重设账户密码" : "创建加密账户"}<ChevronRight size={17} /></button>
      </form>
      <button className="text-button" disabled={authBusy} onClick={() => { setFormMode(formMode === "login" ? "register" : "login"); setPassword(""); setRecoveryInput(""); setMessage(""); }}>
        {formMode === "login" ? "第一次使用？创建本机账户" : "已有账户？返回登录"}
      </button>
      {formMode === "login" && <button className="text-button recover-link" disabled={authBusy} onClick={() => { setFormMode("recover"); setPassword(""); setMessage(""); }}>使用恢复密钥重设密码</button>}
      <div className="auth-foot"><ShieldCheck size={14} />密码不会上传；请单独妥善保管恢复密钥</div>
      {recoveryCode && <Modal label="保存新的恢复密钥" onCancel={() => {}}><section className="recovery-dialog"><h2>保存新的恢复密钥</h2><p>旧密钥已经失效。关闭后，新密钥将不再显示。</p><code>{recoveryCode}</code><button className="primary-button" onClick={() => setRecoveryCode(null)}>我已妥善保存</button></section></Modal>}
    </div>
  </main>;

  return <main className={`app-shell ${dark ? "dark" : ""} ${focus ? "focus-mode" : ""}`} data-mobile-pane={mobilePane}>
    {mobile && <div className="mobile-workspace-tabs">
      <button type="button" aria-pressed={mobilePane === "library"} onClick={() => { setFocus(false); setMobilePane("library"); }}>文库</button>
      <button type="button" aria-pressed={mobilePane === "writing"} onClick={() => setMobilePane("writing")}>正文</button>
    </div>}
    {!focus && <aside className="rail">
      <div className="mini-brand"><span className="mark-glyph">卷</span></div>
      <button className={`rail-button ${section !== "最近编辑" ? "active" : ""}`} title="文库" onClick={() => { setSection("全部文稿"); setQuery(""); }}><BookOpen size={18} /></button>
      <button className={`rail-button ${section === "最近编辑" ? "active" : ""}`} title="最近编辑" onClick={() => { setSection("最近编辑"); setQuery(""); }}><Clock3 size={18} /></button>
      <div className="rail-spacer" />
      <button className="rail-button" title="设置" onClick={() => setSettings("settings")}><Settings2 size={18} /></button>
      <span className="avatar" title={account}>{account.slice(0, 1).toUpperCase()}</span>
    </aside>}
    <aside className="library-panel">
      <div className="library-top"><div><div className="workspace-label">我的空间</div><div className="workspace-switch">{account}</div></div><div className="account-actions"><button className="icon-button" title="修改密码" onClick={() => { setPasswordError(""); setShowPasswordDialog(true); }}><KeyRound size={15} /></button><button className="icon-button" title="退出并锁定文库" onClick={signOut}><LogOut size={16} /></button></div></div>
      <div className="library-heading"><div><span>文库</span><span className="count-pill">{data.documents.filter((e) => e.kind !== "chapter").length}</span></div><button className="icon-button" title="新建分组" onClick={addFolder}><FolderPlus size={16} /></button></div>
      <div className="nav-list">
        <button className={`nav-item ${section === "全部文稿" ? "selected" : ""}`} onClick={() => setSection("全部文稿")}><Archive size={16} /><span>全部文稿</span><span className="nav-count">{data.documents.filter((e) => e.kind !== "chapter").length}</span></button>
        <button className={`nav-item ${section === "普通文稿" ? "selected" : ""}`} onClick={() => setSection("普通文稿")}><FileText size={16} /><span>普通文稿</span></button>
        <button className={`nav-item ${section === "小说作品" ? "selected" : ""}`} onClick={() => setSection("小说作品")}><BookOpen size={16} /><span>小说作品</span><span className="nav-count">{books.length}</span></button>
      </div>
      <div className="tree-label">分组 <button className="tiny-add" aria-label="添加分组" onClick={addFolder}><Plus size={14} /></button></div>
      <div className="folder-list">{data.folders.map((folder) => <button key={folder.id} className={`folder-item ${section === folder.id ? "folder-selected" : ""}`} onClick={() => setSection(folder.id)}><Folder size={15} />{folder.title}</button>)}{data.folders.length === 0 && <div className="muted-hint">创建分组，整理你的文字</div>}</div>
      <div className="library-bottom">{sessionAccountId && sessionToken && <VaultTools accountId={sessionAccountId} sessionToken={sessionToken} flush={flush} reload={restore} busyRef={transferBusy} currentId={activeId ?? ""} bookId={current?.kind === "book" ? current.id : current?.bookId ?? ""} folderId={selectedFolder?.id ?? current?.folderId ?? bookForChapter?.folderId ?? ""} folders={data.folders} books={books.map((book) => ({ id: book.id, title: entryTitle(book) }))} />}<div className="storage-card"><div className="storage-icon"><LockKeyhole size={15} /></div><div><strong>私密文库已加密</strong><span>仅保存在这台设备</span></div><Check size={15} className="secure-check" /></div><div className="sync-label"><span className="status-dot" />自动保存 <span>{saveStatus}</span></div></div>
    </aside>
    {!focus && <section className="document-panel">
      <div className="document-head"><div><p className="eyebrow">YOUR LIBRARY</p><h2>{sectionTitle}</h2></div></div>
      <div className="search-box"><Search size={15} /><input ref={searchRef} value={query} onChange={(e) => setQuery(e.target.value)} placeholder="搜索文稿…" />{keyFor("search") && <kbd>{keyFor("search")}</kbd>}</div>
      <div className="list-actions"><span>{filtered.length} 篇内容</span><button onClick={addNote}><Plus size={15} />新建</button></div>
      <div className="document-list">
        {filtered.map(({ entry, children, visibleChapters }) => {
          const rowClass = `document-row ${current?.id === entry.id || bookForChapter?.id === entry.id ? "current" : ""}`;
          if (entry.kind !== "book") return <button key={entry.id} className={rowClass} onClick={() => setActiveId(entry.id)}><FileText size={16} className="row-icon" /><span className="row-text"><strong>{entryTitle(entry)}</strong><small>{entry.body.trim() ? `${entry.body.trim().length} 字 · ` : "空白 · "}{new Date(entry.updated).toLocaleDateString("zh-CN", { month: "short", day: "numeric" })}</small></span></button>;
          const expanded = (Boolean(search) && visibleChapters.length > 0) || expandedBooks[entry.id];
          return <div className="book-row" key={entry.id}>
            <div className={`book-line ${rowClass}`}>
              <button className="disclosure" aria-label={`${expanded ? "折叠" : "展开"}${entryTitle(entry)}`} aria-expanded={Boolean(expanded)} disabled={Boolean(search) && visibleChapters.length > 0} onClick={() => setExpandedBooks((old) => ({ ...old, [entry.id]: !expanded }))}>{expanded ? <ChevronDown size={15} /> : <ChevronRight size={15} />}</button>
              <button className="book-select" onClick={() => setActiveId(entry.id)}><BookOpen size={16} className="row-icon book-icon" /><span className="row-text"><strong>{entryTitle(entry)}</strong><small>{children.length} 个章节</small></span></button>
              <button className="icon-button book-rename" title={`重命名小说 ${entryTitle(entry)}`} onClick={() => rename(entry)}><Pencil size={13} /></button>
            </div>
            {expanded && <div className="chapter-list">{visibleChapters.map(({ chapter, index }) => <button key={chapter.id} className={`chapter-row ${current?.id === chapter.id ? "current" : ""}`} onClick={() => setActiveId(chapter.id)}><span className="chapter-index">{String(index + 1).padStart(2, "0")}</span><span title={entryTitle(chapter)}>{entryTitle(chapter)}</span></button>)}<button className="add-chapter" onClick={() => addChapter(entry)}><Plus size={13} />添加章节</button></div>}
          </div>;
        })}
        {filtered.length === 0 && <div className="empty-list"><div className="empty-illustration"><FilePlus2 size={22} /></div>{search ? <><strong>没有找到匹配的内容</strong><button className="secondary-button" onClick={() => setQuery("")}>清除搜索</button></> : <><strong>这里还很安静</strong><span>新建一篇文字，开始写作</span><button className="primary-button" onClick={addNote}><Plus size={15} />新建文稿</button><button className="secondary-button" onClick={addBook}><BookOpen size={15} />新建小说</button></>}</div>}
      </div>
      <div className="new-book-foot"><span>开始一个长篇故事？</span><button onClick={addBook}><Plus size={14} />新建小说</button></div>
    </section>}
    <section className="writing-area">
      {current ? <>
        <header className="editor-toolbar">
          <div className="crumbs">{bookForChapter ? <><button title={entryTitle(bookForChapter)} onClick={() => setActiveId(bookForChapter.id)}>{entryTitle(bookForChapter)}</button>{!reading && <button className="crumb-rename" title="重命名所属小说" onClick={() => rename(bookForChapter)}><Pencil size={12} /></button>}<ChevronRight size={13} /><span>章节</span></> : <span>{current.kind === "book" ? "小说作品" : "普通文稿"}</span>}</div>
          <div className="toolbar-right">
            <span className="saved-status" role="status"><i />{saveStatus}</span>
            {hasBody && <select className="writing-mode-select" aria-label="Markdown 显示模式" value={writingMode} onChange={(event) => changeMode(event.target.value as WritingMode)}>
              <option value="source">源码</option>
              <option value="live">即时渲染</option>
              <option value="read">阅读</option>
            </select>}
            <button className={`tool-button ${typewriter && !reading ? "tool-on" : ""}`} disabled={reading} onClick={() => setTypewriter(!typewriter)} aria-pressed={typewriter && !reading} title="打字机模式"><Type size={16} /></button>
            <button className={`tool-button ${focus ? "tool-on" : ""}`} onClick={() => { void changeFocus(!focus); }} aria-pressed={focus} aria-label="专注模式" title={keyHint("专注模式", "focus")}><Focus size={16} /></button>
            <button className="tool-button" onClick={() => setDark(!dark)} title="切换主题">{dark ? <Sun size={16} /> : <Moon size={16} />}</button>
            <span className="toolbar-divider" />
            {hasBody && !reading && <button className="tool-button markdown-guide-button" aria-label="Markdown 语法速查" title={keyHint("Markdown 语法速查", "guide")} onClick={openGuide}><CodeXml size={15} /><span>Markdown</span></button>}
            <button className="tool-button" title="快捷键" onClick={() => setSettings("shortcuts")}><Command size={16} /></button>
            {sessionAccountId && sessionToken && <WritingExport key={current.id} accountId={sessionAccountId} sessionToken={sessionToken}
              entry={current} book={current.kind === "book" ? { id: current.id, title: entryTitle(current) }
                : bookForChapter && { id: bookForChapter.id, title: entryTitle(bookForChapter) }}
              flush={flush} busyRef={transferBusy} notify={notify} />}
            {!reading && <button className="tool-button" title={`重命名${entryLabels[current.kind]}`} onClick={() => rename(current)}><Pencil size={16} /></button>}
            {hasBody && <button className={`tool-button page-compare-switch ${comparing ? "tool-on" : ""}`} role="switch" aria-label="分页对照" aria-checked={comparing} title={keyHint("分页对照", "compare")} onClick={toggleComparison}><PanelsTopLeft size={16} /></button>}
          </div>
        </header>
        {comparing && <div className="writing-page-switches" aria-label="切换对照页">
          <button type="button" aria-pressed={comparisonPage === "main"} onClick={() => setComparisonPage("main")}>主页面</button>
          <button type="button" aria-pressed={comparisonPage === "other"} onClick={() => setComparisonPage("other")}>对照页</button>
        </div>}
        <div key={`${current.id}:${vaultRevision}`} className={`writing-pages ${comparing ? "with-comparison" : ""}`} data-visible-page={comparisonPage}>
          <div className={`editor-scroll main-writing-page ${typewriter && hasBody && writingMode === "source" ? "typewriter" : ""}`}>
            <div className="editor-sheet">
              <div className="document-meta">
                <span className={`kind-chip ${current.kind}`}>{current.kind === "note" ? "MARKDOWN" : entryLabels[current.kind]}</span>
                <span>最后编辑于 {new Date(current.updated).toLocaleString("zh-CN", { month: "numeric", day: "numeric", hour: "2-digit", minute: "2-digit" })}</span>
                {!reading && <select className="folder-select" aria-label="选择分组" value={current.folderId ?? ""} onChange={(event) => updateEntry(current.id, { folderId: event.target.value || null })}>
                  <option value="">{bookForChapter?.folderId ? "跟随小说分组" : "未分组"}</option>{data.folders.map((folder) => <option key={folder.id} value={folder.id}>{folder.title}</option>)}
                </select>}
              </div>
              {reading ? <h1 className="title-input reading-title">{entryTitle(current)}</h1> :
                <input className="title-input" aria-label={`${entryLabels[current.kind]}标题`} value={current.title} onChange={(event) => updateEntry(current.id, { title: event.target.value })} onBlur={(event) => {
                  const title = event.target.value.trim() || `未命名${entryLabels[current.kind]}`;
                  if (title !== current.title) updateEntry(current.id, { title });
                }} placeholder={`未命名${entryLabels[current.kind]}`} />}
              {current.kind === "book" ? <div className="book-overview"><div className="book-cover"><BookOpen size={24} /><span>STORY</span></div><div className="book-overview-content"><h3>{entryTitle(current)}</h3><p>{chapterMap.get(current.id)?.length ?? 0} 个章节</p><button onClick={() => addChapter(current)}><Plus size={15} />新建章节</button><ol>{chapterMap.get(current.id)?.map((chapter) => <li key={chapter.id}><button onClick={() => setActiveId(chapter.id)}>{entryTitle(chapter)}</button></li>)}</ol></div></div> : <>
                <div className="markdown-input" hidden={writingMode !== "source"}>
                  <CodeMirror ref={editorRef} value={current.body} onChange={(value) => { if (!reading) updateEntry(current.id, { body: value }); }} extensions={editorExtensions} editable={!reading} readOnly={reading} basicSetup={{ lineNumbers: false, foldGutter: false, highlightActiveLine: false, bracketMatching: false, closeBrackets: false }} placeholder="从这里开始写下你的想法…" className="markdown-editor" />
                </div>
                {writingMode === "live" && <LiveMarkdownEditor ref={liveRef} editorRef={editorRef} source={current.body} typewriter={typewriter} />}
                {reading && <MarkdownReading source={current.body} docId="reading-main" />}
                <div className="editor-bottom"><span><span className="bottom-dot" />Markdown</span><span>{current.body.trim().length} 字 <span className="bottom-sep">·</span> {current.body.split(/\s+/).filter(Boolean).length} 词</span></div>
              </>}
            </div>
          </div>
          {comparing && <aside className="editor-scroll comparison-writing-page" aria-label="同章对照页">
            <header className="comparison-page-header">
              <span>对照页</span>
              <select className="writing-mode-select" aria-label="对照页显示模式" value={comparisonMode} onChange={(event) => setComparisonMode(event.target.value as "source" | "read")}>
                <option value="source">源码</option>
                <option value="read">阅读</option>
              </select>
            </header>
            <div className="editor-sheet">
              <h2 className="title-input reading-title">{entryTitle(current)}</h2>
              {comparisonMode === "source" ? <pre className="markdown-source-comparison">{current.body || "本页暂无正文。"}</pre> :
                <MarkdownReading source={current.body} docId="reading-comparison" />}
            </div>
          </aside>}
        </div>
      </> : <div className="welcome-state"><div className="welcome-glyph">卷</div><p className="eyebrow">A QUIET PLACE FOR WORDS</p><h2>留一点空白，<br />让灵感慢慢浮现。</h2><p>选择一篇文稿继续，或从一个新的故事开始。</p><div><button className="primary-button" onClick={addNote}><Plus size={16} />新建文稿</button><button className="secondary-button" onClick={addBook}><BookOpen size={16} />开始一部小说</button></div>{keyFor("newNote") && <span className="welcome-shortcut">{keyFor("newNote")} 新建文稿</span>}</div>}
      <div className="editor-edge"><span>零感卷轴</span><span>{current?.body.trim().length ?? 0} 字</span></div>
    </section>
    {(message || saveError) && <div className="toast" role="alert"><X size={14} />{message || `保存失败：${saveError}`} {saveError && <button onClick={() => { void flush().catch(() => {}); }}>重试</button>}</div>}
    {locking && <Modal label="正在锁定文库" onCancel={() => {}}><section className="recovery-dialog" role="status">正在保存并锁定文库…</section></Modal>}
    {nameDialog && <Modal label={nameLabel} onCancel={() => setNameDialog(null)}>
      <section className="recovery-dialog">
        <h2>{nameLabel}</h2>
        <form className="auth-form" onSubmit={submitName}>
          <label>{nameField}<input autoFocus onFocus={(event) => event.target.select()} required value={nameDialog.title} onChange={(event) => setNameDialog({ ...nameDialog, title: event.target.value })} /></label>
          {nameDialog.firstChapter !== undefined && <label>首章名称<input required onFocus={(event) => event.target.select()} value={nameDialog.firstChapter} onChange={(event) => setNameDialog({ ...nameDialog, firstChapter: event.target.value })} /></label>}
          <div className="dialog-actions">
            <button className="secondary-button" type="button" onClick={() => setNameDialog(null)}>取消</button>
            <button className="primary-button" disabled={!nameDialog.title.trim() || nameDialog.firstChapter?.trim() === ""}>{nameDialog.entry ? "保存名称" : "创建"}</button>
          </div>
        </form>
      </section>
    </Modal>}
    {showMarkdownGuide && <MarkdownGuide onClose={() => setShowMarkdownGuide(false)} onInsert={insertMarkdown} shortcuts={data.shortcuts} />}
    {settings === "shortcuts" && <ShortcutSettings shortcuts={data.shortcuts} onSave={(shortcuts) => setData((previous) => ({ ...previous, shortcuts }))} onClose={() => setSettings(null)} />}
    {settings === "settings" && <Modal label="设置" onCancel={() => setSettings(null)}>
      <section className="recovery-dialog">
        <button className="dialog-close" aria-label="关闭" onClick={() => setSettings(null)}><X size={16} /></button>
        <h2>设置</h2>
        <div className="settings-options">
          <label><input type="checkbox" checked={dark} onChange={(event) => setDark(event.target.checked)} />深色主题</label>
          <label><input type="checkbox" checked={typewriter} onChange={(event) => setTypewriter(event.target.checked)} />打字机模式</label>
        </div>
        <button className="secondary-button settings-shortcut-link" onClick={() => setSettings("shortcuts")}>快捷键设置</button>
      </section>
    </Modal>}
    {folderDialog && <Modal label="新建分组" onCancel={() => setFolderDialog(false)}><section className="recovery-dialog"><button className="dialog-close" aria-label="关闭" onClick={() => setFolderDialog(false)}><X size={16} /></button><h2>新建分组</h2><form className="auth-form" onSubmit={(event) => { event.preventDefault(); if (!newFolderTitle.trim()) return; const folder = { id: id(), title: newFolderTitle.trim() }; setData((old) => ({ ...old, folders: [...old.folders, folder] })); setSection(folder.id); setQuery(""); setFolderDialog(false); }}><label>分组名称<input autoFocus maxLength={80} required value={newFolderTitle} onChange={(event) => setNewFolderTitle(event.target.value)} /></label><button className="primary-button auth-submit" disabled={!newFolderTitle.trim()}>创建分组</button></form></section></Modal>}
    {recoveryCode && <Modal label="保存你的恢复密钥" onCancel={() => {}}><section className="recovery-dialog"><div className="recovery-icon"><KeyRound size={20} /></div><p className="eyebrow">ACCOUNT RECOVERY</p><h2>保存你的恢复密钥</h2><p>它是找回账户的唯一方式。请抄写并保存在安全的地方，关闭后将不再显示。</p><code>{recoveryCode}</code><button className="primary-button" onClick={() => setRecoveryCode(null)}><Check size={15} />我已妥善保存</button></section></Modal>}
    {showPasswordDialog && <Modal label="修改账户密码" onCancel={dismissPassword}><section className="recovery-dialog"><button className="dialog-close" onClick={dismissPassword} disabled={passwordBusy} aria-label="关闭"><X size={16} /></button><div className="recovery-icon"><KeyRound size={20} /></div><p className="eyebrow">ACCOUNT SECURITY</p><h2>修改账户密码</h2><form className="auth-form" onSubmit={changePassword}><label>当前密码<input autoFocus type="password" value={currentPassword} onChange={(e) => setCurrentPassword(e.target.value)} required autoComplete="current-password" /></label><label>新密码<input type="password" value={nextPassword} onChange={(e) => setNextPassword(e.target.value)} required minLength={8} autoComplete="new-password" /></label>{passwordError && <div className="form-error" role="alert">{passwordError}</div>}<button className="primary-button auth-submit" disabled={passwordBusy}>更新密码<ChevronRight size={16} /></button></form></section></Modal>}
  </main>;

  function dismissPassword() {
    if (passwordBusy) return;
    setCurrentPassword(""); setNextPassword(""); setPasswordError(""); setShowPasswordDialog(false);
  }

  function insertMarkdown(snippet: MarkdownSnippet) {
    const editor = editorRef.current?.view;
    setShowMarkdownGuide(false);
    if (!editor || reading) return;
    setComparisonPage("main");
    if (writingMode === "live") {
      const insert = () => liveRef.current?.run((view) => view.dispatch(markdownSnippetTransaction(view.state, snippet)));
      if (showMarkdownGuide || comparisonPage === "other") requestAnimationFrame(insert);
      else insert();
      return;
    }
    editor.dispatch(markdownSnippetTransaction(editor.state, snippet));
    requestAnimationFrame(() => {
      if (editor.dom.isConnected) editor.focus();
    });
  }

  function changeMode(mode: WritingMode) {
    setWritingMode(mode);
    setComparisonPage("main");
  }

  function toggleComparison() {
    if (!comparing) setComparisonMode(writingMode === "source" ? "read" : "source");
    setComparisonPage("main");
    setCompare(!comparing);
  }

  function openGuide() {
    setComparisonPage("main");
    setShowMarkdownGuide(true);
  }

  async function changeFocus(enabled: boolean) {
    if (fullscreenPending.current) return;
    fullscreenPending.current = true;
    try {
      if (isTauri() && !mobile) await getCurrentWindow().setFullscreen(enabled);
      setFocus(enabled);
    } catch (error) {
      notify(String(error));
    } finally {
      fullscreenPending.current = false;
    }
  }
}
