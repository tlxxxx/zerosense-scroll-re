import { describe, expect, it } from "vitest";
import { changedShortcut, normalizeShortcut, readShortcutOverrides, shortcutCatalog, shortcutFromEvent, shortcutKey } from "./shortcuts";

function keyEvent(event: Partial<KeyboardEvent>) {
  return { key: "", code: "", getModifierState: () => false, ...event } as KeyboardEvent;
}

describe("writing shortcuts", () => {
  it("provides a unique, valid default for every command", () => {
    const keys = shortcutCatalog.map(({ defaultKey }) => defaultKey);
    expect(new Set(keys).size).toBe(keys.length);
    expect(keys.map(normalizeShortcut)).toEqual(keys);
    expect(shortcutKey(undefined, "guide")).toBe("Ctrl+Shift+M");
  });

  it("recognizes shifted digits but leaves IME and Windows logo combinations alone", () => {
    const event = keyEvent({ key: "!", code: "Digit1", ctrlKey: true, shiftKey: true });
    expect(shortcutFromEvent(event)).toBe("Ctrl+Shift+1");
    expect(shortcutFromEvent(keyEvent({ ...event, isComposing: true }))).toBe("");
    expect(shortcutFromEvent(keyEvent({ ...event, metaKey: true }))).toBe("");
    expect(shortcutFromEvent(keyEvent({ ...event, getModifierState: () => true }))).toBe("");
  });

  it("supports recording, disabling and resetting a saved override", () => {
    let settings = changedShortcut(undefined, "guide", " alt + control + m ");
    expect(shortcutKey(readShortcutOverrides(settings), "guide")).toBe("Ctrl+Alt+M");
    settings = changedShortcut(settings, "guide", "");
    expect(shortcutKey(readShortcutOverrides(settings), "guide")).toBe("");
    settings = changedShortcut(settings, "guide", "CTRL+SHIFT+M");
    expect(settings).toEqual({});
    expect(shortcutKey(settings, "guide")).toBe("Ctrl+Shift+M");
  });

  it("rejects conflicts, bare typing keys and reserved operating system or editing combinations", () => {
    expect(() => changedShortcut(undefined, "guide", "Ctrl+K")).toThrow("搜索文稿");
    expect(() => normalizeShortcut("Win+D")).toThrow();
    expect(() => normalizeShortcut("Alt+F4")).toThrow();
    expect(() => normalizeShortcut("Ctrl+Z")).toThrow();
    expect(() => normalizeShortcut("F")).toThrow();
    expect(readShortcutOverrides({ guide: "Win+D", unknown: "Ctrl+Alt+Q" })).toEqual({});
  });
});
