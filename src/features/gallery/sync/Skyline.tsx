import { useEffect, useRef, useSyncExternalStore } from "react";

const span = 166;
const baseline = 58;
const cycleMs = 4960;
const reducedMotion = window.matchMedia("(prefers-reduced-motion: reduce)");

function subscribe(onChange: () => void) {
  reducedMotion.addEventListener("change", onChange);
  return () => reducedMotion.removeEventListener("change", onChange);
}

function skylinePixels() {
  const pixels = [];
  for (let i = 0; i < 35; i++) {
    const peak = (x: number, top: number, slope: number) => top - Math.abs(i - x) * slope;
    const back = Math.max(peak(8, 8, 0.83), peak(14, 9.2, 0.98), peak(29, 7, 0.86));
    const mid = Math.max(
      peak(1, 3, 0.47),
      peak(11, 5, 0.62),
      peak(25, 5.9, 0.63),
      peak(32, 4, 0.6),
    );
    const fore = 1.45 + 1.26 * Math.cos(0.25 * i + 0.5) + 0.055 * i;
    for (let j = 0; j < 13; j++) {
      let color;
      if (j <= fore) color = "#2e302c";
      else if (j <= mid) color = "#756c59";
      else if (j <= back) color = "#c89166";
      else if ((i - 22) ** 2 + (j - 8.4) ** 2 <= 15.1) color = "#bf4e3b";
      else continue;
      const noise = Math.sin((j * 35 + i + 72) * 73.708 + 31.129) * 12912.69654;
      const seed = noise - Math.floor(noise);
      pixels.push({
        color,
        seed,
        x: span / 2 + (i - 17) * 3.41,
        y: baseline - 6.15 - j * 2.99,
        launch: 0.016 + 0.235 * (i / 34) + 0.034 * seed + (0.03 * j) / 12,
        leave: 0.588 + 0.204 * (i / 34) + 0.031 * seed + (0.024 * (12 - j)) / 12,
      });
    }
  }
  return pixels;
}

function range(value: number, start: number, end: number) {
  const t = Math.max(0, Math.min(1, (value - start) / (end - start)));
  return t * t * (3 - 2 * t);
}

function lerp(from: number, to: number, t: number) {
  return from + (to - from) * t;
}

function paint(
  ctx: CanvasRenderingContext2D,
  pixels: ReturnType<typeof skylinePixels>,
  phase: number,
) {
  ctx.clearRect(0, 0, span, baseline);
  for (const pixel of pixels) {
    const { launch, leave, seed } = pixel;
    const enter = range(phase, launch, launch + 0.148);
    const exit = range(phase, leave, leave + 0.144);
    if (enter <= 0 || exit >= 1) continue;
    const lift = enter * (1 - exit);
    const opacity =
      range(enter, 0, 0.48) * (1 - range(exit, 0.52, 1)) * (0.65 + 0.35 * range(lift, 0.46, 0.95));
    if (opacity < 0.007) continue;
    const x = lerp(lerp(seed * 8, pixel.x, enter), span - 7 * seed, exit);
    const y = lerp(54.6 + (seed - 0.5) * 2.6, pixel.y, lift * (0.42 + 0.58 * lift));
    const side = lerp(1.04, 2.59, lift);
    ctx.globalAlpha = opacity;
    ctx.fillStyle = pixel.color;
    ctx.beginPath();
    ctx.roundRect(x - side / 2, y - side / 2, side, side, 0.42);
    ctx.fill();
  }
}

export function Skyline({ completion }: { completion: number | null }) {
  const cycleStart = useRef<number | null>(null);
  const canvas = useRef<HTMLCanvasElement>(null);
  const reduced = useSyncExternalStore(subscribe, () => reducedMotion.matches);
  useEffect(() => {
    const element = canvas.current;
    const ctx = element?.getContext("2d");
    if (!element || !ctx) {
      cycleStart.current = null;
      return;
    }
    element.hidden = false;
    const pixels = skylinePixels();
    let frame: number;
    const draw = (time: number) => {
      cycleStart.current ??= time;
      const elapsed = time - cycleStart.current;
      if (elapsed >= cycleMs && completion !== null) {
        element.hidden = true;
        cycleStart.current = null;
        return;
      }
      const position = elapsed % cycleMs;
      if (elapsed >= cycleMs) cycleStart.current = time - position;
      const width = Math.round(span * window.devicePixelRatio);
      const height = Math.round(baseline * window.devicePixelRatio);
      if (element.width !== width || element.height !== height) {
        element.width = width;
        element.height = height;
        ctx.setTransform(width / span, 0, 0, height / baseline, 0, 0);
      }
      paint(ctx, pixels, position / cycleMs);
      frame = requestAnimationFrame(draw);
    };
    frame = requestAnimationFrame(draw);
    return () => cancelAnimationFrame(frame);
  }, [reduced, completion]);

  return reduced ? null : <canvas ref={canvas} />;
}
