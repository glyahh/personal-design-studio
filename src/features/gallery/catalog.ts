import { invoke, isTauri } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";

export interface CatalogItem {
  id: string;
  name: string;
  kind: string;
  status: string;
  tags: string[];
  technology: string[];
  rating: number | null;
  favorite: boolean;
  notionUrl: string;
  originalUrl: string | null;
  license: string;
  lastEdited: string;
  version: { path: string; commitSha: string } | null;
  versionKey: string | null;
  review?: { note: string; reference: string; at: number; checked: boolean } | null;
  revision?: string;
  cover?: string | null;
  trashed?: boolean;
  shared?: boolean;
  dirty?: boolean;
  conflict?: boolean;
}

interface CatalogSnapshot {
  syncedAt: string;
  items: CatalogItem[];
  authorized: boolean;
  assetsRepository: string | null;
}

type CatalogState =
  | { kind: "local"; snapshot: null }
  | { kind: "loading"; snapshot: CatalogSnapshot | null }
  | { kind: "ready"; snapshot: CatalogSnapshot }
  | { kind: "failed"; snapshot: CatalogSnapshot | null; message: string };

const statusMessages = new Map<unknown, string>([
  ["missingConfig", "未配置 Notion 数据源"],
  ["missingCredential", "未配置 Notion 凭据"],
  ["credentialUnavailable", "无法读取系统凭据"],
  ["invalidCredential", "Notion 凭据无效"],
  ["accessDenied", "无权访问 Notion 素材库"],
  ["sourceUnavailable", "找不到 Notion 素材库"],
  ["rateLimited", "请求频繁，请稍后重试"],
  ["incompleteResponse", "同步数据不完整"],
]);

let loading: Promise<CatalogState> | undefined;

function readCatalog() {
  return invoke<CatalogSnapshot | null>("read_catalog").catch(() => null);
}

function loadCatalog(): Promise<CatalogState> {
  loading ??= invoke<CatalogSnapshot>("load_catalog")
    .then((snapshot): CatalogState => ({ kind: "ready", snapshot }))
    .catch(
      async (error: unknown): Promise<CatalogState> => ({
        kind: "failed",
        message: statusMessages.get(error) ?? "无法连接 Notion",
        snapshot: await readCatalog(),
      }),
    )
    .finally(() => {
      loading = undefined;
    });
  return loading;
}

export interface LibrarySnapshot {
  items: CatalogItem[];
  migrationDone: boolean;
  hasLegacy: boolean;
  repository: string | null;
  syncMode: "off" | "pull" | "both";
  lastSync: string | null;
}
export type SaveItem = (item: CatalogItem, files?: Record<string, string>) => Promise<void>;
type ReadableSetting = "agent" | "draft" | "examples";
export function setting(key: ReadableSetting | "sync", value: string) {
  if (!isTauri()) {
    localStorage.setItem("studio." + key, value);
    return Promise.resolve();
  }
  return invoke<void>("save_setting", { key, value });
}
export function readSetting(key: ReadableSetting) {
  if (!isTauri()) return Promise.resolve(localStorage.getItem("studio." + key));
  return invoke<string | null>("read_setting", { key });
}
export function message(error: unknown) {
  return error instanceof Error ? error.message : String(error);
}
export function useCatalog() {
  const [catalog, setCatalog] = useState<CatalogState>({
    kind: isTauri() ? "loading" : "local",
    snapshot: null,
  });
  const [library, setLibrary] = useState<LibrarySnapshot | null>(null);
  const [syncing, setSyncing] = useState(false);
  const [notice, setNotice] = useState("");
  const generation = useRef(0);
  const running = useRef(false);
  const migrating = useRef(false);
  const reload = useCallback(async () => {
    if (!isTauri()) return null;
    const epoch = ++generation.current;
    const local = await invoke<LibrarySnapshot>("read_library");
    if (epoch === generation.current && local) setLibrary(local);
    return local;
  }, []);
  const migrate = useCallback(async () => {
    if (migrating.current || !isTauri()) return;
    migrating.current = true;
    setCatalog((prev) => ({ kind: "loading", snapshot: prev.snapshot }));
    try {
      const result = await loadCatalog();
      setCatalog(result);
      if (result.kind === "ready") {
        const missed = await invoke<string[]>("migrate_catalog");
        await reload();
        if (missed?.length) setNotice("待下载：" + missed.join("、"));
      }
    } catch (e) {
      setNotice(message(e));
    } finally {
      migrating.current = false;
    }
  }, [reload]);
  const sync = useCallback(async () => {
    if (running.current || !isTauri()) return;
    running.current = true;
    setSyncing(true);
    try {
      await invoke("sync_library");
      setNotice("");
    } catch (e) {
      setNotice(message(e));
    } finally {
      running.current = false;
      setSyncing(false);
      await reload().catch((e) => setNotice(message(e)));
    }
  }, [reload]);
  useEffect(() => {
    let active = true;
    void reload()
      .then(async (local) => {
        if (!isTauri() || !active) return;
        if (local && (!local.hasLegacy || local.migrationDone)) {
          setCatalog({ kind: "local", snapshot: null });
          return;
        }
        const cached = await readCatalog();
        if (!active) return;
        if (cached)
          setCatalog((prev) => (prev.kind === "loading" ? { ...prev, snapshot: cached } : prev));
        void migrate();
      })
      .catch((e) => {
        setNotice(message(e));
        setCatalog({ kind: "local", snapshot: null });
      });
    return () => {
      active = false;
    };
  }, [reload, migrate]);
  const mode = library?.syncMode;
  const repository = library?.repository;
  useEffect(() => {
    if (!repository || mode === "off") return;
    const first = setTimeout(sync, 1800);
    const timer = setInterval(sync, 15 * 60 * 1000);
    window.addEventListener("online", sync);
    return () => {
      clearTimeout(first);
      clearInterval(timer);
      window.removeEventListener("online", sync);
    };
  }, [mode, repository, sync]);
  const save: SaveItem = useCallback(async (item, files) => {
    const { revision, shared, dirty, conflict, ...entry } = item;
    const updated = await invoke<LibrarySnapshot>("save_record", {
      entry,
      expected: revision ?? null,
      files: files ?? null,
      shared: shared ?? false,
    });
    ++generation.current;
    setLibrary(updated);
  }, []);
  const pending = library?.items
    .filter((i) => i.dirty && !i.conflict)
    .map((i) => i.revision)
    .join(",");
  useEffect(() => {
    if (!pending || mode !== "both" || !repository) return;
    const id = setTimeout(sync, 5000);
    return () => clearTimeout(id);
  }, [pending, mode, repository, sync]);
  return {
    catalog,
    library,
    save,
    reload,
    migrate,
    refresh: migrate,
    sync,
    syncing,
    notice,
    setNotice,
  };
}
