import { act, create, type ReactTestRenderer } from "react-test-renderer";
import { beforeEach, afterEach, expect, it, vi } from "vitest";
import VaultTools from "./VaultTools";
const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));
let view: ReactTestRenderer;
const flush=vi.fn().mockResolvedValue(undefined), reload=vi.fn().mockResolvedValue(undefined);
const props={accountId:"A",sessionToken:"new-session",flush,reload,busyRef:{current:false},currentId:"ch",bookId:"book",folderId:"folder",folders:[{id:"folder",title:"分组"}],books:[{id:"book",title:"小说"}]};
const click=async (label:string) => { const button=view.root.findAllByType("button").find((b)=>b.children.filter((c)=>typeof c==="string").join("")===label);if(!button)throw Error(label);await act(async()=>{await button.props.onClick();}); };
beforeEach(async()=>{vi.useFakeTimers();invoke.mockReset().mockResolvedValue([]);flush.mockClear();reload.mockClear();await act(async()=>{view=create(<VaultTools {...props}/>);});});
afterEach(()=>{act(()=>view.unmount());vi.useRealTimers();});
it("manual and scheduled snapshots flush current data and pass session credentials",async()=>{
  await click("备份与导入导出");await click("立即备份");expect(flush).toHaveBeenCalled();expect(invoke).toHaveBeenCalledWith("snapshot_create",{accountId:"A",sessionToken:"new-session"});
  flush.mockClear();await act(async()=>{await vi.advanceTimersByTimeAsync(15*60*1000);});expect(flush).toHaveBeenCalledTimes(1);
});
it("exports the selected novel and reloads after batch import",async()=>{
  await click("备份与导入导出");await act(async()=>view.root.findByProps({"aria-label":"导出范围"}).props.onChange({target:{value:"book"}}));await click("导出明文文件");
  expect(invoke).toHaveBeenCalledWith("export_documents",expect.objectContaining({scope:"book",target:"book",format:"md"}));
  invoke.mockResolvedValueOnce(2);await click("导入文件夹");expect(invoke).toHaveBeenCalledWith("import_documents",expect.objectContaining({directory:true,bookId:"book",folderId:"folder"}));expect(reload).toHaveBeenCalledTimes(1);
});
it("requires confirmation before restoring and reloads the restored vault",async()=>{
  invoke.mockResolvedValueOnce(["00000000001700000000-000000001-test.vault.bak"]);await click("备份与导入导出");await click("恢复");expect(invoke).not.toHaveBeenCalledWith("snapshot_restore",expect.anything());
  invoke.mockResolvedValueOnce(undefined).mockResolvedValueOnce([]);await click("确认恢复");expect(invoke).toHaveBeenCalledWith("snapshot_restore",expect.objectContaining({accountId:"A",sessionToken:"new-session"}));expect(reload).toHaveBeenCalled();
});
it("keeps import targets independent of export selections", async () => {
  await click("备份与导入导出");
  await act(async () => view.root.findByProps({ "aria-label": "导出范围" }).props.onChange({ target: { value: "book" } }));
  await act(async () => view.root.findByProps({ "aria-label": "导出作品" }).props.onChange({ target: { value: "" } }));
  await act(async () => view.root.findByProps({ "aria-label": "导入到分组" }).props.onChange({ target: { value: "" } }));
  invoke.mockResolvedValueOnce(1);
  await click("选择多个文件");
  expect(invoke).toHaveBeenCalledWith("import_documents", expect.objectContaining({ bookId: "book", folderId: "" }));
});

it("does not autosave during a native transfer or restore", async () => {
  await click("备份与导入导出");
  let finish!: (count: number) => void;
  invoke.mockImplementationOnce(() => new Promise<number>((resolve) => { finish = resolve; }));
  await click("导入文件夹");
  expect(props.busyRef.current).toBe(true);
  flush.mockClear();
  await act(async () => { await vi.advanceTimersByTimeAsync(15 * 60 * 1000); });
  expect(flush).not.toHaveBeenCalled();
  await act(async () => { finish(1); });
  expect(props.busyRef.current).toBe(false);
});
