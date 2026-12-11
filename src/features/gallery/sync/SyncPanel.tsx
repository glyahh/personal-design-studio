import { invoke, isTauri } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  ArrowLeft,
  ArrowRight,
  ArrowUpRight,
  Check,
  ChevronRight,
  FolderOpen,
  LockKeyhole,
  X,
} from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { message, type useCatalog } from "../catalog";
import { services, type Plan, type Provider, type SyncView } from "./state";
import { Mark, Status, Thumbnail } from "./Status";
import "./sync.css";

type Setup = {
  kind: "setup";
  provider: Exclude<Provider, "folder">;
  manual: boolean;
  location: string;
  clientId: string;
};
type Source = Setup | { kind: "choose" };
type Pane =
  | Source
  | { kind: "status" }
  | { kind: "notion" }
  | { kind: "access"; provider: Provider; source: Source }
  | { kind: "confirm"; plan: Plan; source: Source };

type DeviceLogin = { url: string; code: string };
const providers = ["onedrive", "notion", "github", "folder"] as const;
const setupTitle = { onedrive: "选择文件夹", notion: "选择页面", github: "选择私有仓库" };

export function SyncPanel({
  store,
  close,
}: {
  store: ReturnType<typeof useCatalog>;
  close: () => void;
}) {
  const {
    sync: { view, accept, read },
    library,
  } = store;
  const [pane, setPane] = useState<Pane>({ kind: "status" });
  const [error, setError] = useState("");
  const [pending, setPending] = useState(false);
  const [device, setDevice] = useState<DeviceLogin>();
  const dialog = useRef<HTMLDialogElement>(null);
  const connection = useRef<AbortController | null>(null);
  const previousHeight = useRef(0);
  const local = library?.items.filter((item) => !item.trashed) ?? [];

  useLayoutEffect(() => {
    const modal = dialog.current;
    modal?.showModal();
    return () => {
      connection.current?.abort();
      modal?.close();
    };
  }, []);
  useEffect(() => {
    void read().catch((e) => setError(message(e)));
  }, [read]);

  useLayoutEffect(() => {
    const modal = dialog.current;
    if (!modal) return;
    const height = modal.offsetHeight;
    if (previousHeight.current && !matchMedia("(prefers-reduced-motion: reduce)").matches)
      modal.animate([{ height: previousHeight.current + "px" }, { height: height + "px" }], {
        duration: 245,
        easing: "cubic-bezier(.22,1,.36,1)",
      });
    previousHeight.current = height;
    modal.scrollTop = 0;
    modal.querySelector<HTMLElement>("[data-first]")?.focus({ preventScroll: true });
  }, [pane]);

  function change(next: Pane) {
    connection.current?.abort();
    connection.current = null;
    setDevice(undefined);
    setError("");
    setPane(next);
  }
  function back() {
    if (pending && pane.kind !== "status") return;
    switch (pane.kind) {
      case "status":
        close();
        break;
      case "choose":
        change({ kind: "status" });
        break;
      case "notion":
        change({ kind: "choose" });
        break;
      case "setup":
        change({ kind: pane.provider === "notion" ? "notion" : "choose" });
        break;
      case "confirm":
      case "access":
        change(pane.source);
        break;
    }
  }
  async function perform(action: () => Promise<unknown>) {
    if (pending) return;
    setPending(true);
    setError("");
    try {
      await action();
    } catch (e) {
      setError(message(e));
    } finally {
      setPending(false);
    }
  }

  async function connect(source: Source, secret = "") {
    const provider = source.kind === "choose" ? "folder" : source.provider;
    if (!isTauri()) {
      setError("请在桌面应用中连接同步位置");
      return;
    }
    change({ kind: "access", provider, source });
    const controller = new AbortController();
    connection.current = controller;
    const { signal } = controller;
    signal.addEventListener(
      "abort",
      () => {
        void invoke("cancel_sync_connection").catch((e) => store.setNotice(message(e)));
      },
      { once: true },
    );
    let unlisten: (() => void) | undefined;
    try {
      if (provider === "github") {
        unlisten = await listen<DeviceLogin>("sync-auth", (event) => {
          if (!signal.aborted) setDevice(event.payload);
        });
        if (signal.aborted) return;
      }
      const plan = await invoke<Plan>("connect_sync", {
        input: {
          provider,
          secret,
          location: source.kind === "setup" ? source.location : "",
          clientId: source.kind === "setup" ? source.clientId : "",
        },
      });
      if (!signal.aborted) setPane({ kind: "confirm", source, plan });
    } catch (e) {
      if (signal.aborted) return;
      connection.current = null;
      change(source);
      setError(message(e));
    } finally {
      unlisten?.();
    }
  }

  function pick(provider: Provider, manual = false) {
    if (provider === "folder") {
      void connect({ kind: "choose" });
      return;
    }
    change({
      kind: "setup",
      provider,
      manual,
      clientId: "",
      location: provider === "github" ? (library?.repository ?? "") : "",
    });
  }
  function heading(title: string) {
    return (
      <div className="heading">
        <button
          className="ico back"
          aria-label="返回"
          data-first={pane.kind === "access" || undefined}
          disabled={pending}
          onClick={back}
        >
          <ArrowLeft />
        </button>
        <h2 id="sync-title">{title}</h2>
        <button className="ico close" aria-label="关闭" disabled={pending} onClick={close}>
          <X />
        </button>
      </div>
    );
  }
  function content() {
    switch (pane.kind) {
      case "status":
        return (
          <Status
            store={store}
            pending={pending}
            perform={perform}
            choose={() => change({ kind: "choose" })}
            local={local}
          />
        );
      case "choose":
        return (
          <>
            {heading(view.provider ? "切换同步位置" : "选择云服务")}
            <div className="providers">
              {providers.map((id, i) => (
                <button
                  key={id}
                  data-id={id}
                  data-first={!i || undefined}
                  aria-label={services[id]}
                  aria-current={view.provider === id}
                  className="provider"
                  onClick={() => (id === "notion" ? change({ kind: "notion" }) : pick(id))}
                >
                  <Mark provider={id} />
                  <span>{services[id]}</span>
                  <span className="go">
                    {view.provider === id ? (
                      <>
                        <Check />
                        当前
                      </>
                    ) : id === "folder" || id === "notion" ? (
                      <ChevronRight />
                    ) : (
                      <ArrowUpRight />
                    )}
                  </span>
                </button>
              ))}
            </div>
          </>
        );
      case "notion":
        return (
          <>
            {heading("连接 Notion")}
            <div className="choices">
              <button data-first className="choice" onClick={() => pick("notion")}>
                <LockKeyhole />
                使用本机集成
                <ChevronRight />
              </button>
              <button className="choice" onClick={() => pick("notion", true)}>
                <FolderOpen />
                手动配置
                <ChevronRight />
              </button>
            </div>
          </>
        );
      case "setup": {
        const { provider, manual } = pane;
        const notion = provider === "notion";
        const github = provider === "github";
        return (
          <>
            {heading(manual ? "手动配置" : setupTitle[provider])}
            <form
              className="setup"
              autoComplete="off"
              onSubmit={(event) => {
                event.preventDefault();
                const fields = new FormData(event.currentTarget);
                const value = (name: string) => String(fields.get(name) ?? "").trim();
                void connect(
                  { ...pane, location: value("location"), clientId: value("clientId") },
                  value("secret"),
                );
              }}
            >
              <div className="brandname">
                <Mark provider={provider} />
                {notion ? "Notion 内部集成" : services[provider]}
              </div>
              <label>
                {notion
                  ? "已共享的页面链接或 ID"
                  : github
                    ? "私有仓库"
                    : "应用目录内的子文件夹（可选）"}
                <input
                  name="location"
                  data-first
                  required={notion || github}
                  defaultValue={pane.location}
                  placeholder={
                    notion
                      ? "https://www.notion.so/…"
                      : github
                        ? "所有者/仓库名"
                        : "应用 / Personal Design Studio"
                  }
                  spellCheck={false}
                />
              </label>
              {!notion && (
                <label>
                  应用客户端 ID（已配置可留空）
                  <input name="clientId" defaultValue={pane.clientId} spellCheck={false} />
                </label>
              )}
              {(manual || github) && (
                <label>
                  {notion ? "内部集成密钥" : "个人访问令牌（可选）"}
                  <input
                    type="password"
                    name="secret"
                    autoComplete="new-password"
                    spellCheck={false}
                    required={manual}
                  />
                </label>
              )}
              <div className="actionrow">
                <button type="button" className="quiet" onClick={() => change({ kind: "status" })}>
                  取消
                </button>
                <button className="primary">
                  连接
                  <ArrowRight />
                </button>
              </div>
            </form>
          </>
        );
      }
      case "access":
        return (
          <>
            {heading("云端同步")}
            <div className="access">
              <div className="accessmark">
                <Mark provider={pane.provider} />
                <svg className="sync-spin" viewBox="0 0 60 60" aria-hidden="true">
                  <circle cx="30" cy="30" r="28" fill="none" stroke="#dfdbd2" strokeWidth="2" />
                  <circle
                    cx="30"
                    cy="30"
                    r="28"
                    fill="none"
                    stroke="var(--brick)"
                    strokeWidth="2"
                    strokeLinecap="round"
                    strokeDasharray="51 125"
                  />
                </svg>
              </div>
              <span role="status">
                {pane.provider === "folder"
                  ? "正在打开文件夹"
                  : "正在连接 " + services[pane.provider]}
                …
              </span>
              {device && (
                <div className="device">
                  {device.url} <code>{device.code}</code>
                </div>
              )}
            </div>
          </>
        );
      case "confirm": {
        const { plan, source } = pane;
        const switching =
          !!view.provider && (plan.provider !== view.provider || plan.label !== view.label);
        return (
          <>
            {heading(switching ? "确认切换" : "确认同步")}
            <button
              className="dest"
              disabled={pending}
              aria-label="更改同步位置"
              onClick={() => (plan.provider === "folder" ? void connect(source) : change(source))}
            >
              <Mark provider={plan.provider} />
              <span className="where">
                <strong>{services[plan.provider]}</strong>
                <small title={plan.label}>{plan.label}</small>
              </span>
              <span className="go">
                <ChevronRight />
              </span>
            </button>
            <div className="filecount">
              {!!local.length && (
                <div className="previewshots">
                  {local.slice(0, 2).map((item) => (
                    <Thumbnail key={item.id} item={item} />
                  ))}
                </div>
              )}
              <span>已入库素材</span>
              <b>{local.length} 项</b>
            </div>
            <div className="counts">
              <span>上传 {plan.upload}</span>
              <span>取回 {plan.download}</span>
              <span>相同 {plan.same}</span>
              <span>冲突 {plan.conflicts}</span>
              <span>受限 {plan.blocked}</span>
            </div>
            <div className="actionrow">
              <button
                className="quiet"
                disabled={pending}
                onClick={() => change({ kind: "status" })}
              >
                取消
              </button>
              <button
                className="primary"
                data-first
                disabled={pending}
                onClick={() =>
                  void perform(async () => {
                    const result = await invoke<SyncView>("confirm_sync", { planId: plan.id }).catch((e) => {
                      change(source);
                      throw e;
                    });
                    connection.current = null;
                    accept(result);
                    change({ kind: "status" });
                  })
                }
              >
                {pending ? "正在核对…" : switching ? "切换并同步" : "开始同步"}
                <ArrowRight />
              </button>
            </div>
          </>
        );
      }
    }
  }
  return (
    <dialog
      className="sync-panel"
      aria-labelledby="sync-title"
      ref={dialog}
      onCancel={(event) => {
        event.preventDefault();
        back();
      }}
      onClick={(event) => {
        if ((!pending || pane.kind === "status") && event.target === event.currentTarget) close();
      }}
    >
      <div className="pane" key={pane.kind}>
        {content()}
        {error && <p role="alert">{error}</p>}
      </div>
    </dialog>
  );
}
