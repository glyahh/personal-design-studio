import { invoke } from "@tauri-apps/api/core";
import { decode } from "./packages";
import { imageData } from "./LibraryTools";

export interface Reference {
  label: string;
  url?: string;
  frames: string[];
  times: number[];
  source?: string;
}

function renderImage(image: CanvasImageSource, width: number, height: number, rect?: DOMRect) {
  if (!width || !height) throw new Error("画面为空");
  const canvas = document.createElement("canvas");
  const scale = Math.min(1, 1200 / Math.max(width, height));
  canvas.width = Math.max(1, Math.round(width * scale));
  canvas.height = Math.max(1, Math.round(height * scale));
  const ctx = canvas.getContext("2d");
  if (!ctx) throw new Error("无法读取画面");
  if (rect) ctx.drawImage(image, rect.x, rect.y, width, height, 0, 0, canvas.width, canvas.height);
  else ctx.drawImage(image, 0, 0, canvas.width, canvas.height);
  return canvas.toDataURL("image/jpeg", 0.91);
}
export async function captureFrame(node: HTMLIFrameElement) {
  const rect = node.getBoundingClientRect();
  const size = { width: innerWidth, height: innerHeight };
  if (rect.top < 0 || rect.left < 0 || rect.bottom > size.height + 1 || rect.right > size.width + 1)
    throw new Error("请先把完整画面滚入窗口");
  const image = new Image();
  image.src = await invoke<string>("capture_studio");
  await image.decode();
  if (!node.isConnected) throw new Error("预览已关闭");
  const x = image.naturalWidth / size.width,
    y = image.naturalHeight / size.height;
  const crop = new DOMRect(rect.left * x, rect.top * y, rect.width * x, rect.height * y);
  return renderImage(image, crop.width, crop.height, crop);
}

async function videoFrames(file: File) {
  const video = document.createElement("video");
  const url = URL.createObjectURL(file);
  try {
    video.muted = true;
    video.preload = "auto";
    const wait = (event: string) =>
      new Promise<void>((resolve, reject) => {
        const timeout = setTimeout(() => finish(false), 10000);
        function finish(ok: boolean) {
          clearTimeout(timeout);
          video.removeEventListener(event, ready);
          video.removeEventListener("error", failed);
          if (ok) resolve();
          else reject(new Error("无法解码视频，请上传 MP4 或 WebM 片段"));
        }
        function ready() {
          finish(true);
        }
        function failed() {
          finish(false);
        }
        video.addEventListener(event, ready);
        video.addEventListener("error", failed);
      });
    const loaded = wait("loadeddata");
    video.src = url;
    await loaded;
    if (!Number.isFinite(video.duration)) throw new Error("请提供有确定长度的片段");
    const times: number[] = [],
      frames: string[] = [];
    for (let i = 0; i < 8; i++) {
      const time = (Math.max(0, video.duration - 0.03) * i) / 7;
      if (i) {
        const done = wait("seeked");
        video.currentTime = time;
        await done;
      }
      times.push(Math.round(video.currentTime * 1000));
      frames.push(renderImage(video, video.videoWidth, video.videoHeight));
    }
    return { times, frames };
  } finally {
    video.removeAttribute("src");
    video.load();
    URL.revokeObjectURL(url);
  }
}
export async function referenceFromFile(file: File): Promise<Reference> {
  if (file.size > 64 * 1024 * 1024) throw new Error("请选择 64 MB 以内的片段");
  const label = file.name;
  if (file.type.startsWith("video/")) return { label, ...(await videoFrames(file)) };
  if (file.type.startsWith("image/")) {
    const image = new Image();
    image.src = await imageData(file);
    await image.decode();
    const times = [0],
      frames = [renderImage(image, image.naturalWidth, image.naturalHeight)];
    if (file.type === "image/gif") {
      const start = performance.now();
      for (let i = 1; i < 8; i++) {
        await new Promise((resolve) => setTimeout(resolve, 180));
        frames.push(renderImage(image, image.naturalWidth, image.naturalHeight));
        times.push(Math.round(performance.now() - start));
      }
    }
    return { label, frames, times };
  }
  if (file.size > 1024 * 1024) throw new Error("请选取 1 MB 内的源代码");
  return { label, frames: [], times: [], source: await file.text() };
}
export async function referenceFromUrl(url: string) {
  const result = await invoke<{ mime: string; bytes: string }>("load_reference", { url });
  const ref = await referenceFromFile(
    new File([new Uint8Array(decode(result.bytes))], new URL(url).hostname, { type: result.mime }),
  );
  return { ...ref, url };
}
