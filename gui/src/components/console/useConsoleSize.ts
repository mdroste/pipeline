import { useCallback, useEffect, useRef, useState } from "react";
import { useConsoleDock } from "./ConsoleWorkspace";
import {
  readOptionalPreference,
  writeOptionalPreference,
} from "../../lib/optionalPreference";

export default function useConsoleSize(open: boolean) {
  const dock = useConsoleDock();
  const position = dock?.position ?? "bottom";
  const side = position !== "bottom";
  const panelRef = useRef<HTMLDivElement>(null);
  const cleanup = useRef<(() => void) | null>(null);
  const [sizes, setSizes] = useState(() => {
    const read = (key: string, fallback: number) => {
      const value = Number(
        readOptionalPreference(`pipeline.review.console.${key}`),
      );
      return Number.isFinite(value) && value > 0 ? value : fallback;
    };
    return { height: read("height", 240), width: read("width", 440) };
  });
  const min = side ? 300 : 160;
  const maximum = useCallback(() => {
    const parent = panelRef.current?.parentElement;
    return side
      ? Math.max(min, (parent?.clientWidth || window.innerWidth) - 360)
      : Math.max(
          min,
          Math.min(
            parent?.clientHeight || window.innerHeight,
            window.innerHeight,
          ) - 96,
        );
  }, [side, min]);
  const [max, setMax] = useState(maximum);
  useEffect(() => {
    const fit = () => setMax(maximum());
    fit();
    window.addEventListener("resize", fit);
    const parent = panelRef.current?.parentElement;
    const observer =
      typeof ResizeObserver === "undefined" ? null : new ResizeObserver(fit);
    if (parent) observer?.observe(parent);
    return () => {
      window.removeEventListener("resize", fit);
      observer?.disconnect();
    };
  }, [maximum]);
  const setDockOpen = dock?.setOpen;
  useEffect(() => {
    setDockOpen?.(open);
  }, [open, setDockOpen]);
  useEffect(() => () => cleanup.current?.(), []);
  useEffect(() => {
    cleanup.current?.();
  }, [position, open]);
  const size = Math.min(max, Math.max(min, side ? sizes.width : sizes.height));
  const resize = (value: number) => {
    const limit = maximum();
    setMax(limit);
    const next = Math.min(limit, Math.max(min, value));
    const key = side ? "width" : "height";
    setSizes((old) => ({ ...old, [key]: next }));
    writeOptionalPreference(`pipeline.review.console.${key}`, String(next));
  };
  const startResizing = (event: React.MouseEvent<HTMLDivElement>) => {
    if (event.button !== 0) return;
    event.preventDefault();
    cleanup.current?.();
    const start = side ? event.clientX : event.clientY;
    const cursor = document.body.style.cursor;
    const select = document.body.style.userSelect;
    const move = (e: MouseEvent) =>
      resize(
        size +
          ((side ? e.clientX : e.clientY) - start) *
            (position === "left" ? 1 : -1),
      );
    const stop = () => {
      document.removeEventListener("mousemove", move);
      document.removeEventListener("mouseup", stop);
      window.removeEventListener("blur", stop);
      document.body.style.cursor = cursor;
      document.body.style.userSelect = select;
      cleanup.current = null;
    };
    document.addEventListener("mousemove", move);
    document.addEventListener("mouseup", stop);
    window.addEventListener("blur", stop);
    document.body.style.cursor = side ? "col-resize" : "row-resize";
    document.body.style.userSelect = "none";
    cleanup.current = stop;
  };
  const resizeWithKeyboard = (event: React.KeyboardEvent<HTMLDivElement>) => {
    const step = event.shiftKey ? 48 : 16;
    let next: number | undefined;
    if (event.key === "Home") next = min;
    if (event.key === "End") next = maximum();
    if (event.key === (side ? "ArrowLeft" : "ArrowUp"))
      next = size + step * (position === "left" ? -1 : 1);
    if (event.key === (side ? "ArrowRight" : "ArrowDown"))
      next = size - step * (position === "left" ? -1 : 1);
    if (next === undefined) return;
    event.preventDefault();
    resize(next);
  };
  return {
    panelRef,
    position,
    min,
    max,
    size,
    side,
    startResizing,
    resizeWithKeyboard,
  };
}
