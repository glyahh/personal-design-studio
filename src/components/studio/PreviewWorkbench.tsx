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
import type { PreviewState } from "@/features/gallery/preview";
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
  onOpenPreview: (item: CatalogItem) => void;
  onClosePreview: () => void;
  onRename: (id: string, nextName: string) => void;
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
  }
  if (item.license) {
    lines.push(`授权：${shortLicense(item.license)}`);
  }
  if (item.originalUrl) {
    lines.push(`出处：${item.originalUrl}`);
  }
  lines.push(`Notion：${item.notionUrl}`);
  return lines.join("\n");
}

export async function copyText(text: string) {
  if (navigator.clipboard?.writeText) {
    await navigator.clipboard.writeText(text);
    return;
  }
  const area = document.createElement("textarea");
  area.value = text;
  area.setAttribute("readonly", "true");
  area.style.position = "fixed";
  area.style.opacity = "0";
  document.body.append(area);
  area.select();
  document.execCommand("copy");
  area.remove();
}

export function PreviewWorkbench({
  item,
  displayName,
  hasCustomName,
  assetsRepository,
  itemIndex,
  canPreview,
  preview,
  onOpenPreview,
  onClosePreview,
  onRename,
}: PreviewWorkbenchProps) {
  const [viewport, setViewport] = useState<ViewportMode>("desktop");
  const [replayKey, setReplayKey] = useState(0);
  const [fullscreen, setFullscreen] = useState(false);
  const [tab, setTab] = useState<DetailTab>("prompt");
  const [copiedKey, setCopiedKey] = useState<string | null>(null);
  const [editingTitle, setEditingTitle] = useState(false);
  const [draftTitle, setDraftTitle] = useState("");
  const titleInputRef = useRef<HTMLInputElement>(null);

  const previewMatchesItem = Boolean(
    item && preview && preview.title === item.name,
  );

  useEffect(() => {
    setFullscreen(false);
    setViewport("desktop");
    setReplayKey(0);
    setEditingTitle(false);
  }, [item?.id]);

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
    () => (item ? buildAgentInstruction(item, displayName, assetsRepository) : ""),
    [item, displayName, assetsRepository],
  );
  const instructionLines = useMemo(
    () => (instruction ? instruction.split("\n") : []),
    [instruction],
  );

  const handleCopy = (key: string, text: string) => {
    void copyText(text).then(() => {
      setCopiedKey(key);
      window.setTimeout(() => {
        setCopiedKey((current) => (current === key ? null : current));
      }, 1800);
    });
  };

  const beginEditTitle = () => {
    if (!item) return;
    setDraftTitle(displayName);
    setEditingTitle(true);
  };

  const commitTitle = () => {
    if (!item) return;
    const trimmed = draftTitle.trim();
    if (trimmed === item.name) {
      onRename(item.id, "");
    } else if (trimmed !== displayName) {
      onRename(item.id, trimmed);
    }
    setEditingTitle(false);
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
        <iframe
          key={`${preview.ticket.session}-${replayKey}`}
          title={displayName}
          src={preview.ticket.url}
          sandbox="allow-scripts"
          referrerPolicy="no-referrer"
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
          <div className="workbench-stage">
            {stageControls}
            {renderFrame()}
          </div>
        </div>

        <div className="workbench-body">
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
                        setEditingTitle(false);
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
                        onRename(item.id, "");
                        setEditingTitle(false);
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
                <div className="detail-row">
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
                </div>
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

      <AnimatePresence>
        {fullscreen && previewMatchesItem && preview?.kind === "ready" && (
          <motion.div
            className="fullscreen-overlay"
            role="dialog"
            aria-modal="true"
            aria-label={`${displayName} 全屏`}
            initial={{ opacity: 0 }}
            animate={{ opacity: 1 }}
            exit={{ opacity: 0 }}
            transition={{ duration: 0.16 }}
          >
            <div className="fullscreen-bar">
              <span className="fullscreen-title">{displayName}</span>
              {stageControls}
            </div>
            <div className="fullscreen-stage">
              <div className={cn("stage-iframe-shell", `viewport-${viewport}`)}>
                <iframe
                  key={`fs-${preview.ticket.session}-${replayKey}`}
                  title={displayName}
                  src={preview.ticket.url}
                  sandbox="allow-scripts"
                  referrerPolicy="no-referrer"
                />
              </div>
            </div>
          </motion.div>
        )}
      </AnimatePresence>
    </>
  );
}
