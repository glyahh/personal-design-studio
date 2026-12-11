import { Copy, Pencil, Play, Square } from "lucide-react";
import { AnimatePresence, motion } from "motion/react";
import { useEffect, useRef } from "react";

export interface ContextMenuState {
  x: number;
  y: number;
  itemId: string;
  canPreview: boolean;
  isPreviewing: boolean;
}

interface StudioContextMenuProps {
  menu: ContextMenuState | null;
  onClose: () => void;
  children?: React.ReactNode;
  onPreview: (itemId: string) => void;
  onStopPreview: () => void;
  onRename: (itemId: string) => void;
  onCopy: (itemId: string) => void;
}

export function StudioContextMenu({
  menu,
  children,
  onClose,
  onPreview,
  onStopPreview,
  onRename,
  onCopy,
}: StudioContextMenuProps) {
  const ref = useRef<HTMLDivElement>(null);

  useEffect(() => {
    if (!menu) return;
    const handlePointer = (event: PointerEvent) => {
      if (!ref.current?.contains(event.target as Node)) onClose();
    };
    const handleKey = (event: KeyboardEvent) => {
      if (event.key === "Escape") onClose();
    };
    window.addEventListener("pointerdown", handlePointer);
    window.addEventListener("keydown", handleKey);
    window.addEventListener("blur", onClose);
    return () => {
      window.removeEventListener("pointerdown", handlePointer);
      window.removeEventListener("keydown", handleKey);
      window.removeEventListener("blur", onClose);
    };
  }, [menu, onClose]);

  const left = menu ? Math.min(menu.x, window.innerWidth - 172) : 0;
  const top = menu ? Math.min(menu.y, window.innerHeight - 325) : 0;

  return (
    <AnimatePresence>
      {menu && (
        <motion.div
          ref={ref}
          role="menu"
          className="studio-context-menu"
          style={{ left, top }}
          initial={{ opacity: 0, scale: 0.94, y: -4 }}
          animate={{ opacity: 1, scale: 1, y: 0 }}
          exit={{ opacity: 0, scale: 0.94, y: -4 }}
          transition={{ type: "spring", stiffness: 560, damping: 30 }}
        >
          {children}
          {menu.canPreview && (
            <button
              type="button"
              role="menuitem"
              className="studio-context-item"
              onClick={() => {
                if (menu.isPreviewing) onStopPreview();
                else onPreview(menu.itemId);
                onClose();
              }}
            >
              {menu.isPreviewing ? (
                <>
                  <Square size={13} strokeWidth={1.8} aria-hidden="true" />
                  <span>停止预览</span>
                </>
              ) : (
                <>
                  <Play size={13} strokeWidth={1.8} aria-hidden="true" />
                  <span>实时预览</span>
                </>
              )}
            </button>
          )}
          <button
            type="button"
            role="menuitem"
            className="studio-context-item"
            onClick={() => {
              onRename(menu.itemId);
              onClose();
            }}
          >
            <Pencil size={13} strokeWidth={1.7} aria-hidden="true" />
            <span>重命名</span>
          </button>
          <button
            type="button"
            role="menuitem"
            className="studio-context-item"
            onClick={() => {
              onCopy(menu.itemId);
              onClose();
            }}
          >
            <Copy size={13} strokeWidth={1.7} aria-hidden="true" />
            <span>复制指令</span>
          </button>
        </motion.div>
      )}
    </AnimatePresence>
  );
}
