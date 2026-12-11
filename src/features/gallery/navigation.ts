import { useEffect, useRef, useState } from "react";

export function useNavigation(blocked: boolean) {
  const [pinned, setPinned] = useState(true);
  const [peek, setPeek] = useState(false);
  const panel = useRef<HTMLElement>(null);
  useEffect(() => {
    if (pinned || blocked) {
      setPeek(false);
      return;
    }
    let opening: number | undefined;
    let closing: number | undefined;
    const cancelOpen = () => {
      clearTimeout(opening);
      opening = undefined;
    };
    const cancelClose = () => {
      clearTimeout(closing);
      closing = undefined;
    };
    const close = () => {
      cancelOpen();
      cancelClose();
      setPeek(false);
    };
    const leave = () => {
      cancelOpen();
      if (closing === undefined)
        closing = window.setTimeout(() => {
          closing = undefined;
          if (!panel.current?.querySelector(":focus-visible")) close();
        }, 220);
    };
    function move(event: PointerEvent) {
      if (
        event.pointerType !== "mouse" ||
        event.buttons ||
        document.querySelector("dialog[open]")
      ) {
        cancelOpen();
        return;
      }
      if (peek) {
        if (event.clientX <= 224) cancelClose();
        else leave();
      } else if (event.clientX < 12 && event.clientY >= 52) {
        if (opening === undefined) opening = window.setTimeout(() => setPeek(true), 160);
      } else cancelOpen();
    }
    function key(event: KeyboardEvent) {
      if (peek && event.key === "Escape") {
        close();
        document.querySelector<HTMLButtonElement>('[aria-controls="library-navigation"]')?.focus();
      }
    }
    const focusOut = (event: FocusEvent) => {
      if (
        peek &&
        event.target instanceof Node &&
        panel.current?.contains(event.target) &&
        (!(event.relatedTarget instanceof Node) || !panel.current.contains(event.relatedTarget))
      )
        leave();
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("blur", close);
    window.addEventListener("keydown", key);
    window.addEventListener("focusout", focusOut);
    document.documentElement.addEventListener("pointerleave", leave);
    return () => {
      cancelOpen();
      cancelClose();
      window.removeEventListener("pointermove", move);
      window.removeEventListener("blur", close);
      window.removeEventListener("keydown", key);
      window.removeEventListener("focusout", focusOut);
      document.documentElement.removeEventListener("pointerleave", leave);
    };
  }, [blocked, peek, pinned]);
  return { pin: pinned, open: pinned || (!blocked && peek), setPinned, panel };
}
