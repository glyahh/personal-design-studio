import { useEffect, useMemo, useRef, useState } from "react";
import { invoke } from "@tauri-apps/api/core";
import { listen } from "@tauri-apps/api/event";
import {
  Archive,
  ArrowUp,
  Camera,
  CodeXml,
  Copy,
  History,
  Link2,
  Paperclip,
  Settings2,
  Square,
  X,
} from "lucide-react";
import { copyText } from "@/components/studio/PreviewWorkbench";
import { type CatalogItem, type SaveItem, message, readSetting, setting } from "./catalog";
import { type AssetVariant, readAssetDetails } from "./preview";
import { componentCode, freshItem, packHtml, type Files } from "./packages";
import { Sheet } from "./LibraryTools";
import { captureFrame, type Reference, referenceFromFile, referenceFromUrl } from "./reference";

export interface AgentInput {
  item: CatalogItem;
  variant?: AssetVariant;
}
type Provider = "codex" | "local" | "cloud";
const providers: Record<Provider, string> = {
  codex: "Codex CLI",
  local: "本机 Ollama",
  cloud: "OpenAI API",
};
const defaults = { provider: "codex" as Provider, codex: "", local: "", cloud: "", port: 11434 };
type Config = typeof defaults;
type Version = { html: string; brief: string; id: string };
type Ticket = { url: string; session: string };
type Draft = {
  name: string;
  versions: Version[];
  reference?: Reference;
  original?: string;
  mode: "new" | "tweak";
  brief: string;
};
type Panel =
  | "reset"
  | "options"
  | "url"
  | "source"
  | "publish"
  | "consent"
  | "versions"
  | "examples"
  | "input"
  | "choose";
const blank = (): Draft => ({ name: "", mode: "new", versions: [], brief: "" });
const sample =
  '<!doctype html><html lang="zh-CN"><head><meta charset="utf-8"><style>body{margin:0;height:100vh;display:grid;place-items:center;background:#f7f6f2}button{background:#b35345;border:0;border-radius:10px;padding:16px 34px;color:white;font:600 16px system-ui;cursor:pointer;transition:transform .22s}button:hover{transform:translateY(-4px)}</style></head><body><button>收藏</button></body></html>';
function unwrapDraft(text: string | null): Draft {
  if (!text) return blank();
  const obj = JSON.parse(text);
  if (
    !Array.isArray(obj?.versions) ||
    !obj.versions.every((v: Version) => typeof v.html === "string" && typeof v.id === "string")
  )
    throw new Error("草稿读取失败");
  return obj;
}

type Tone = [hue: number, saturation: number, brightness: number];
const neutralTone: Tone = [0, 100, 100];
const toneFields = [
  { label: "色相", min: -180, unit: "°" },
  { label: "饱和度", min: 20, unit: "%" },
  { label: "亮度", min: 20, unit: "%" },
];
const toneStyle =
  /<style\s+data-studio-adjust(?:=""|='')?\s*>\s*body\s*\{\s*filter\s*:\s*hue-rotate\((-?\d+)deg\)\s+saturate\((\d+)%\)\s+brightness\((\d+)%\)\s*;?\s*\}\s*<\/style>/gi;

function splitTone(html: string) {
  let applied = neutralTone;
  const source = html.replace(toneStyle, (style, hue, saturation, brightness) => {
    const values: Tone = [Number(hue), Number(saturation), Number(brightness)];
    if (values.some((value, i) => value < toneFields[i].min || value > 180)) return style;
    applied = values;
    return "";
  });
  return { source, applied };
}

function adjust(source: string, [hue, saturation, brightness]: Tone) {
  const style = `<style data-studio-adjust>body{filter:hue-rotate(${hue}deg) saturate(${saturation}%) brightness(${brightness}%)}</style>`;
  return /<\/head>/i.test(source)
    ? source.replace(/<\/head>/i, (end) => style + end)
    : source + style;
}

function ToneControls({
  html,
  disabled,
  onApply,
}: {
  html: string;
  disabled: boolean;
  onApply: (source: string, tone: Tone) => void;
}) {
  const { source, applied } = useMemo(() => splitTone(html), [html]);
  const [tone, setTone] = useState(applied);
  function apply() {
    if (tone.every((value, i) => value === neutralTone[i])) {
      if (source !== html) onApply(source, tone);
    } else if (tone.some((value, i) => value !== applied[i])) {
      onApply(adjust(source, tone), tone);
    }
  }
  return (
    <div className="sliders">
      {toneFields.map(({ label, min, unit }, i) => (
        <label key={label}>
          {label}
          <input
            type="range"
            min={min}
            max={180}
            value={tone[i]}
            onChange={(e) => {
              const next: Tone = [...tone];
              next[i] = e.target.valueAsNumber;
              setTone(next);
            }}
          />
          <output>
            {tone[i]}
            {unit}
          </output>
        </label>
      ))}
      <button className="studio-btn-outline" disabled={disabled} onClick={apply}>
        应用微调
      </button>
    </div>
  );
}

let pendingPreview = Promise.resolve();
let pendingSave = Promise.resolve();
function useDraftPreview(current: Version | undefined) {
  const [preview, setPreview] = useState<
    { id: string; ticket: Ticket; files: Files } | { id: string; error: string }
  >();
  useEffect(() => {
    if (!current) return;
    let disposed = false;
    let active: Ticket | undefined;
    const release = (ticket: Ticket) =>
      invoke("close_preview", { session: ticket.session }).catch(() => undefined);
    pendingPreview = pendingPreview.then(async () => {
      if (disposed) return;
      try {
        const files = await packHtml(current.html);
        if (disposed) return;
        const ticket = await invoke<Ticket>("preview_draft", { files });
        if (disposed) {
          await release(ticket);
          return;
        }
        active = ticket;
        setPreview({ id: current.id, ticket, files });
      } catch (e) {
        if (!disposed) setPreview({ id: current.id, error: message(e) });
      }
    });
    return () => {
      disposed = true;
      if (active) void release(active);
    };
  }, [current]);
  return preview?.id === current?.id ? preview : undefined;
}

export function AgentPage({
  items,
  input,
  save,
  added,
}: {
  items: CatalogItem[];
  input?: AgentInput;
  save: SaveItem;
  added: (id: string) => void;
}) {
  const [draft, setDraft] = useState<Draft>(blank);
  const [config, setConfig] = useState<Config>(defaults);
  const [settings, editSettings] = useState<Config>(defaults);
  const [secret, setSecret] = useState("");
  const [examples, setExamples] = useState<string[]>([]);
  const [loaded, setLoaded] = useState(false);
  const [changed, setChanged] = useState(false);
  const [remember, setRemember] = useState(false);
  const [includeFrame, setIncludeFrame] = useState(false);
  const [panel, setPanel] = useState<Panel>();
  const [index, setIndex] = useState(0);
  const [point, setPoint] = useState(0);
  const [captured, setCaptured] = useState<{ id: string; image: string }>();
  const [error, setError] = useState("");
  const [status, setStatus] = useState("");
  const [review, setReview] = useState("");
  const [ready, setReady] = useState("");
  const [busy, setBusy] = useState(false);
  const [saving, setSaving] = useState(false);
  const [working, setWorking] = useState(false);
  const [showRef, setShowRef] = useState(true);
  const [html, setHtml] = useState("");
  const [selected, setSelected] = useState<CatalogItem>();
  const [variants, setVariants] = useState<AssetVariant[]>([]);
  const file = useRef<HTMLInputElement>(null);
  const stage = useRef<HTMLDivElement>(null);
  const job = useRef("");
  const selection = useRef(0);
  const active = draft.versions[index];
  const preview = useDraftPreview(active);
  const reference = draft.reference;
  const image = reference?.frames[point];
  const extraFrame =
    includeFrame && captured && captured.id === active?.id ? captured.image : undefined;
  const modelFrames = [...(reference?.frames ?? []), ...(extraFrame ? [extraFrame] : [])];
  const report = (e: unknown) => setError(message(e));
  function patch(change: Partial<Draft>) {
    setChanged(true);
    setDraft((d) => ({ ...d, ...change }));
  }
  function reset(next: Draft, dirty = true) {
    setChanged(dirty);
    setError("");
    setStatus("");
    setIndex(Math.max(0, next.versions.length - 1));
    setDraft(next);
    setPoint(0);
    setRemember(false);
    setCaptured(undefined);
    setReview("");
    setPanel(undefined);
  }
  function append(source: string, brief: string, nextBrief = "") {
    const version = { html: source, brief, id: crypto.randomUUID() };
    const history = [...draft.versions, version].slice(-10);
    setIndex(history.length - 1);
    patch({ versions: history, brief: nextBrief });
    setError("");
    setStatus("");
    setReview("");
    setPanel(undefined);
  }
  async function choose(item: CatalogItem, variant?: AssetVariant) {
    const current = ++selection.current;
    setWorking(true);
    setError("");
    try {
      if (!item.versionKey) {
        reset({
          ...blank(),
          name: item.name,
          reference: {
            label: item.name,
            url: item.originalUrl || undefined,
            frames: item.cover ? [item.cover] : [],
            times: [0],
          },
        });
        return;
      }
      if (!variant) {
        const choices = await readAssetDetails({ id: item.id, versionKey: item.versionKey });
        if (selection.current !== current) return;
        if (choices.length) {
          setSelected(item);
          setVariants(choices);
          setPanel("choose");
          return;
        }
      }
      const code = await componentCode(item, variant?.id);
      if (selection.current !== current) return;
      reset({
        ...blank(),
        mode: "tweak",
        name: item.name + (variant ? " · " + variant.label : "") + " · 微调",
        original: code,
        versions: [{ id: crypto.randomUUID(), brief: "原件", html: code }],
        reference: {
          label: item.name + (variant ? " · " + variant.label : ""),
          frames: [],
          times: [],
          url: item.originalUrl || undefined,
        },
      });
    } catch (e) {
      report(e);
    } finally {
      if (current === selection.current) setWorking(false);
    }
  }
  useEffect(() => {
    let alive = true;
    void pendingSave
      .then(() =>
        Promise.all([readSetting("agent"), readSetting("draft"), readSetting("examples")]),
      )
      .then(([prefs, text, saved]) => {
        if (!alive) return;
        if (prefs) setConfig({ ...defaults, ...JSON.parse(prefs) });
        if (saved) setExamples(JSON.parse(saved));
        const restored = unwrapDraft(text);
        reset(restored, false);
        if (input) void choose(input.item, input.variant);
      })
      .catch(report)
      .finally(() => {
        if (alive) setLoaded(true);
      });
    return () => {
      alive = false;
      selection.current++;
      if (job.current) void invoke("cancel_generation", { id: job.current });
    };
  }, []);
  useEffect(() => {
    if (!loaded || working || !changed) return;
    const content = JSON.stringify(draft);
    if (content.length > 8 * 1024 * 1024) {
      setError("草稿过大，已保留上一次保存的版本。请缩短参考片段");
      return;
    }
    pendingSave = pendingSave
      .then(() => setting("draft", content))
      .catch(() => setError("草稿保存失败，请缩小参考或精简历史"));
  }, [draft, loaded, working, changed]);
  useEffect(() => {
    let active = true;
    const subscription = listen<{ id: string; stage: string }>(
      "studio-generation",
      ({ payload }) => {
        if (active && payload.id === job.current)
          setStatus(payload.stage === "turn.completed" ? "正在打包…" : "Codex 正在制作…");
      },
    );
    return () => {
      active = false;
      void subscription.then((fn) => fn()).catch(() => undefined);
    };
  }, []);
  useEffect(() => {
    if (
      !active ||
      ready !== active.id ||
      active.html !== draft.original ||
      !reference ||
      reference.frames.length
    )
      return;
    const frame = stage.current?.querySelector("iframe");
    if (!frame) return;
    let canceled = false;
    const delay = setTimeout(() => {
      void captureFrame(frame)
        .then((result) => {
          if (!canceled) patch({ reference: { ...reference, frames: [result], times: [0] } });
        })
        .catch(() => {
          if (!canceled) setStatus("原件画面未捕获，可手动取帧");
        });
    }, 260);
    return () => {
      canceled = true;
      clearTimeout(delay);
    };
  }, [ready, active, draft.original, reference]);
  async function attach(load: Promise<Reference>) {
    const token = ++selection.current;
    setWorking(true);
    setError("");
    try {
      const ref = await load;
      if (selection.current === token) {
        setPoint(0);
        setReview("");
        setShowRef(true);
        setPanel(undefined);
        patch({ reference: ref, name: draft.name || ref.label });
      }
    } catch (e) {
      report(e);
    } finally {
      if (token === selection.current) setWorking(false);
    }
  }
  async function capture() {
    const frame = stage.current?.querySelector("iframe");
    if (!frame || !active) return;
    try {
      const result = await captureFrame(frame);
      setCaptured({ id: active.id, image: result });
      setIncludeFrame(false);
      setStatus("已保存当前帧");
    } catch (e) {
      report(e);
    }
  }
  async function generate() {
    if (job.current || working) return;
    setPanel(undefined);
    setBusy(true);
    setError("");
    setStatus("正在制作…");
    const id = crypto.randomUUID();
    job.current = id;
    try {
      const request = {
        id,
        model: config[config.provider],
        provider: config.provider,
        port: config.port,
        consent: config.provider !== "local",
        brief:
          draft.brief +
          (extraFrame ? "\n最后一帧是当前草稿实拍，请定位与原参考的差异。" : "") +
          (reference?.frames.length
            ? "\n参考帧时间（毫秒）" +
              reference.times.join(",") +
              "，当前选中 " +
              reference.times[point]
            : ""),
        source: [active?.html, reference?.source].filter(Boolean).join("\n"),
        images: modelFrames,
        examples: examples.join("\n"),
      };
      const output = await invoke<string>("generate_component", { request });
      if (job.current === id) append(output, draft.brief);
    } catch (e) {
      if (job.current === id) {
        report(e);
        setStatus("");
      }
    } finally {
      if (job.current === id) {
        job.current = "";
        setBusy(false);
      }
    }
  }
  function submit() {
    if (!draft.brief.trim()) {
      setError("写下你想要的效果");
      return;
    }
    if (config.provider === "local") void generate();
    else setPanel("consent");
  }
  async function publish(name: string, checked: boolean) {
    if (saving || !active || !preview || !("files" in preview) || ready !== active.id) return;
    setSaving(true);
    try {
      const item = freshItem(name, "组件", reference?.url ?? null);
      item.id = active.id;
      item.status = checked ? "已验证" : "待核验";
      item.cover = captured?.id === active.id ? captured.image : null;
      item.review = {
        note: review,
        reference: reference?.label || "",
        at: reference?.times[point] ?? 0,
        checked,
      };
      await pendingSave;
      await save(item, preview.files);
      if (remember && active.brief) {
        const next = [active.brief, ...examples.filter((x) => x !== active.brief)].slice(0, 8);
        await setting("examples", JSON.stringify(next)).catch(() =>
          setStatus("组件已保存，偏好保存失败"),
        );
      }
      setChanged(false);
      await setting("draft", "").catch(() => setStatus("组件已保存，草稿清理失败"));
      added(item.id);
    } catch (e) {
      report(e);
    } finally {
      setSaving(false);
    }
  }
  const controlsDisabled = working || busy || !loaded || saving;
  const canSave = active && preview && "files" in preview && ready === active.id;
  return (
    <main className="studio-agent">
      <header>
        <h1>Agent</h1>
        <div className="library-tabs">
          <button
            disabled={controlsDisabled}
            aria-pressed={draft.mode === "new"}
            onClick={() => {
              if (draft.mode !== "new" || active) setPanel("reset");
            }}
          >
            添加组件
          </button>
          <button
            disabled={controlsDisabled}
            aria-pressed={draft.mode === "tweak"}
            onClick={() => {
              setSelected(undefined);
              setPanel("choose");
            }}
          >
            微调组件
          </button>
        </div>
      </header>
      <div className="agent-columns">
        <section
          className="agent-input"
          onDragOver={(e) => e.preventDefault()}
          onDrop={(e) => {
            e.preventDefault();
            const first = e.dataTransfer.files[0];
            if (first && !controlsDisabled) void attach(referenceFromFile(first));
          }}
        >
          {reference && (
            <div className="tool-row">
              <span>{reference.label}</span>
              <button
                aria-label="移除参考"
                onClick={() => {
                  patch({ reference: undefined });
                  setReview("");
                }}
              >
                <X />
              </button>
            </div>
          )}
          <form
            className="composer"
            onSubmit={(e) => {
              e.preventDefault();
              submit();
            }}
          >
            <textarea
              rows={5}
              aria-label="制作要求"
              disabled={controlsDisabled}
              value={draft.brief}
              onChange={(e) => patch({ brief: e.target.value })}
              onPaste={(e) => {
                const first = e.clipboardData.files[0];
                if (first) {
                  e.preventDefault();
                  void attach(referenceFromFile(first));
                }
              }}
              placeholder={draft.mode === "new" ? "制作要求" : "调整要求"}
            />
            <div className="tool-row">
              <input
                type="file"
                ref={file}
                hidden
                accept="image/*,video/*,.html,.js,.tsx,.css,.txt"
                onChange={(e) => {
                  const first = e.target.files?.[0];
                  e.target.value = "";
                  if (first) void attach(referenceFromFile(first));
                }}
              />
              <button
                disabled={controlsDisabled}
                type="button"
                aria-label="添加参考文件"
                title="添加参考文件"
                onClick={() => file.current?.click()}
              >
                <Paperclip />
              </button>
              <button
                disabled={controlsDisabled}
                type="button"
                aria-label="参考链接"
                title="参考链接"
                onClick={() => setPanel("url")}
              >
                <Link2 />
              </button>
              <button
                disabled={controlsDisabled}
                type="button"
                onClick={() => {
                  editSettings(config);
                  setSecret("");
                  setPanel("options");
                }}
                title="模型设置"
              >
                <Settings2 />
                {providers[config.provider]}
              </button>
              {busy ? (
                <button
                  type="button"
                  aria-label="停止生成"
                  onClick={() =>
                    void invoke("cancel_generation", { id: job.current }).catch(report)
                  }
                >
                  <Square />
                </button>
              ) : (
                <button
                  type="submit"
                  className="studio-btn-primary"
                  aria-label="生成草稿"
                  title="生成草稿"
                  disabled={controlsDisabled}
                >
                  <ArrowUp />
                </button>
              )}
            </div>
          </form>
          <div className="tool-row">
            <button
              disabled={controlsDisabled}
              onClick={() => {
                setHtml(active?.html || reference?.source || "");
                setPanel("input");
              }}
            >
              编辑 HTML
            </button>
            <button disabled={controlsDisabled} onClick={() => setPanel("examples")}>
              制作偏好
            </button>
          </div>
          {active && (
            <ToneControls
              key={active.id}
              html={active.html}
              disabled={controlsDisabled}
              onApply={(source, tone) =>
                append(source, "色相、饱和度与亮度 " + tone.join(" / "), draft.brief)
              }
            />
          )}
          {captured && captured.id === active?.id && (
            <label className="check-label">
              <input
                type="checkbox"
                checked={includeFrame}
                onChange={(e) => setIncludeFrame(e.target.checked)}
              />
              下轮附上当前草稿画面
            </label>
          )}
          <p className="library-muted" role="status">
            {working ? "正在读取参考…" : status}
          </p>
          {error && !panel && <p role="alert">{error}</p>}
        </section>
        <section className="agent-output">
          <div className="tool-row">
            <strong>{active ? "草稿 v" + (index + 1) : "草稿"}</strong>
            <button
              aria-label="版本"
              disabled={!active || controlsDisabled}
              title="版本"
              onClick={() => setPanel("versions")}
            >
              <History />
            </button>
            <button
              aria-label="当前帧作封面"
              title="当前帧作封面"
              disabled={!canSave}
              onClick={() => void capture()}
            >
              <Camera />
            </button>
            <button
              aria-label="查看代码"
              title="查看代码"
              disabled={!active}
              onClick={() => setPanel("source")}
            >
              <CodeXml />
            </button>
            <button
              aria-label="复制草稿"
              title="复制草稿"
              disabled={!active}
              onClick={() =>
                active &&
                void copyText(active.html)
                  .then(() => setStatus("已复制"))
                  .catch(report)
              }
            >
              <Copy />
            </button>
          </div>
          <div className="agent-stage" ref={stage}>
            {image && showRef && <img src={image} alt="参考帧" />}
            {preview && "ticket" in preview && active ? (
              <iframe
                key={preview.ticket.session}
                title="草稿预览"
                src={preview.ticket.url}
                sandbox="allow-scripts"
                referrerPolicy="no-referrer"
                onLoad={() => setReady(active.id)}
              />
            ) : preview && "error" in preview ? (
              <p role="alert">{preview.error}</p>
            ) : (
              <button
                disabled={controlsDisabled}
                aria-label="选择参考"
                onClick={() => file.current?.click()}
              >
                <Paperclip size={34} />
              </button>
            )}
          </div>
          {reference && reference.frames.length > 0 && (
            <div className="tool-row frame-points">
              <button aria-pressed={showRef} onClick={() => setShowRef(!showRef)}>
                对照
              </button>
              {reference.times.map((t, i) => (
                <button
                  key={i}
                  aria-pressed={point === i}
                  onClick={() => {
                    setPoint(i);
                    setShowRef(true);
                  }}
                >
                  {(t / 1000).toFixed(2)}s
                </button>
              ))}
            </div>
          )}
          <div className="tool-row">
            <span>{captured?.id === active?.id && captured ? "已选封面" : ""}</span>
            <button
              className="studio-btn-primary"
              disabled={!canSave || controlsDisabled}
              onClick={() => setPanel("publish")}
            >
              <Archive />
              确认入库
            </button>
          </div>
        </section>
      </div>
      {panel && (
        <Sheet
          title={
            {
              reset: "新建草稿",
              input: "编辑 HTML",
              url: "添加链接",
              source: "组件代码",
              options: "模型设置",
              versions: "草稿版本",
              choose: "选择组件",
              examples: "制作偏好",
              consent: "确认发送",
              publish: "确认入库",
            }[panel]
          }
          close={() => {
            if (!saving) {
              selection.current++;
              setWorking(false);
              setSecret("");
              setPanel(undefined);
            }
          }}
        >
          {panel === "reset" && (
            <div className="settings-body">
              <p>将替换当前草稿。已入库的组件会保留。</p>
              <button className="studio-btn-primary" onClick={() => reset(blank())}>
                新建草稿
              </button>
            </div>
          )}
          {panel === "options" && (
            <form
              onSubmit={async (e) => {
                e.preventDefault();
                try {
                  if (settings.provider === "cloud" && secret)
                    await invoke("save_model_key", { key: secret });
                  await setting("agent", JSON.stringify(settings));
                  setConfig(settings);
                  setSecret("");
                  setPanel(undefined);
                } catch (e) {
                  report(e);
                }
              }}
            >
              <div className="library-tabs">
                {(["codex", "local", "cloud"] as const).map((provider) => (
                  <button
                    type="button"
                    key={provider}
                    aria-pressed={provider === settings.provider}
                    onClick={() => editSettings({ ...settings, provider })}
                  >
                    {providers[provider]}
                  </button>
                ))}
              </div>
              <label>
                模型
                <input
                  value={settings[settings.provider]}
                  onChange={(e) =>
                    editSettings({ ...settings, [settings.provider]: e.target.value })
                  }
                  placeholder={settings.provider === "codex" ? "CLI 默认模型" : "模型名称"}
                  required={settings.provider !== "codex"}
                />
              </label>
              {settings.provider === "local" && (
                <label>
                  本机 Ollama 端口
                  <input
                    type="number"
                    min="1"
                    max="65535"
                    value={settings.port}
                    onChange={(e) => editSettings({ ...settings, port: Number(e.target.value) })}
                  />
                </label>
              )}
              {settings.provider === "cloud" && (
                <label>
                  API 密钥
                  <input
                    type="password"
                    autoComplete="off"
                    placeholder="沿用系统凭据"
                    value={secret}
                    onChange={(e) => setSecret(e.target.value)}
                  />
                </label>
              )}
              <button className="studio-btn-primary">保存设置</button>
            </form>
          )}
          {panel === "consent" && (
            <div className="settings-body">
              <strong>
                {providers[config.provider]} · {config[config.provider] || "默认模型"}
              </strong>
              <p>{draft.brief}</p>
              <p>
                发送 {modelFrames.length} 帧、
                {(active?.html.length ?? 0) + (reference?.source?.length ?? 0)} 个源码字符、
                {examples.length} 条偏好。将消耗所选服务的额度。
              </p>
              <button className="studio-btn-primary" onClick={() => void generate()}>
                同意发送并制作
              </button>
            </div>
          )}
          {panel === "url" && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                void attach(referenceFromUrl(String(new FormData(e.currentTarget).get("url"))));
              }}
            >
              <input
                type="url"
                name="url"
                defaultValue={reference?.url}
                required
                placeholder="https://…"
                aria-label="参考链接"
              />
              <button className="studio-btn-primary" disabled={working}>
                读取参考
              </button>
            </form>
          )}
          {panel === "input" && (
            <div className="settings-body">
              <textarea
                aria-label="HTML 源码"
                value={html}
                rows={12}
                onChange={(e) => setHtml(e.target.value)}
              />
              <div className="tool-row">
                <button className="studio-btn-outline" onClick={() => setHtml(sample)}>
                  载入示例
                </button>
                <button
                  className="studio-btn-primary"
                  disabled={!html.trim()}
                  onClick={() => append(html, "手动编辑")}
                >
                  预览草稿
                </button>
              </div>
            </div>
          )}
          {panel === "source" && <pre>{active?.html}</pre>}
          {panel === "versions" && (
            <div className="settings-body">
              {draft.versions.map((v, i) => (
                <button
                  key={v.id}
                  className="studio-btn-outline"
                  onClick={() => {
                    setIndex(i);
                    setReview("");
                    setPanel(undefined);
                  }}
                >
                  v{i + 1} · {v.brief.slice(0, 50)}
                </button>
              ))}
            </div>
          )}
          {panel === "choose" && (
            <div className="settings-body">
              {selected
                ? variants.map((v) => (
                    <button
                      className="studio-btn-outline"
                      key={v.id}
                      onClick={() => void choose(selected, v)}
                    >
                      {v.label}
                    </button>
                  ))
                : items
                    .filter((i) => i.revision)
                    .map((item) => (
                      <button
                        key={item.id}
                        className="studio-btn-outline"
                        onClick={() => void choose(item)}
                      >
                        {item.name}
                      </button>
                    ))}
              {!items.some((i) => i.revision) && <p>暂无可微调组件</p>}
            </div>
          )}
          {panel === "examples" && (
            <form
              onSubmit={async (e) => {
                e.preventDefault();
                const entries = String(new FormData(e.currentTarget).get("preferences"))
                  .split("\n")
                  .filter(Boolean)
                  .slice(0, 8);
                try {
                  await setting("examples", JSON.stringify(entries));
                  setExamples(entries);
                  setPanel(undefined);
                } catch (e) {
                  report(e);
                }
              }}
            >
              <textarea
                name="preferences"
                aria-label="制作偏好"
                rows={6}
                maxLength={6000}
                defaultValue={examples.join("\n")}
              />
              <button className="studio-btn-primary">保存偏好</button>
            </form>
          )}
          {panel === "publish" && (
            <form
              onSubmit={(e) => {
                e.preventDefault();
                const form = new FormData(e.currentTarget);
                void publish(String(form.get("name")).trim(), form.has("checked"));
              }}
            >
              <label>
                组件名称
                <input name="name" required maxLength={120} defaultValue={draft.name || "新组件"} />
              </label>
              <label>
                对照记录
                <textarea value={review} onChange={(e) => setReview(e.target.value)} />
              </label>
              <label className="check-label">
                <input type="checkbox" name="checked" /> 已确认与参考一致，并验证复制结果
              </label>
              <label className="check-label">
                <input
                  type="checkbox"
                  checked={remember}
                  onChange={(e) => setRemember(e.target.checked)}
                />{" "}
                将本轮意见记为制作偏好
              </label>
              <button disabled={saving} className="studio-btn-primary">
                另存到组件库
              </button>
            </form>
          )}
          {error && <p role="alert">{error}</p>}
        </Sheet>
      )}
    </main>
  );
}
