import { invoke, isTauri } from "@tauri-apps/api/core";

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
}

export type CatalogState =
  | { kind: "local" | "loading" }
  | { kind: "ready"; items: CatalogItem[] }
  | { kind: "failed"; message: string };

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

export function initialCatalogState(): CatalogState {
  return { kind: isTauri() ? "loading" : "local" };
}

export function loadCatalog(): Promise<CatalogState> {
  loading ??= invoke<CatalogItem[]>("load_catalog")
    .then((items): CatalogState => ({ kind: "ready", items }))
    .catch((error: unknown): CatalogState => ({ kind: "failed", message: statusMessages.get(error) ?? "无法连接 Notion" }))
    .finally(() => { loading = undefined; });
  return loading;
}
