import { useEffect, useRef, useState, type ReactNode } from "react";
import { Archive, CodeXml, FileUp, Folder, Link2, X } from "lucide-react";
import { message, type SaveItem } from "./catalog";
import { freshItem, importFiles, packHtml } from "./packages";

export function Sheet({
  title,
  children,
  close,
}: {
  title: string;
  children: ReactNode;
  close: () => void;
}) {
  const ref = useRef<HTMLDialogElement>(null);
  useEffect(() => {
    const dialog = ref.current;
    dialog?.showModal();
    return () => dialog?.close();
  }, []);
  return (
    <dialog className="library-sheet" ref={ref} onCancel={close} aria-label={title}>
      <header>
        <h2>{title}</h2>
        <button type="button" onClick={close} aria-label="关闭">
          <X size={17} />
        </button>
      </header>
      {children}
    </dialog>
  );
}

export function imageData(file: File) {
  return new Promise<string>((resolve, reject) => {
    const reader = new FileReader();
    reader.onload = () =>
      typeof reader.result === "string"
        ? resolve(reader.result)
        : reject(new Error("图片读取失败"));
    reader.onerror = () => reject(new Error("图片读取失败"));
    reader.readAsDataURL(file);
  });
}

const inputs = [
  { key: "link", label: "参考链接", Icon: Link2 },
  { key: "file", label: "文件", Icon: FileUp },
  { key: "folder", label: "文件夹", Icon: Folder },
  { key: "code", label: "代码", Icon: CodeXml },
] as const;

export function Collect({
  save,
  close,
  added,
}: {
  save: SaveItem;
  close: () => void;
  added: (id: string) => void;
}) {
  const [mode, choose] = useState<(typeof inputs)[number]["key"]>("link");
  const [busy, setBusy] = useState(false);
  const [error, setError] = useState("");
  const folder = useRef<HTMLInputElement>(null);
  useEffect(() => {
    folder.current?.setAttribute("webkitdirectory", "");
  }, [mode]);
  async function submit(form: HTMLFormElement) {
    if (busy) return;
    setBusy(true);
    setError("");
    try {
      const data = new FormData(form);
      const name = String(data.get("name") || "").trim();
      const content = String(data.get("content") || "").trim();
      const files = data
        .getAll("files")
        .filter((file): file is File => file instanceof File && file.size > 0);
      const first = files[0];
      const image = mode === "file" && first?.type.startsWith("image/");
      const link = mode === "link";
      if (link && !/^https?:\/\//i.test(content)) throw new Error("请填写 http 或 https 链接");
      if ((mode === "file" || mode === "folder") && !first) throw new Error("请选择文件");
      const label =
        name ||
        (link
          ? new URL(content).hostname
          : first?.webkitRelativePath.split("/")[0] || first?.name || "新组件");
      const item = freshItem(label, link || image ? "外部资源库" : "组件", link ? content : null);
      if (image) item.cover = await imageData(first);
      const pack =
        link || image
          ? undefined
          : mode === "code"
            ? await packHtml(content)
            : await importFiles(files);
      await save(item, pack);
      added(item.id);
    } catch (e) {
      setError(message(e));
    } finally {
      setBusy(false);
    }
  }
  return (
    <Sheet title="收集素材" close={close}>
      <form
        onSubmit={(e) => {
          e.preventDefault();
          void submit(e.currentTarget);
        }}
      >
        <div className="library-tabs">
          {inputs.map(({ key, label, Icon }) => (
            <button
              key={key}
              type="button"
              title={label}
              aria-label={label}
              aria-pressed={mode === key}
              onClick={() => {
                choose(key);
                setError("");
              }}
            >
              <Icon size={16} />
              {mode === key && label}
            </button>
          ))}
        </div>
        {mode === "link" ? (
          <input name="content" aria-label="参考链接" placeholder="https://…" type="url" required />
        ) : mode === "code" ? (
          <textarea name="content" aria-label="HTML 源码" rows={7} placeholder="HTML" required />
        ) : (
          <input
            key={mode}
            name="files"
            aria-label={mode === "file" ? "收集文件" : "收集文件夹"}
            type="file"
            required
            multiple={mode === "folder"}
            ref={mode === "folder" ? folder : undefined}
            accept={mode === "file" ? ".html,.htm,.zip,.png,.webp,.jpeg,.jpg,.gif" : undefined}
          />
        )}
        <input name="name" maxLength={120} aria-label="名称" placeholder="名称（可选）" />
        {error && <p role="alert">{error}</p>}
        <button className="studio-btn-primary" disabled={busy}>
          <Archive size={15} />
          {busy ? "正在保存…" : mode === "link" ? "保存参考" : "保存到组件库"}
        </button>
      </form>
    </Sheet>
  );
}
