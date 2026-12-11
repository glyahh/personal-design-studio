import { reportFailure } from "@/components/studio/FailureNotice";
import { invoke } from "@tauri-apps/api/core";
import {
  Check,
  ChevronDown,
  CircleAlert,
  ChevronRight,
  Cloud,
  CloudAlert,
  CloudCheck,
  CloudOff,
  File,
  FolderCheck,
  Monitor,
  RefreshCw,
} from "lucide-react";
import { useEffect, useState } from "react";
import type { CatalogItem, useCatalog } from "../catalog";
import { loadCover } from "../preview";
import { services, type Provider, type SyncView } from "./state";
import github from "./github.svg";
import notion from "./notion.svg";
import onedrive from "./onedrive.svg";

const logos = { github, notion, onedrive };
export function Mark({ provider }: { provider: Provider }) {
  return (
    <span className="mark" aria-hidden="true">
      {provider === "folder" ? (
        <svg viewBox="0 0 38 32" fill="none">
          <path d="M2 6Q2 3 5 3H14L18 7H33Q36 7 36 10V25Q36 29 32 29H5Q2 29 2 26Z" fill="#C79642" />
          <rect x="4" y="9" width="30" height="13" rx="2" fill="#FFF2C8" />
          <path d="M1 14Q1 11 4 11H34Q37 11 37 14L36 26Q36 29 33 29H5Q2 29 2 26Z" fill="#EDC372" />
        </svg>
      ) : (
        <img src={logos[provider]} alt="" />
      )}
    </span>
  );
}

export function Thumbnail({ item }: { item?: CatalogItem }) {
  const [cover, setCover] = useState<string | null>(null);
  useEffect(() => {
    let active = true;
    setCover(null);
    if (item?.versionKey && !item.cover) {
      void loadCover(item.id, item.versionKey).then((url) => {
        if (active) setCover(url);
      });
    }
    return () => {
      active = false;
    };
  }, [item?.id, item?.versionKey, item?.cover]);
  const url = item?.cover || cover;
  return url ? (
    <img alt="" src={url} />
  ) : (
    <span className="placeholder">
      <File size={14} />
    </span>
  );
}

function lastVerified(date: string | null) {
  if (!date) return "";
  const time = new Date(date);
  if (!Number.isFinite(time.getTime())) return "";
  if (Date.now() - time.getTime() < 60_000) return "刚刚";
  return time.toLocaleString("zh-CN", {
    month: "numeric",
    day: "numeric",
    hour: "2-digit",
    minute: "2-digit",
  });
}

function summary(view: SyncView, count: number) {
  const { provider, phase, completed, total } = view;
  const folder = provider === "folder";
  switch (phase) {
    case "off":
      return {
        icon: provider ? CloudOff : Monitor,
        label: provider ? "同步已关闭" : "仅保存在本机",
        meta: count + " 项素材",
      };
    case "checking":
      return { icon: RefreshCw, label: "正在检查", meta: "" };
    case "running":
      return {
        icon: RefreshCw,
        label: folder ? "正在保存" : "正在同步",
        meta: completed + " / " + total,
      };
    case "offline":
      return { icon: CloudOff, label: "等待联网", meta: "" };
    case "attention":
      return { icon: CloudAlert, label: "需要处理", meta: "" };
    case "folder":
      return {
        icon: FolderCheck,
        label: completed + " 项已保存到文件夹",
        meta: lastVerified(view.lastSync),
      };
    case "current":
      return {
        icon: CloudCheck,
        label: completed + " 项素材已同步",
        meta: lastVerified(view.lastSync),
      };
  }
}

type Props = {
  store: ReturnType<typeof useCatalog>;
  pending: boolean;
  perform: (action: () => Promise<unknown>) => Promise<void>;
  choose: () => void;
  local: CatalogItem[];
};

export function Status({ store, pending, perform, choose, local }: Props) {
  const {
    sync: { view, read, accept },
    reload,
  } = store;
  const { provider, phase, enabled, completed, total } = view;
  const [open, setOpen] = useState(false);
  const busy = phase === "checking" || phase === "running";
  const done = phase === "current" || phase === "folder";
  const dotCount = 17;
  const progress = done ? 1 : phase === "running" && total ? completed / total : 0;
  const { icon: Icon, label, meta } = summary(view, local.length);
  const folder = provider === "folder";
  const destination = view.label.replace(/^(GitHub|OneDrive|Notion) · /, "");
  const entries = new Map(open ? local.map((item) => [item.id, item]) : []);
  const rows = enabled
    ? view.items
    : local.map(({ id, name }) => ({ id, name, state: "off" as const, message: "" }));
  const states = {
    off: provider ? "已暂停" : "仅本机",
    queued: "等待中",
    transferring: folder ? "保存中" : "同步中",
    verified: folder ? "已保存" : "已同步",
    blocked: "受限",
    conflict: "冲突",
  };
  async function resolve(id: string, choice: "both" | "local" | "remote") {
    await invoke("resolve_conflict", { id, choice, epoch: view.epoch, seq: view.seq });
    await Promise.all([reload(), read()]);
  }
  return (
    <>
      <div className="heading">
        <h2 id="sync-title">云端同步</h2>
        <button
          className="toggle"
          data-first
          role="switch"
          aria-label="云端同步"
          aria-checked={enabled}
          disabled={pending}
          onClick={() =>
            provider
              ? void perform(async () =>
                  accept(await invoke<SyncView>("set_sync_enabled", { enabled: !enabled })),
                )
              : choose()
          }
        >
          <span className="rail">
            <span className="knob" />
          </span>
        </button>
      </div>
      <div className="bridge" aria-hidden="true">
        <div className="endpoint">
          <Monitor />
        </div>
        <div
          className="track"
          key={done ? `${view.epoch}:${view.seq}` : "active"}
          data-wave={busy || done}
        >
          {Array.from({ length: dotCount }, (_, i) => (
            <i
              key={i}
              className={(i + 1) / dotCount <= progress ? "filled" : ""}
              style={{ animationDelay: `${i * 65}ms` }}
            />
          ))}
          {busy && (
            <em>
              <b />
              <b />
              <b />
              <b />
            </em>
          )}
        </div>
        <div className="endpoint cloud">
          {provider ? <Mark provider={provider} /> : <Cloud />}
          {done && (
            <span className="tick">
              <Check />
            </span>
          )}
        </div>
      </div>
      {provider && (
        <button className="target" aria-label="切换同步位置" disabled={pending} onClick={choose}>
          <span className="brandname">
            <Mark provider={provider} />
            {services[provider]}
          </span>
          <span className="route">
            <span title={view.label}>{destination}</span>
            <ChevronRight />
          </span>
        </button>
      )}
      <button
        className="summary"
        aria-controls="sync-details"
        aria-expanded={open}
        onClick={() => setOpen(!open)}
      >
        <span className="pair" aria-live="polite">
          <Icon className={busy ? "sync-spin" : undefined} />
          {label}
        </span>
        <span className="meta">{meta}</span>
        <span className="chev">
          <ChevronDown />
        </span>
      </button>
      <div className="fold" id="sync-details" inert={!open} aria-hidden={!open}>
        <div>
          {open && (
            <div className="list">
              {rows.map((row) => (
                <div key={row.id}>
                  <div className="asset">
                    <Thumbnail item={entries.get(row.id)} />
                    <span className="asset-name" title={row.name}>
                      {row.name}
                    </span>
                    <aside>
                      {row.state === "verified" && <Check />}
                      {states[row.state]}
                      {row.state === "blocked" && row.message && (
                        <button
                          className="ico"
                          aria-label={`查看${row.name}的错误`}
                          onClick={() => reportFailure("同步未完成", row.message)}
                        >
                          <CircleAlert />
                        </button>
                      )}
                    </aside>
                  </div>
                  {row.state === "conflict" && (
                    <div className="resolutions">
                      <button
                        className="quiet"
                        disabled={pending || busy}
                        onClick={() => void perform(() => resolve(row.id, "both"))}
                      >
                        保留两份
                      </button>
                      <button
                        className="quiet"
                        disabled={pending || busy}
                        onClick={() => void perform(() => resolve(row.id, "local"))}
                      >
                        保留本机版
                      </button>
                      <button
                        className="quiet"
                        disabled={pending || busy}
                        onClick={() => void perform(() => resolve(row.id, "remote"))}
                      >
                        使用云端版
                      </button>
                    </div>
                  )}
                </div>
              ))}
              <div className="tools">
                {view.error && !busy && (
                  <button className="ico" aria-label="查看同步错误" onClick={() => reportFailure("同步未完成", view.error)}>
                    <CircleAlert />
                  </button>
                )}
                <button
                  className="quiet"
                  disabled={pending || busy || !enabled}
                  onClick={() =>
                    void perform(async () => {
                      await invoke("sync_library");
                      await read();
                    })
                  }
                >
                  {phase === "offline" || phase === "attention" ? "重试" : "立即同步"}
                </button>
              </div>
            </div>
          )}
        </div>
      </div>
    </>
  );
}
