import {
  Check,
  Copy,
  Maximize2,
  Minimize2,
  Monitor,
  Pencil,
  Play,
  RotateCcw,
  Smartphone,
  Square,
  Star,
  Tablet,
  Undo2,
  X,
} from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useMemo, useRef, useState } from "react";
import { AssetCover } from "@/components/studio/AssetCover";
import { GlyphBackground } from "@/components/ui/backgrounds-glyph";
import type { CatalogItem } from "@/features/gallery/catalog";
import {
  assetErrorMessage,
  readVariantSnippet,
  type AssetVariant,
  type PreviewState,
} from "@/features/gallery/preview";
import { cn } from "@/lib/utils";

type ViewportMode = "desktop" | "tablet" | "mobile";
type DetailTab = "prompt" | "files" | "source";

interface PreviewWorkbenchProps {
  item: CatalogItem | null;
  displayName: string;
  hasCustomName: boolean;
  assetsRepository: string | null;
  itemIndex: number;
  canPreview: boolean;
  preview: PreviewState | null;
  variants: readonly AssetVariant[];
  selectedVariant?: AssetVariant;
  detailsError?: string;
  onSelectVariant: (variant: AssetVariant) => void;
  onRetryDetails: () => void;
  onOpenPreview: (item: CatalogItem) => void;
  onClosePreview: () => void;
  onRename: (original: CatalogItem, nextName: string) => void;
}

const SPRING_BOUNCY = {
  type: "spring" as const,
  stiffness: 500,
  damping: 24,
  mass: 0.7,
};

function formatDate(iso: string) {
  if (!iso) return "—";
  const date = new Date(iso);
  if (Number.isNaN(date.getTime())) return iso.slice(0, 10);
  const year = date.getFullYear();
  const month = String(date.getMonth() + 1).padStart(2, "0");
  const day = String(date.getDate()).padStart(2, "0");
  return `${year}-${month}-${day}`;
}

function shortLicense(raw: string) {
  const cleaned = raw.trim();
  if (!cleaned) return "—";
  const first = cleaned.split(/[。.,;\n]/)[0]?.trim() ?? cleaned;
  return first.length > 14 ? `${first.slice(0, 14)}…` : first;
}

export function buildAgentInstruction(
  item: CatalogItem,
  displayName: string,
  assetsRepository: string | null,
  variant?: AssetVariant,
) {
  const lines = [`素材：${displayName}`, `分类：${item.kind}`];
  if (item.technology.length > 0) {
    lines.push(`技术栈：${item.technology.join(", ")}`);
  }
  if (item.version) {
    if (assetsRepository) {
      lines.push(`仓库：${assetsRepository}`);
    }
    lines.push(`路径：${item.version.path}`);
    lines.push(`SHA：${item.version.commitSha}`);
    if (variant) {
      lines.push(`样式：${variant.label} (${variant.id})`);
      lines.push(`片段：${item.version.path}/src/variants/${variant.id}.html`);
    }
  }
  if (item.license) {
    lines.push(`授权：${shortLicense(item.license)}`);
  }
  if (item.originalUrl) {
    lines.push(`出处：${item.originalUrl}`);
  }
  if(item.notionUrl) lines.push(`Notion：${item.notionUrl}`);
  return lines.join("\n");
}

export async function copyText(text: string) {
  if (navigator.clipboard?.writeText) {
    const written = await navigator.clipboard.writeText(text).then(() => true, () => false);
    if (written) return;
  }
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "true");
  area.style.position = "fixed";
  area.style.opacity = "0";
  document.body.append(area);
  area.select();
  try {
    if (!document.execCommand("copy")) throw new Error("clipboard unavailable");
  } finally {
    area.remove();
  }
}

export function PreviewFrame({
  url,
  title,
  className,
  interactive = true,
}: { url: string; title: string; className?: string; interactive?: boolean }) {
  return (
    <iframe
      className={className}
      title={title}
      src={url}
      sandbox="allow-scripts"
      referrerPolicy="no-referrer"
      aria-hidden={interactive ? undefined : true}
      tabIndex={interactive ? undefined : -1}
    />
  );
}

export function PreviewWorkbench({
  item,
  displayName,
  hasCustomName,
  assetsRepository,
  itemIndex,
  canPreview,
  preview,
  variants,
  selectedVariant,
  detailsError,
  onSelectVariant,
  onRetryDetails,
  onOpenPreview,
  onClosePreview,
  onRename,
}: PreviewWorkbenchProps) {
  const [viewport, setViewport] = useState<ViewportMode>("desktop");
  const [replayKey, setReplayKey] = useState(0);
  const [fullscreen, setFullscreen] = useState(false);
  const [tab, setTab] = useState<DetailTab>("prompt");
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [copyError, setCopyError] = useState(false);
  const copyRequest = useRef(0);
  const copyTimer = useRef<number>(undefined);
  const [snippetAttempt, setSnippetAttempt] = useState(0);
  const [snippet, setSnippet] = useState<{
    identity: string;
    result: { text: string } | { error: string };
  } | null>(null);
  const [editingTitle, setEditingTitle] = useState<CatalogItem | null>(null);
  const [draftTitle, setDraftTitle] = useState("");
  const titleInputRef = useRef<HTMLInputElement>(null);

  const previewMatchesItem = Boolean(
    item && preview && preview.intent.asset.id === item.id &&
      preview.intent.asset.versionKey === item.versionKey,
  );
  const showingFullscreen = fullscreen && previewMatchesItem && preview?.kind === "ready";
  const itemId = item?.id;
  const versionKey = canPreview ? item?.versionKey : null;
  const variantId = selectedVariant?.id;
  const variantTimer = useRef<number>(undefined);
  const cancelVariantHover = () => window.clearTimeout(variantTimer.current);

  useEffect(() => {
    window.addEventListener("blur", cancelVariantHover);
    return () => {
      window.removeEventListener("blur", cancelVariantHover);
      cancelVariantHover();
    };
  }, [itemId, versionKey, variantId]);

  const snippetIdentity = itemId && versionKey && variantId
    ? JSON.stringify([itemId, versionKey, variantId]) : null;
  const currentSnippet = snippetIdentity && snippet?.identity === snippetIdentity
    ? snippet.result : null;

  useEffect(() => {
    if (!itemId || !versionKey || !variantId || !snippetIdentity) return;
    let active = true;
    void readVariantSnippet({ id: itemId, versionKey }, variantId).then(
      (text) => {
        if (active) setSnippet({ identity: snippetIdentity, result: { text } });
      },
      (error: unknown) => {
        if (active) {
          setSnippet({ identity: snippetIdentity, result: { error: assetErrorMessage(error) } });
        }
      },
    );
    return () => { active = false; };
  }, [itemId, versionKey, variantId, snippetIdentity, snippetAttempt]);

  useEffect(() => {
    setFullscreen(false);
    setViewport("desktop");
    setReplayKey(0);
    setEditingTitle(null);
  }, [item?.id]);

  useEffect(() => {
    setCopiedKey(null);
    setCopyError(false);
    return () => {
      copyRequest.current++;
      window.clearTimeout(copyTimer.current);
    };
  }, [itemId, versionKey, variantId]);

  useEffect(() => {
    if (!editingTitle) return;
    const input = titleInputRef.current;
    if (!input) return;
    input.focus();
    input.select();
  }, [editingTitle]);

  useEffect(() => {
    if (!fullscreen) return;
    const onKeyDown = (event: KeyboardEvent) => {
      if (event.key === "Escape") setFullscreen(false);
    };
    window.addEventListener("keydown", onKeyDown);
    return () => window.removeEventListener("keydown", onKeyDown);
  }, [fullscreen]);

  const instruction = useMemo(
    () => (item ? buildAgentInstruction(item, displayName, assetsRepository, selectedVariant) : ""),
    [item, displayName, assetsRepository, selectedVariant],
  );
  const instructionLines = useMemo(
    () => (instruction ? instruction.split("\n") : []),
    [instruction],
  );

  const handleCopy = (key: string, text: string) => {
    const request = ++copyRequest.current;
    window.clearTimeout(copyTimer.current);
    setCopiedKey(null);
    setCopyError(false);
    void copyText(text).then(() => {
      if (copyRequest.current !== request) return;
      setCopiedKey(key);
      copyTimer.current = window.setTimeout(() => setCopiedKey(null), 1800);
    }).catch(() => {
      if (copyRequest.current === request) setCopyError(true);
    });
  };

  const beginEditTitle = () => {
    if (!item) return;
    setDraftTitle(displayName);
    setEditingTitle(item);
  };

  const commitTitle = () => {
    if (!editingTitle) return;
    const trimmed = draftTitle.trim();
    if (trimmed === editingTitle.name) {
      onRename(editingTitle, "");
    } else if (trimmed !== displayName) {
      onRename(editingTitle, trimmed);
    }
    setEditingTitle(null);
  };

  if (!item) {
    return (
      <aside className="workbench workbench-empty" aria-label="预览">
        <GlyphBackground
          className="workbench-empty-canvas"
          glowColor="#54504a"
          shapeColor="#b85648"
          fontSize={10}
          rest={0.022}
          haze={0.16}
          hoverInk={0.38}
        />
      </aside>
    );
  }

  const viewportOptions: { id: ViewportMode; label: string; Icon: typeof Monitor }[] = [
    { id: "desktop", label: "桌面", Icon: Monitor },
    { id: "tablet", label: "平板", Icon: Tablet },
    { id: "mobile", label: "移动", Icon: Smartphone },
  ];

  const stageControls = previewMatchesItem && preview?.kind === "ready" && (
    <div className="stage-toolbar">
      <div className="stage-viewport-group" role="group" aria-label="视口">
        {viewportOptions.map(({ id, label, Icon }) => {
          const active = viewport === id;
          return (
            <motion.button
              key={id}
              type="button"
              className={cn("stage-icon-btn", active && "is-active")}
              whileTap={{ scale: 0.9 }}
              transition={SPRING_BOUNCY}
              onClick={() => setViewport(id)}
              aria-label={label}
              title={label}
            >
              {active && (
                <motion.span
                  layoutId={fullscreen ? "fs-viewport-thumb" : "viewport-thumb"}
                  className="stage-icon-thumb"
                  transition={SPRING_BOUNCY}
                />
              )}
              <Icon size={14} strokeWidth={1.7} aria-hidden="true" />
            </motion.button>
          );
        })}
      </div>
      <div className="stage-action-group">
        <motion.button
          type="button"
          className="stage-icon-btn"
          whileHover={{ scale: 1.08 }}
          whileTap={{ scale: 0.88, rotate: -35 }}
          transition={SPRING_BOUNCY}
          onClick={() => setReplayKey((n) => n + 1)}
          aria-label="重置"
          title="重置"
        >
          <RotateCcw size={14} strokeWidth={1.7} aria-hidden="true" />
        </motion.button>
        <motion.button
          type="button"
          className="stage-icon-btn"
          whileHover={{ scale: 1.08 }}
          whileTap={{ scale: 0.9 }}
          transition={SPRING_BOUNCY}
          onClick={() => setFullscreen((open) => !open)}
          aria-label={fullscreen ? "退出全屏" : "全屏"}
          title={fullscreen ? "退出全屏" : "全屏"}
        >
          {fullscreen ? (
            <Minimize2 size={14} strokeWidth={1.7} aria-hidden="true" />
          ) : (
            <Maximize2 size={14} strokeWidth={1.7} aria-hidden="true" />
          )}
        </motion.button>
        <motion.button
          type="button"
          className="stage-icon-btn"
          whileHover={{ scale: 1.08 }}
          whileTap={{ scale: 0.9 }}
          transition={SPRING_BOUNCY}
          onClick={() => {
            setFullscreen(false);
            onClosePreview();
          }}
          aria-label="停止预览"
          title="停止预览"
        >
          <X size={14} strokeWidth={1.7} aria-hidden="true" />
        </motion.button>
      </div>
    </div>
  );

  const renderFrame = () => {
    if (!previewMatchesItem || !preview) {
      return (
        <div
          className={cn("stage-idle", canPreview && "is-clickable")}
          onClick={canPreview ? () => onOpenPreview(item) : undefined}
        >
          <AssetCover
            item={item}
            displayName={displayName}
            index={itemIndex}
            large
            canLoad={canPreview}
          />
        </div>
      );
    }

    if (preview.kind === "loading") {
      return (
        <div className="stage-message">
          <span>正在加载…</span>
        </div>
      );
    }

    if (preview.kind === "failed") {
      return (
        <div className="stage-message is-error">
          <span>{preview.message}</span>
          <button
            type="button"
            className="studio-btn-ghost"
            onClick={() => onOpenPreview(item)}
          >
            重试
          </button>
        </div>
      );
    }

    return (
      <div className={cn("stage-iframe-shell", `viewport-${viewport}`)}>
        <PreviewFrame
          key={`${preview.ticket.session}-${replayKey}`}
          title={displayName}
          url={preview.ticket.url}
        />
      </div>
    );
  };

  const detailTabs: { id: DetailTab; label: string }[] = [
    { id: "prompt", label: "指令" },
    { id: "files", label: "文件" },
    { id: "source", label: "来源" },
  ];

  return (
    <>
      <aside className="workbench" aria-label="素材预览">
        <div className="workbench-stage-wrap">
          <div
            className={cn("workbench-stage", showingFullscreen && "fullscreen-overlay")}
            role={showingFullscreen ? "dialog" : undefined}
            aria-modal={showingFullscreen || undefined}
            aria-label={showingFullscreen ? `${displayName} 全屏` : undefined}
          >
            <div className={showingFullscreen ? "fullscreen-bar" : "workbench-stage-bar"}>
              {showingFullscreen && <span className="fullscreen-title">{displayName}</span>}
              {stageControls}
            </div>
            <div className={showingFullscreen ? "fullscreen-stage" : "workbench-frame-wrap"}>
              {renderFrame()}
            </div>
          </div>
        </div>

        <div className="workbench-body">
          {variants.length > 0 && (
            <section className="workbench-variants" aria-label="集合样式">
              <div className="workbench-variant-heading">
                <strong>集合样式</strong>
                <span>{variants.length} 款</span>
              </div>
              <div className="workbench-variant-options" role="group" aria-label="选择样式">
                {variants.map((variant) => (
                  <button
                    type="button"
                    className="workbench-variant-option"
                    key={variant.id}
                    aria-pressed={variant.id === variantId}
                    onPointerEnter={(event) => {
                      cancelVariantHover();
                      if (event.pointerType !== "mouse" || event.buttons || variant.id === variantId) return;
                      const button = event.currentTarget;
                      variantTimer.current = window.setTimeout(() => {
                        if (button.matches(":hover") && !window.matchMedia("(prefers-reduced-motion: reduce)").matches) {
                          onSelectVariant(variant);
                        }
                      }, 280);
                    }}
                    onPointerLeave={cancelVariantHover}
                    onPointerCancel={cancelVariantHover}
                    onClick={() => {
                      cancelVariantHover();
                      onSelectVariant(variant);
                    }}
                  >
                    {variant.label}
                  </button>
                ))}
              </div>
              {selectedVariant && (
                <div className="workbench-variant-copy">
                  {selectedVariant.description && <p>{selectedVariant.description}</p>}
                  {currentSnippet && "error" in currentSnippet ? (
                    <button type="button" className="studio-btn-ghost" onClick={() => {
                      setSnippet(null);
                      setSnippetAttempt((value) => value + 1);
                    }}>
                      {currentSnippet.error} · 重试
                    </button>
                  ) : (
                    <button
                      type="button"
                      className="studio-btn-outline"
                      disabled={!currentSnippet}
                      onClick={() => {
                        if (currentSnippet && snippetIdentity) {
                          handleCopy(snippetIdentity, currentSnippet.text);
                        }
                      }}
                    >
                      <Copy size={13} aria-hidden="true" />
                      {currentSnippet && copiedKey === snippetIdentity ? "已复制" : "复制此样式"}
                    </button>
                  )}
                </div>
              )}
            </section>
          )}
          {detailsError && (
            <button type="button" className="studio-btn-ghost" onClick={onRetryDetails}>
              {detailsError} · 重试
            </button>
          )}
          {copyError && <p className="workbench-copy-error" role="status">无法写入剪贴板</p>}
          <div className="workbench-head">
            <div className="workbench-title-row">
              {editingTitle ? (
                <div className="workbench-title-editor">
                  <input
                    ref={titleInputRef}
                    type="text"
                    value={draftTitle}
                    maxLength={120}
                    aria-label="编辑素材名称"
                    onChange={(event) => setDraftTitle(event.target.value)}
                    onBlur={commitTitle}
                    onKeyDown={(event) => {
                      if (event.key === "Enter") {
                        event.preventDefault();
                        commitTitle();
                      } else if (event.key === "Escape") {
                        event.preventDefault();
                        setEditingTitle(null);
                      }
                    }}
                  />
                  <button
                    type="button"
                    className="title-edit-action"
                    aria-label="保存名称"
                    onMouseDown={(event) => event.preventDefault()}
                    onClick={commitTitle}
                  >
                    <Check size={14} strokeWidth={2} aria-hidden="true" />
                  </button>
                  {hasCustomName && (
                    <button
                      type="button"
                      className="title-edit-action"
                      aria-label="恢复默认名称"
                      title="恢复原名"
                      onMouseDown={(event) => event.preventDefault()}
                      onClick={() => {
                        onRename(editingTitle, "");
                        setEditingTitle(null);
                      }}
                    >
                      <Undo2 size={13} strokeWidth={1.8} aria-hidden="true" />
                    </button>
                  )}
                </div>
              ) : (
                <>
                  <h2
                    className="workbench-title-text"
                    onDoubleClick={beginEditTitle}
                  >
                    {displayName}
                  </h2>
                  <div className="workbench-title-tools">
                    <motion.button
                      type="button"
                      className="workbench-edit-btn"
                      whileHover={{ scale: 1.1 }}
                      whileTap={{ scale: 0.9 }}
                      transition={SPRING_BOUNCY}
                      onClick={beginEditTitle}
                      aria-label="重命名素材"
                      title="重命名"
                    >
                      <Pencil size={13} strokeWidth={1.7} aria-hidden="true" />
                    </motion.button>
                    {item.favorite && (
                      <Star
                        size={15}
                        strokeWidth={1.7}
                        className="workbench-fav-icon"
                        aria-label="已收藏"
                      />
                    )}
                  </div>
                </>
              )}
            </div>

            <div className="workbench-head-actions">
              {canPreview &&
                (previewMatchesItem ? (
                  <motion.button
                    type="button"
                    className="studio-btn-outline"
                    whileHover={{ scale: 1.02 }}
                    whileTap={{ scale: 0.96 }}
                    transition={SPRING_BOUNCY}
                    onClick={onClosePreview}
                  >
                    <Square size={11} strokeWidth={1.9} aria-hidden="true" />
                    <span>停止</span>
                  </motion.button>
                ) : (
                  <motion.button
                    type="button"
                    className="studio-btn-outline"
                    whileHover={{ scale: 1.02 }}
                    whileTap={{ scale: 0.96 }}
                    transition={SPRING_BOUNCY}
                    onClick={() => onOpenPreview(item)}
                  >
                    <Play size={12} strokeWidth={1.9} aria-hidden="true" />
                    <span>预览</span>
                  </motion.button>
                ))}
              <motion.button
                type="button"
                className="studio-btn-primary"
                whileHover={{ scale: 1.015 }}
                whileTap={{ scale: 0.97 }}
                transition={SPRING_BOUNCY}
                onClick={() => handleCopy("main-prompt", instruction)}
              >
                <AnimatePresence mode="wait" initial={false}>
                  {copiedKey === "main-prompt" ? (
                    <motion.span
                      key="copied"
                      className="btn-inline-content"
                      initial={{ opacity: 0, scale: 0.85 }}
                      animate={{ opacity: 1, scale: 1 }}
                      exit={{ opacity: 0, scale: 0.85 }}
                      transition={SPRING_BOUNCY}
                    >
                      <Check size={14} strokeWidth={2} aria-hidden="true" />
                      <span>已复制</span>
                    </motion.span>
                  ) : (
                    <motion.span
                      key="copy"
                      className="btn-inline-content"
                      initial={{ opacity: 0, scale: 0.85 }}
                      animate={{ opacity: 1, scale: 1 }}
                      exit={{ opacity: 0, scale: 0.85 }}
                      transition={SPRING_BOUNCY}
                    >
                      <Copy size={13} strokeWidth={1.8} aria-hidden="true" />
                      <span>复制指令</span>
                    </motion.span>
                  )}
                </AnimatePresence>
              </motion.button>
            </div>
          </div>

          <dl className="workbench-specs">
            <div>
              <dt>类型</dt>
              <dd>{item.kind}</dd>
            </div>
            <div>
              <dt>状态</dt>
              <dd>{item.status}</dd>
            </div>
            <div>
              <dt>授权</dt>
              <dd title={item.license || undefined}>
                {shortLicense(item.license)}
              </dd>
            </div>
            <div>
              <dt>更新</dt>
              <dd>{formatDate(item.lastEdited)}</dd>
            </div>
          </dl>

          {item.tags.length > 0 && (
            <div className="workbench-chips">
              {item.tags.map((tag) => (
                <span key={`tag-${tag}`} className="studio-chip is-muted">
                  {tag}
                </span>
              ))}
            </div>
          )}

          <div className="workbench-tabs" role="tablist" aria-label="详情">
            {detailTabs.map((entry) => {
              const active = tab === entry.id;
              return (
                <button
                  key={entry.id}
                  type="button"
                  role="tab"
                  aria-selected={active}
                  className={cn("workbench-tab", active && "is-active")}
                  onClick={() => setTab(entry.id)}
                >
                  <span>{entry.label}</span>
                  {active && (
                    <motion.span
                      layoutId="workbench-tab-line"
                      className="workbench-tab-line"
                      transition={SPRING_BOUNCY}
                    />
                  )}
                </button>
              );
            })}
            <motion.button
              type="button"
              className="workbench-tab-copy"
              whileHover={{ scale: 1.08 }}
              whileTap={{ scale: 0.9 }}
              transition={SPRING_BOUNCY}
              onClick={() => handleCopy("tab-copy", instruction)}
              aria-label="复制指令"
              title="复制"
            >
              {copiedKey === "tab-copy" ? (
                <Check size={13} strokeWidth={2} aria-hidden="true" />
              ) : (
                <Copy size={13} strokeWidth={1.7} aria-hidden="true" />
              )}
            </motion.button>
          </div>

          <div className="workbench-tab-panel" role="tabpanel">
            {tab === "prompt" && (
              <div className="code-frame">
                <ol className="code-lines">
                  {instructionLines.map((line, idx) => (
                    <li key={idx}>
                      <span className="code-gutter" aria-hidden="true">
                        {idx + 1}
                      </span>
                      <code>{line}</code>
                    </li>
                  ))}
                </ol>
              </div>
            )}

            {tab === "files" && (
              <div className="detail-list">
                <div className="detail-row">
                  <span>路径</span>
                  <code>{item.version?.path ?? "—"}</code>
                </div>
                <div className="detail-row">
                  <span>SHA</span>
                  <code>
                    {item.version ? item.version.commitSha.slice(0, 12) : "—"}
                  </code>
                </div>
                <div className="detail-row">
                  <span>技术栈</span>
                  <span>
                    {item.technology.length > 0
                      ? item.technology.join(" · ")
                      : "—"}
                  </span>
                </div>
              </div>
            )}

            {tab === "source" && (
              <div className="detail-list">
                <div className="detail-row">
                  <span>授权</span>
                  <span>{shortLicense(item.license)}</span>
                </div>
                {item.rating !== null && (
                  <div className="detail-row">
                    <span>评分</span>
                    <span>{item.rating}</span>
                  </div>
                )}
                {item.review&&<div className="detail-row"><span>对照记录</span><span>{item.review.reference} {item.review.note|| (item.review.checked?"已确认":"待核验")}</span></div>}
                {item.notionUrl&&<div className="detail-row">
                  <span>Notion</span>
                  <button
                    type="button"
                    className="detail-copy-link"
                    onClick={() => handleCopy("notion-url", item.notionUrl)}
                  >
                    <span>
                      {copiedKey === "notion-url" ? "已复制" : "复制"}
                    </span>
                    {copiedKey === "notion-url" ? (
                      <Check size={12} strokeWidth={2} aria-hidden="true" />
                    ) : (
                      <Copy size={12} strokeWidth={1.7} aria-hidden="true" />
                    )}
                  </button>
                </div>}
                {item.originalUrl && (
                  <div className="detail-row">
                    <span>出处</span>
                    <button
                      type="button"
                      className="detail-copy-link"
                      onClick={() =>
                        handleCopy("original-url", item.originalUrl!)
                      }
                    >
                      <span>
                        {copiedKey === "original-url" ? "已复制" : "复制"}
                      </span>
                      {copiedKey === "original-url" ? (
                        <Check size={12} strokeWidth={2} aria-hidden="true" />
                      ) : (
                        <Copy size={12} strokeWidth={1.7} aria-hidden="true" />
                      )}
                    </button>
                  </div>
                )}
              </div>
            )}
          </div>
        </div>
      </aside>

    </>
  );
}
