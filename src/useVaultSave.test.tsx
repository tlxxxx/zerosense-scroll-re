import { act, create, type ReactTestRenderer } from "react-test-renderer";
import { afterEach, beforeEach, describe, expect, it, vi } from "vitest";
import { useVaultSave } from "./useVaultSave";

const mocks = vi.hoisted(() => ({ invoke: vi.fn(), onCloseRequested: vi.fn(), destroy: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke: mocks.invoke, isTauri: () => true }));
vi.mock("@tauri-apps/api/window", () => ({ getCurrentWindow: () => mocks }));

describe("encrypted vault save lifecycle", () => {
  let renderer: ReactTestRenderer;
  let saved: ReturnType<typeof useVaultSave>;
  const transferBusy = { current: false };
  const data = { version: 1, documents: [{ title: "第一章", body: "初稿" }], folders: [] };
  function Harness({ content = data, token = "session-A" }: { content?: typeof data; token?: string }) {
    saved = useVaultSave(content, "account-A", token, transferBusy);
    return null;
  }
  beforeEach(() => {
    transferBusy.current = false;
    vi.useFakeTimers(); mocks.invoke.mockReset().mockResolvedValue(undefined);
    mocks.destroy.mockReset().mockResolvedValue(undefined);
    mocks.onCloseRequested.mockReset().mockResolvedValue(() => {});
    act(() => { renderer = create(<Harness />); });
  });
  afterEach(() => { act(() => renderer.unmount()); vi.useRealTimers(); });
  it("debounces edits and sends the unlocked session token", async () => {
    act(() => renderer.update(<Harness content={{ ...data, documents: [{ title: "第一章", body: "修订稿" }] }} />));
    await act(async () => { await vi.advanceTimersByTimeAsync(450); });
    expect(mocks.invoke).toHaveBeenCalledTimes(1);
    expect(mocks.invoke).toHaveBeenCalledWith("save_data", expect.objectContaining({ sessionToken: "session-A", accountId: "account-A", data: expect.objectContaining({ documents: [{ title: "第一章", body: "修订稿" }] }) }));
    expect(saved.status).toBe("已保存");
  });
  it("flushes the latest edit immediately before logout", async () => {
    await act(async () => { await saved.flush(); });
    await act(async () => { await vi.advanceTimersByTimeAsync(450); });
    expect(mocks.invoke).toHaveBeenCalledTimes(1);
  });
  it("serializes writes so an older save cannot finish after a newer save", async () => {
    let finish!: () => void;
    mocks.invoke.mockImplementationOnce(() => new Promise<void>((resolve) => { finish = resolve; }));
    let first!: Promise<void>;
    act(() => { first = saved.flush(); });
    await act(async () => { await Promise.resolve(); });
    act(() => renderer.update(<Harness content={{ ...data, documents: [] }} />));
    let second!: Promise<void>;
    act(() => { second = saved.flush(); });
    expect(mocks.invoke).toHaveBeenCalledTimes(1);
    await act(async () => { finish(); await first; await second; });
    expect(mocks.invoke).toHaveBeenCalledTimes(2);
    expect(saved.status).toBe("已保存");
  });
  it("keeps the window open when saving fails and allows retry", async () => {
    mocks.invoke.mockRejectedValueOnce(new Error("磁盘已满"));
    const listener = mocks.onCloseRequested.mock.calls[0][0];
    const event = { preventDefault: vi.fn() };
    await act(async () => { await listener(event); });
    expect(event.preventDefault).toHaveBeenCalled();
    expect(mocks.destroy).not.toHaveBeenCalled();
    expect(saved.status).toBe("保存失败");
    await act(async () => { await listener(event); });
    expect(mocks.destroy).toHaveBeenCalledTimes(1);
  });
  it("does not overwrite the vault with stale data when the window is closed during a transfer", async () => {
    const listener = mocks.onCloseRequested.mock.calls[0][0];
    const event = { preventDefault: vi.fn() };
    transferBusy.current = true;
    await act(async () => { await listener(event); });
    expect(event.preventDefault).toHaveBeenCalled();
    expect(mocks.invoke).not.toHaveBeenCalled();
    expect(mocks.destroy).not.toHaveBeenCalled();
  });
});
