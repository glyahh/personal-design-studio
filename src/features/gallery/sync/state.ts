import { reportFailure } from "@/components/studio/FailureNotice";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import { useCallback, useEffect, useRef, useState } from "react";

export const services = {
  onedrive: "OneDrive",
  notion: "Notion",
  github: "GitHub",
  folder: "自定义文件夹",
};

export type Provider = keyof typeof services;
export type Plan = {
  id: string;
  provider: Provider;
  label: string;
  upload: number;
  download: number;
  same: number;
  conflicts: number;
  blocked: number;
};

export type SyncView = {
  provider: Provider | null;
  label: string;
  enabled: boolean;
  phase: "off" | "checking" | "running" | "current" | "folder" | "offline" | "attention";
  completed: number;
  total: number;
  items: {
    id: string;
    name: string;
    state: "queued" | "transferring" | "verified" | "blocked" | "conflict";
    message: string;
  }[];
  lastSync: string | null;
  error: string;
  epoch: number;
  seq: number;
};

const initial: SyncView = {
  provider: null,
  label: "",
  enabled: false,
  phase: "off",
  completed: 0,
  total: 0,
  items: [],
  lastSync: null,
  error: "",
  epoch: -1,
  seq: -1,
};

export function useSync(reload: () => Promise<unknown>, report: (e: unknown) => void) {
  const [view, setView] = useState(initial);
  const latest = useRef(initial);
  const accept = useCallback(
    (next: SyncView) => {
      const previous = latest.current;
      if (
        !next ||
        next.epoch < previous.epoch ||
        (next.epoch === previous.epoch && next.seq <= previous.seq)
      )
        return;
      latest.current = next;
      setView(next);
      if (next.phase === "attention" || next.phase === "offline") {
        const detail = next.error || next.items.find((row) => row.state === "blocked")?.message;
        if (detail) reportFailure(next.phase === "offline" ? "等待联网" : "同步未完成", detail);
      }
      if (
        next.phase !== "checking" &&
        next.phase !== "running" &&
        (previous.epoch !== -1 || next.phase !== "off")
      ) {
        void reload().catch(report);
      }
    },
    [reload, report],
  );
  const read = useCallback(async () => {
    if (isTauri()) accept(await invoke<SyncView>("read_sync"));
  }, [accept]);

  useEffect(() => {
    if (!isTauri()) return;
    let active = true;
    const subscription = listen<SyncView>("sync-status", ({ payload }) => {
      if (active) accept(payload);
    });
    void subscription
      .then(() => {
        if (active) return read();
      })
      .catch(report);
    const online = () => {
      void invoke("sync_online").then(read).catch(report);
    };
    window.addEventListener("online", online);
    return () => {
      active = false;
      window.removeEventListener("online", online);
      void subscription.then((unsubscribe) => unsubscribe()).catch(report);
    };
  }, [accept, read, report]);

  return { view, accept, read };
}
