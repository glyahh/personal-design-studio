import "@fontsource-variable/inter";
import { StrictMode } from "react";
import { createRoot } from "react-dom/client";
import { Gallery } from "./features/gallery/Gallery";
import "./studio.css";

// Suppress browser chrome affordances so the desktop window feels native.
window.addEventListener("contextmenu", (event) => {
  const target = event.target as HTMLElement | null;
  if (target?.closest("input, textarea, [data-allow-context='true']")) return;
  event.preventDefault();
});

window.addEventListener("keydown", (event) => {
  const key = event.key.toLowerCase();
  if (
    key === "f5" ||
    key === "f3" ||
    ((event.ctrlKey || event.metaKey) &&
      ["r", "p", "s", "u", "g", "f", "=", "+", "-", "0"].includes(key)) ||
    (event.altKey && (event.key === "ArrowLeft" || event.key === "ArrowRight"))
  ) {
    event.preventDefault();
  }
});

window.addEventListener(
  "wheel",
  (event) => {
    if (event.ctrlKey) event.preventDefault();
  },
  { passive: false },
);

window.addEventListener("dragstart", (event) => {
  event.preventDefault();
});

const root = document.getElementById("root");
if (!root) throw new Error("Missing application root");

createRoot(root).render(
  <StrictMode>
    <Gallery />
  </StrictMode>,
);
