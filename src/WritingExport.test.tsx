import { act, create, type ReactTestRenderer } from "react-test-renderer";
import { expect, it, vi } from "vitest";
import WritingExport from "./WritingExport";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

it("exports the full book from a chapter after flushing edits and can switch to the current chapter", async () => {
  invoke.mockResolvedValueOnce(false).mockResolvedValueOnce(true);
  const busyRef = { current: false };
  const notify = vi.fn();
  let finishSave!: () => void;
  const flush = vi.fn().mockImplementationOnce(() => new Promise<void>((resolve) => { finishSave = resolve; }))
    .mockResolvedValue(undefined);
  let view!: ReactTestRenderer;
  await act(async () => {
    view = create(<WritingExport accountId="account" sessionToken="token"
      entry={{ id: "chapter", kind: "chapter" }} book={{ id: "novel", title: "小说" }}
      flush={flush} busyRef={busyRef} notify={notify} />);
  });
  const button = () => view.root.findAllByType("button").find((node) => node.children.includes("选择位置并导出"))!;
  await act(async () => view.root.findByProps({ "aria-label": "导出章节或书本" }).props.onClick());
  expect(view.root.findByProps({ "aria-label": "导出格式" }).props.value).toBe("epub");
  await act(async () => button().props.onClick());
  expect(busyRef.current).toBe(true);
  expect(invoke).not.toHaveBeenCalled();
  await act(async () => finishSave());
  expect(invoke).toHaveBeenNthCalledWith(1, "export_documents", {
    accountId: "account", sessionToken: "token", scope: "book", target: "novel", format: "epub",
  });
  await act(async () => view.root.findByProps({ "aria-label": "导出范围" }).props.onChange({ target: { value: "document" } }));
  await act(async () => view.root.findByProps({ "aria-label": "导出格式" }).props.onChange({ target: { value: "pdf" } }));
  await act(async () => button().props.onClick());
  expect(invoke).toHaveBeenNthCalledWith(2, "export_documents", {
    accountId: "account", sessionToken: "token", scope: "document", target: "chapter", format: "pdf",
  });
  expect(notify).toHaveBeenCalledWith("文件已导出");
  expect(busyRef.current).toBe(false);
  act(() => view.unmount());
});
