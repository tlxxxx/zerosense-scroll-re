import { useCallback, useEffect, useRef, useState, type RefObject } from "react";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import { mobile } from "./platform";

export function useVaultSave(data: unknown, accountId: string | null, sessionToken: string | null, transferBusy?: RefObject<boolean>) {
  const latest = useRef({ data, accountId, sessionToken });
  if (latest.current.data !== data || latest.current.accountId !== accountId || latest.current.sessionToken !== sessionToken) latest.current = { data, accountId, sessionToken };
  const queue = useRef(Promise.resolve());
  const timer = useRef<ReturnType<typeof setTimeout>>();
  const [status, setStatus] = useState("已保存");
  const [error, setError] = useState("");
  const closing = useRef(false);
  const flush = useCallback(() => {
    clearTimeout(timer.current);
    const snapshot = latest.current;
    if (!snapshot.accountId || !snapshot.sessionToken) return queue.current;
    setStatus("保存中…");
    const task = queue.current.catch(() => {}).then(async () => {
      await invoke("save_data", { data: snapshot.data, accountId: snapshot.accountId, sessionToken: snapshot.sessionToken });
      if (latest.current === snapshot) { setStatus("已保存"); setError(""); }
    });
    queue.current = task;
    return task.catch((reason) => {
      if (latest.current === snapshot) { setStatus("保存失败"); setError(String(reason)); }
      throw reason;
    });
  }, []);
  useEffect(() => {
    if (!accountId) return;
    setStatus("待保存");
    timer.current = setTimeout(() => { void flush().catch(() => {}); }, 450);
    return () => clearTimeout(timer.current);
  }, [data, accountId, sessionToken, flush]);
  useEffect(() => {
    if (!isTauri()) return;
    if (mobile) {
      const onVisibility = () => {
        if (document.visibilityState === "hidden" && !transferBusy?.current) void flush().catch(() => {});
      };
      document.addEventListener("visibilitychange", onVisibility);
      return () => document.removeEventListener("visibilitychange", onVisibility);
    }
    const unlisten = getCurrentWindow().onCloseRequested(async (event) => {
      event.preventDefault();
      if (closing.current || transferBusy?.current) return;
      closing.current = true;
      try { await flush(); await getCurrentWindow().destroy(); }
      catch { closing.current = false; }
    });
    return () => { void unlisten.then((stop) => stop()); };
  }, [flush, transferBusy]);
  return { flush, status, error };
}
