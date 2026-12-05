import { invoke, isTauri } from "@tauri-apps/api/core";

interface PreviewTicket {
  url: string;
  session: string;
}

export type PreviewState =
  | { kind: "loading"; title: string }
  | { kind: "ready"; title: string; ticket: PreviewTicket }
  | { kind: "failed"; title: string; message: string };

export interface PublicStudioConfig {
  assetsRepository: string | null;
}

const messages = new Map<unknown, string>([
  ["missingConfig", "未配置 GitHub 资产仓库"],
  ["missingCredential", "未配置 GitHub 凭据"],
  ["credentialUnavailable", "无法读取系统凭据"],
  ["accessDenied", "无权读取素材"],
  ["missingVersion", "素材版本缺失"],
  ["invalidAsset", "素材校验失败"],
]);

const coverCache = new Map<string, string | null>();
const coverInFlight = new Map<string, Promise<string | null>>();
const LOCAL_NAMES_KEY = "pds.customNames.v1";

export async function loadPreview(id: string, title: string): Promise<PreviewState> {
  try {
    const ticket = await invoke<PreviewTicket>("open_preview", { id });
    return { kind: "ready", title, ticket };
  } catch (error: unknown) {
    return { kind: "failed", title, message: messages.get(error) ?? "无法加载预览" };
  }
}

export function releasePreview(session: string) {
  return invoke("close_preview", { session }).catch(() => undefined);
}

export function loadCover(id: string, cacheKey: string): Promise<string | null> {
  if (!isTauri()) return Promise.resolve(null);
  if (coverCache.has(cacheKey)) {
    return Promise.resolve(coverCache.get(cacheKey) ?? null);
  }
  const pending = coverInFlight.get(cacheKey);
  if (pending) return pending;

  const request = invoke<string>("load_cover", { id })
    .then((dataUrl) => {
      coverCache.set(cacheKey, dataUrl);
      return dataUrl;
    })
    .catch(() => {
      coverCache.set(cacheKey, null);
      return null;
    })
    .finally(() => {
      coverInFlight.delete(cacheKey);
    });

  coverInFlight.set(cacheKey, request);
  return request;
}

export async function loadStudioConfig(): Promise<PublicStudioConfig> {
  if (!isTauri()) return { assetsRepository: null };
  try {
    return await invoke<PublicStudioConfig>("load_studio_config");
  } catch {
    return { assetsRepository: null };
  }
}

export async function loadCustomNames(): Promise<Record<string, string>> {
  if (isTauri()) {
    try {
      return await invoke<Record<string, string>>("load_custom_names");
    } catch {
      return {};
    }
  }
  try {
    const raw = window.localStorage.getItem(LOCAL_NAMES_KEY);
    return raw ? (JSON.parse(raw) as Record<string, string>) : {};
  } catch {
    return {};
  }
}

export async function saveCustomName(
  id: string,
  name: string,
): Promise<Record<string, string>> {
  if (isTauri()) {
    return invoke<Record<string, string>>("save_custom_name", { id, name });
  }
  const current = await loadCustomNames();
  const next = { ...current };
  const cleaned = name.trim();
  if (!cleaned) delete next[id];
  else next[id] = cleaned;
  try {
    window.localStorage.setItem(LOCAL_NAMES_KEY, JSON.stringify(next));
  } catch {
    // ignore storage errors in browser mode
  }
  return next;
}
