import { isTauri } from "@tauri-apps/api/core";
import { getCurrentWindow } from "@tauri-apps/api/window";
import {
  ArrowLeft,
  Cloud,
  CloudCheck,
  CloudOff,
  FolderCheck,
  CloudAlert,
  House,
  PanelLeft,
  PanelRight,
  RefreshCw,
  WandSparkles,
} from "lucide-react";
import { motion } from "motion/react";
import { useEffect, useState } from "react";
import type { SyncView } from "@/features/gallery/sync/state";
import { cn } from "@/lib/utils";

interface WindowTitlebarProps {
  sidebarCollapsed: boolean;
  pinned: boolean;
  agent: boolean;
  onAgent: () => void;
  onSync: () => void;
  pending: boolean;
  syncOpen: boolean;
  syncPhase: SyncView["phase"];
  inspectorCollapsed: boolean;
  homeMode: boolean;
  canRefresh: boolean;
  refreshing: boolean;
  onToggleSidebar: () => void;
  onToggleInspector: () => void;
  onToggleHome: () => void;
  onRefresh: () => void;
}

const ICON_SPRING = {
  type: "spring" as const,
  stiffness: 520,
  damping: 22,
  mass: 0.65,
};

export function WindowTitlebar({
  sidebarCollapsed,
  pinned,
  agent,
  onAgent,
  onSync,
  pending,
  syncOpen,
  syncPhase,
  inspectorCollapsed,
  homeMode,
  canRefresh,
  refreshing,
  onToggleSidebar,
  onToggleInspector,
  onToggleHome,
  onRefresh,
}: WindowTitlebarProps) {
  const syncing = syncPhase === "checking" || syncPhase === "running";
  const SyncIcon = {
    off: Cloud,
    checking: RefreshCw,
    running: RefreshCw,
    current: CloudCheck,
    folder: FolderCheck,
    offline: CloudOff,
    attention: CloudAlert,
  }[syncPhase];
  const [maximized, setMaximized] = useState(false);
  const inLibrary = !homeMode && !agent;
  const sidebarPinned = inLibrary && pinned;
  const sidebarLabel = sidebarPinned ? "取消固定左侧导航" : "固定左侧导航";

  useEffect(() => {
    if (!isTauri()) return;
    const appWindow = getCurrentWindow();
    let active = true;

    const syncMaximized = () => {
      void appWindow
        .isMaximized()
        .then((value) => {
          if (active) setMaximized(value);
        })
        .catch(() => undefined);
    };

    syncMaximized();
    let unlisten: (() => void) | undefined;
    void appWindow
      .onResized(() => {
        syncMaximized();
      })
      .then((fn) => {
        if (active) unlisten = fn;
        else fn();
      })
      .catch(() => undefined);

    return () => {
      active = false;
      unlisten?.();
    };
  }, []);

  const minimizeWindow = () => {
    if (!isTauri()) return;
    void getCurrentWindow()
      .minimize()
      .catch(() => undefined);
  };

  const toggleMaximizeWindow = () => {
    if (!isTauri()) return;
    void getCurrentWindow()
      .toggleMaximize()
      .then(() => getCurrentWindow().isMaximized())
      .then(setMaximized)
      .catch(() => undefined);
  };

  const closeWindow = () => {
    if (!isTauri()) return;
    void getCurrentWindow()
      .close()
      .catch(() => undefined);
  };

  return (
    <header className="studio-titlebar" data-tauri-drag-region>
      <div className="studio-titlebar-left">
        <motion.button
          hidden={agent}
          type="button"
          className={cn("titlebar-tool-btn", sidebarPinned && "is-active")}
          whileHover={{ scale: 1.08 }}
          whileTap={{ scale: 0.9 }}
          transition={ICON_SPRING}
          onClick={onToggleSidebar}
          aria-controls="library-navigation"
          aria-pressed={sidebarPinned}
          aria-expanded={inLibrary && !sidebarCollapsed}
          aria-label={sidebarLabel}
          title={sidebarLabel}
        >
          <PanelLeft size={15} strokeWidth={1.65} aria-hidden="true" />
        </motion.button>
        <motion.button
          type="button"
          hidden={agent}
          className={cn("titlebar-tool-btn", homeMode && "is-active")}
          whileHover={{ scale: 1.08 }}
          whileTap={{ scale: 0.9 }}
          transition={ICON_SPRING}
          onClick={onToggleHome}
          aria-label={homeMode ? "进入画廊" : "欢迎页"}
          title={homeMode ? "进入画廊" : "欢迎页"}
        >
          <House size={15} strokeWidth={1.65} aria-hidden="true" />
        </motion.button>
      </div>

      <div
        className="studio-titlebar-drag"
        data-tauri-drag-region
        onDoubleClick={toggleMaximizeWindow}
      />

      <div className="studio-titlebar-right">
        <button
          className={cn(
            "titlebar-tool-btn",
            (syncOpen || pending || syncPhase === "attention") && "is-active",
          )}
          aria-expanded={syncOpen}
          aria-haspopup="dialog"
          aria-label="同步设置"
          title="同步设置"
          onClick={onSync}
        >
          <SyncIcon size={16} className={syncing ? "sync-spin" : undefined} />
        </button>
        <button className="studio-agent-link" onClick={onAgent}>
          {agent ? (
            <>
              <ArrowLeft size={15} />
              组件库
            </>
          ) : (
            <>
              <WandSparkles size={15} />
              Agent
            </>
          )}
        </button>
        {canRefresh && !agent && (
          <motion.button
            type="button"
            className="titlebar-tool-btn"
            whileHover={{ scale: 1.08 }}
            whileTap={{ scale: 0.9 }}
            transition={ICON_SPRING}
            onClick={onRefresh}
            disabled={refreshing}
            aria-label="刷新"
            title="刷新"
          >
            <RefreshCw
              size={14}
              strokeWidth={1.65}
              aria-hidden="true"
              className={cn(refreshing && "animate-spin")}
            />
          </motion.button>
        )}
        <motion.button
          type="button"
          className="titlebar-tool-btn"
          whileHover={{ scale: 1.08 }}
          whileTap={{ scale: 0.9 }}
          transition={ICON_SPRING}
          hidden={agent}
          onClick={onToggleInspector}
          aria-label={inspectorCollapsed ? "展开预览" : "折叠预览"}
          title={inspectorCollapsed ? "展开预览" : "折叠预览"}
        >
          <PanelRight size={15} strokeWidth={1.65} aria-hidden="true" />
        </motion.button>

        <div className="win-controls" role="group" aria-label="窗口控制">
          <button
            type="button"
            className="win-control-btn"
            onClick={minimizeWindow}
            aria-label="最小化"
            title="最小化"
          >
            <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
              <path d="M0 5H10" stroke="currentColor" strokeWidth="1" />
            </svg>
          </button>
          <button
            type="button"
            className="win-control-btn"
            onClick={toggleMaximizeWindow}
            aria-label={maximized ? "还原" : "最大化"}
            title={maximized ? "还原" : "最大化"}
          >
            {maximized ? (
              <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
                <path
                  d="M2.5 2.5V0.5H9.5V7.5H7.5M0.5 2.5H7.5V9.5H0.5Z"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1"
                />
              </svg>
            ) : (
              <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
                <rect
                  x="0.5"
                  y="0.5"
                  width="9"
                  height="9"
                  fill="none"
                  stroke="currentColor"
                  strokeWidth="1"
                />
              </svg>
            )}
          </button>
          <button
            type="button"
            className="win-control-btn is-close"
            onClick={closeWindow}
            aria-label="关闭"
            title="关闭"
          >
            <svg width="10" height="10" viewBox="0 0 10 10" aria-hidden="true">
              <path
                d="M1 1L9 9M9 1L1 9"
                stroke="currentColor"
                strokeWidth="1"
                strokeLinecap="square"
              />
            </svg>
          </button>
        </div>
      </div>
    </header>
  );
}
