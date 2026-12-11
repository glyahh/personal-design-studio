import { Check, CircleAlert, Copy, X } from "lucide-react";
import { useEffect, useLayoutEffect, useRef, useState } from "react";
import { createPortal } from "react-dom";

type Summary =
  | "连接失败" | "同步未完成" | "等待联网" | "读取失败" | "保存失败"
  | "预览失败" | "复制失败" | "操作失败" | "请输入制作要求" | "素材已更新";

class Failure extends Event {
  constructor(readonly summary: Summary, readonly detail: string) {
    super("failure");
  }
}

const notifications = new EventTarget();

export function reportFailure(summary: Summary, reason?: unknown) {
  const detail = reason instanceof Error ? reason.message : String(reason ?? "");
  if (detail !== "已取消") notifications.dispatchEvent(new Failure(summary, detail));
}

function safeDetail(text: string) {
  return text
    .replace(/\b(?:Bearer\s+|gh[pousr]_|github_pat_|ntn_|secret_|sk-)[\w.~-]+/gi, "[已隐藏]")
    .replace(/([?&](?:token|access_token|code|sig|key)=)[^&#\s]+/gi, "$1[已隐藏]");
}

export function FailureNotice() {
  const [failure, setFailure] = useState<Failure>();
  const [feedback, setFeedback] = useState("");
  const ref = useRef<HTMLDivElement>(null);
  const latest = useRef<Failure | undefined>(undefined);

  useLayoutEffect(() => {
    const receive = (event: Event) => {
      if (event instanceof Failure) {
        latest.current = event;
        setFeedback("");
        setFailure(event);
      }
    };
    notifications.addEventListener("failure", receive);
    return () => notifications.removeEventListener("failure", receive);
  }, []);

  const owner = document.querySelector("dialog:modal") ?? document.body;
  useEffect(() => {
    const node = ref.current;
    if (!failure || !node) return;
    if (!node.matches(":popover-open")) node.showPopover();
    const close = () => setFailure(undefined);
    owner.addEventListener("close", close);
    const timer = window.setTimeout(close, 5500);
    return () => {
      owner.removeEventListener("close", close);
      window.clearTimeout(timer);
    };
  }, [failure, owner, feedback]);

  if (!failure) return null;
  const copy = async () => {
    try {
      await navigator.clipboard.writeText(safeDetail(failure.detail));
      if (latest.current === failure) setFeedback("已复制");
    } catch {
      if (latest.current === failure) setFeedback("复制失败");
    }
  };
  return createPortal(
    <div className="studio-failure" ref={ref} popover="manual">
      <CircleAlert size={16} aria-hidden="true" />
      <span role="alert">{feedback || failure.summary}</span>
      {failure.detail && (
        <button type="button" aria-label="复制错误详情" title="复制错误详情" onClick={copy}>
          {feedback === "已复制" ? <Check size={15} /> : <Copy size={15} />}
        </button>
      )}
      <button type="button" aria-label="关闭提示" onClick={() => setFailure(undefined)}>
        <X size={16} />
      </button>
    </div>,
    owner,
  );
}
