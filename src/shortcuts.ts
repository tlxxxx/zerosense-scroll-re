import { markdownSnippets, type MarkdownSnippet } from "./markdownSnippets";

const applicationShortcuts = [
  { id: "guide", label: "Markdown 语法速查", defaultKey: "Ctrl+Shift+M" },
  { id: "search", label: "搜索文稿与章节", defaultKey: "Ctrl+K" },
  { id: "newNote", label: "新建普通文稿", defaultKey: "Ctrl+N" },
  { id: "save", label: "立即保存", defaultKey: "Ctrl+S" },
  { id: "focus", label: "切换全屏专注模式", defaultKey: "F11" },
  { id: "compare", label: "切换分页对照", defaultKey: "Ctrl+Alt+P" },
  { id: "sourceMode", label: "切换到源码", defaultKey: "Ctrl+Alt+1" },
  { id: "liveMode", label: "切换到即时渲染", defaultKey: "Ctrl+Alt+2" },
  { id: "readMode", label: "切换到阅读", defaultKey: "Ctrl+Alt+3" },
] as const;

const snippetKeys: Record<MarkdownSnippet, string> = {
  heading: "Ctrl+Shift+1", bold: "Ctrl+B", italic: "Ctrl+I", strike: "Ctrl+Shift+2",
  highlight: "Ctrl+Shift+3", quote: "Ctrl+Shift+4", list: "Ctrl+Shift+5", task: "Ctrl+Shift+6",
  table: "Ctrl+Shift+7", footnote: "Ctrl+Shift+8", code: "Ctrl+Shift+9", math: "Ctrl+Shift+0", toc: "Ctrl+Alt+T",
};

export type ShortcutCommand = typeof applicationShortcuts[number]["id"] | MarkdownSnippet;
export type ShortcutOverrides = Partial<Record<ShortcutCommand, string>>;
export const shortcutCatalog = [
  ...applicationShortcuts,
  ...markdownSnippets.map(({ id, label }) => ({ id, label: `插入${label}`, defaultKey: snippetKeys[id] })),
];

export function shortcutKey(overrides: ShortcutOverrides | undefined, id: ShortcutCommand) {
  return overrides?.[id] ?? shortcutCatalog.find((command) => command.id === id)?.defaultKey ?? "";
}

const modifiers = ["Ctrl", "Alt", "Shift"];
const mainKey = /^(?:[A-Z0-9]|F(?:[1-9]|1[0-9]|2[0-4]))$/;
const reserved = new Set([
  "Alt+F4", "Alt+F10", "Alt+Shift+F10", "Ctrl+Alt+Delete", "Ctrl+Shift+Esc",
  "Ctrl+A", "Ctrl+C", "Ctrl+V", "Ctrl+X", "Ctrl+Y", "Ctrl+Z", "Ctrl+Shift+Z",
  "Ctrl+Shift+C", "Ctrl+Shift+V", "Ctrl+Alt+A", "Ctrl+Alt+Z",
]);

export function shortcutFromEvent(event: KeyboardEvent) {
  if (event.metaKey || event.isComposing || event.keyCode === 229 || event.getModifierState("AltGraph") || event.location === 3) return "";
  const digit = /^Digit([0-9])$/.exec(event.code)?.[1];
  const key = digit ?? event.key.toUpperCase();
  if (!mainKey.test(key)) return "";
  return [event.ctrlKey && "Ctrl", event.altKey && "Alt", event.shiftKey && "Shift", key].filter(Boolean).join("+");
}

export function normalizeShortcut(input: string) {
  if (!input.trim()) return "";
  const parts = input.trim().split("+").map((part) => part.trim().toUpperCase());
  if (parts.some((part) => /^(META|WIN|WINDOWS|CMD|COMMAND|SUPER)$/.test(part))) throw Error("Windows 徽标键组合由系统处理。");
  const key = parts.pop() ?? "";
  const mods = modifiers.filter((name) => parts.includes(name.toUpperCase()) || (name === "Ctrl" && parts.includes("CONTROL")));
  if (mods.length !== parts.length) throw Error("请检查修饰键名称及重复按键。");
  const binding = [...mods, key].join("+");
  if (key === "F12" || reserved.has(binding)) throw Error("该组合已由系统或基础编辑命令使用。");
  if (!mainKey.test(key) || (!/^F\d+$/.test(key) && !mods.includes("Ctrl") && !mods.includes("Alt"))) {
    throw Error("请使用 Ctrl 或 Alt 搭配字母或数字，也可使用功能键。");
  }
  return binding;
}

export function changedShortcut(overrides: ShortcutOverrides | undefined, id: ShortcutCommand, input: string): ShortcutOverrides {
  const binding = normalizeShortcut(input);
  const conflict = binding && shortcutCatalog.find((command) => command.id !== id && shortcutKey(overrides, command.id) === binding);
  if (conflict) throw Error(`该组合已分配给「${conflict.label}」。`);
  const saved = { ...overrides };
  if (binding === shortcutKey(undefined, id)) delete saved[id];
  else saved[id] = binding;
  return saved;
}

export function readShortcutOverrides(value: unknown) {
  const saved: ShortcutOverrides = {};
  if (!value || typeof value !== "object") return saved;
  for (const { id } of shortcutCatalog) {
    const input = (value as Record<string, unknown>)[id];
    if (typeof input !== "string") continue;
    try { saved[id] = normalizeShortcut(input); } catch { /* Defaults cover invalid stored values. */ }
  }
  return saved;
}
