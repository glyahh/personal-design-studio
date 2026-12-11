import { reportFailure } from "@/components/studio/FailureNotice";
import { invoke, isTauri } from "@tauri-apps/api/core";
import { useCallback, useEffect, useRef, useState } from "react";

interface PreviewTicket {
  url: string;
  session: string;
}

export interface AssetRef {
  id: string;
  versionKey: string;
}

export interface AssetVariant {
  id: string;
  label: string;
  description: string;
}

export interface PreviewIntent {
  asset: AssetRef;
  variantId: string | null;
  slot: "card" | "workbench" | "hover";
}

type OpenResult = { kind: "ready"; ticket: PreviewTicket } | { kind: "failed"; message: string };

export type PreviewState = ({ kind: "loading" } | OpenResult) & {
  intent: PreviewIntent;
};

const messages = new Map<unknown, string>([
  ["missingConfig", "未配置 GitHub 资产仓库"],
  ["missingCredential", "未配置 GitHub 凭据"],
  ["credentialUnavailable", "无法读取系统凭据"],
  ["accessDenied", "无权读取素材"],
  ["missingVersion", "素材版本缺失"],
  ["invalidAsset", "素材校验失败"],
  ["unknownVariant", "找不到此样式"],
]);

const coverCache = new Map<string, string>();
const coverInFlight = new Map<string, Promise<string | null>>();
const LOCAL_NAMES_KEY = "pds.customNames.v1";

export function assetErrorMessage(error: unknown) {
  return messages.get(error) ?? "无法加载素材";
}

async function loadPreview({ asset, slot, variantId }: PreviewIntent): Promise<OpenResult> {
  try {
    const ticket = await invoke<PreviewTicket>("open_preview", {
      ...asset,
      variantId,
      warmedOnly: slot === "hover",
    });
    return { kind: "ready", ticket };
  } catch (error: unknown) {
    return { kind: "failed", message: assetErrorMessage(error) };
  }
}

function releasePreview(session: string) {
  return invoke("close_preview", { session }).catch(() => undefined);
}

function sameAsset(left: AssetRef, right: AssetRef) {
  return left.id === right.id && left.versionKey === right.versionKey;
}

export function usePreviewPlayback() {
  const [preview, setPreview] = useState<PreviewState | null>(null);
  const wanted = useRef<PreviewIntent | null>(null);
  const active = useRef<
    | (Extract<OpenResult, { kind: "ready" }> & {
        intent: PreviewIntent;
      })
    | null
  >(null);
  const running = useRef(false);
  const reserved = useRef<PreviewIntent | null>(null);

  const reconcile = useCallback(async () => {
    if (running.current) return;
    running.current = true;
    try {
      for (;;) {
        const intent = wanted.current;
        const current = active.current;
        if (current && (!intent || !sameAsset(intent.asset, current.intent.asset))) {
          active.current = null;
          await releasePreview(current.ticket.session);
          continue;
        }
        if (!intent) return;
        const result =
          current && current.intent.variantId === intent.variantId
            ? { kind: "ready" as const, ticket: current.ticket }
            : await loadPreview(intent);
        if (result.kind === "ready") active.current = { ...result, intent };
        if (wanted.current !== intent) continue;
        if (result.kind === "failed" && current) {
          active.current = null;
          await releasePreview(current.ticket.session);
          if (wanted.current !== intent) continue;
        }
        if (reserved.current !== intent) {
          if (result.kind === "failed") reportFailure("预览失败", result.message);
          setPreview({ ...result, intent });
        }
        return;
      }
    } finally {
      running.current = false;
    }
  }, []);

  // Get a local ticket early, but mount the iframe only after the full dwell.
  const reserve = useCallback(
    (intent: PreviewIntent) => {
      if (intent.slot !== "hover" || wanted.current || running.current) return;
      reserved.current = intent;
      wanted.current = intent;
      void reconcile();
    },
    [reconcile],
  );

  const play = useCallback(
    (intent: PreviewIntent) => {
      if (intent.slot === "hover" && wanted.current && wanted.current.slot !== "hover") return;
      reserved.current = null;
      wanted.current = intent;
      const current = active.current;
      setPreview(
        !running.current &&
          current &&
          sameAsset(intent.asset, current.intent.asset) &&
          current.intent.variantId === intent.variantId
          ? { kind: "ready", ticket: current.ticket, intent }
          : { kind: "loading", intent },
      );
      void reconcile();
    },
    [reconcile],
  );

  const stopIfCurrent = useCallback(
    (intent: PreviewIntent | null) => {
      if (intent && wanted.current !== intent) return;
      reserved.current = null;
      wanted.current = null;
      setPreview(null);
      void reconcile();
    },
    [reconcile],
  );
  const stop = useCallback(() => stopIfCurrent(null), [stopIfCurrent]);

  useEffect(
    () => () => {
      wanted.current = null;
      void reconcile();
    },
    [reconcile],
  );

  return { preview, reserve, play, stop, stopIfCurrent };
}

export function preparePreview(asset: AssetRef) {
  return invoke<"ready" | "busy" | "unavailable">("prepare_preview", { ...asset }).catch(
    () => "unavailable" as const,
  );
}

export function readAssetDetails(asset: AssetRef) {
  return invoke<AssetVariant[]>("read_asset_details", { ...asset });
}

export function readVariantSnippet(asset: AssetRef, variantId: string) {
  return invoke<string>("read_variant_snippet", { ...asset, variantId });
}

export function loadCover(id: string, versionKey: string): Promise<string | null> {
  if (!isTauri()) return Promise.resolve(null);
  const cached = coverCache.get(versionKey);
  if (cached) return Promise.resolve(cached);
  const pending = coverInFlight.get(versionKey);
  if (pending) return pending;

  const request = invoke<string>("load_cover", { id, versionKey })
    .then((dataUrl) => {
      if (coverCache.size >= 64) coverCache.clear();
      coverCache.set(versionKey, dataUrl);
      return dataUrl;
    })
    .catch(() => null)
    .finally(() => {
      coverInFlight.delete(versionKey);
    });

  coverInFlight.set(versionKey, request);
  return request;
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

export async function saveCustomName(id: string, name: string): Promise<Record<string, string>> {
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
