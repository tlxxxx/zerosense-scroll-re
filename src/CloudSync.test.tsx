import { act, create, type ReactTestRenderer } from "react-test-renderer";
import { afterEach, beforeEach, expect, it, vi } from "vitest";
import CloudSync from "./CloudSync";

const { invoke } = vi.hoisted(() => ({ invoke: vi.fn() }));
vi.mock("@tauri-apps/api/core", () => ({ invoke }));

const settings = {
  backup: null,
  webdav: { url: "https://dav.example.com/vault.zsv", username: "writer" },
  onedrive: null,
  google: null,
  onedriveConfigured: false,
  googleConfigured: false,
};
const backup = "D:/Backups";
const flush = vi.fn().mockResolvedValue(undefined);
const reload = vi.fn().mockResolvedValue(undefined);
let view: ReactTestRenderer;

function button(label: string) {
  const result = view.root.findAllByType("button").find((entry) => entry.children.filter((child) => typeof child === "string").join("") === label);
  if (!result) throw new Error(`Missing button ${label}`);
  return result;
}

async function click(label: string) {
  await act(async () => { button(label).props.onClick(); });
}

async function openWebdav() {
  await click("多端同步");
  await act(async () => {
    view.root.findByType("select").props.onChange({ target: { value: "webdav" } });
    view.root.findByProps({ placeholder: "至少 8 个字符" }).props.onChange({ target: { value: "example passphrase" } });
  });
}

beforeEach(async () => {
  invoke.mockReset().mockResolvedValue(settings);
  flush.mockClear();
  reload.mockClear();
  await act(async () => {
    view = create(<CloudSync accountId="A" sessionToken="session" flush={flush} reload={reload} busyRef={{ current: false }} />);
  });
});

afterEach(() => { act(() => view.unmount()); });

it("prompts after local login and enables download when the backup folder is saved", async () => {
  expect(view.root.findByProps({ "aria-label": "设置下载备份目录" })).toBeDefined();
  await click("稍后设置");
  await openWebdav();
  expect(button("上传").props.disabled).toBe(false);
  expect(button("下载").props.disabled).toBe(true);
  invoke.mockResolvedValueOnce({ ...settings, backup });
  await click("选择目录");
  expect(button("下载").props.disabled).toBe(false);
});

it("reports failed backup and only reloads after a successful confirmed download", async () => {
  invoke.mockResolvedValueOnce({ ...settings, backup });
  await click("选择目录");
  await openWebdav();
  await click("下载");
  expect(invoke).not.toHaveBeenCalledWith("sync_cloud", expect.anything());

  invoke.mockRejectedValueOnce("备份目录不可写");
  await click("确认下载");
  expect(view.root.findByProps({ "aria-label": "下载失败" })).toBeDefined();
  expect(reload).not.toHaveBeenCalled();
  await click("确定");

  await click("下载");
  invoke.mockResolvedValueOnce(`${backup}/saved.zsv`);
  await click("确认下载");
  expect(invoke).toHaveBeenLastCalledWith("sync_cloud", expect.objectContaining({ provider: "webdav", direction: "download" }));
  expect(flush).toHaveBeenCalledTimes(2);
  expect(reload).toHaveBeenCalledTimes(1);
  expect(view.root.findByProps({ "aria-label": "下载完成" })).toBeDefined();
});
