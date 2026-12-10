import { invoke, isTauri } from "@tauri-apps/api/core";
import { useCallback, useEffect, useState } from "react";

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
    .catch(async (error: unknown): Promise<CatalogState> => ({
      kind: "failed",
      message: statusMessages.get(error) ?? "无法连接 Notion",
      snapshot: await readCatalog(),
    }))
    .finally(() => { loading = undefined; });
  return loading;
}

export function useCatalog() {
  const [catalog, setCatalog] = useState<CatalogState>(() => ({
    kind: isTauri() ? "loading" : "local",
    snapshot: null,
  }));

  useEffect(() => {
    if (!isTauri()) return;
    let active = true;
    void readCatalog().then((snapshot) => {
      if (active && snapshot) {
        setCatalog((current) =>
          current.kind === "loading" && !current.snapshot
            ? { ...current, snapshot }
            : current,
        );
      }
    });
    void loadCatalog().then((result) => {
      if (active) setCatalog(result);
    });
    return () => { active = false; };
  }, []);

  const refresh = useCallback(() => {
    setCatalog((current) => ({ kind: "loading", snapshot: current.snapshot }));
    void loadCatalog().then(setCatalog);
  }, []);

  return { catalog, refresh };
}
