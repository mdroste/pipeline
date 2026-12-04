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
  const [sizes, setSizes] = useState(() => {
    const read = (key: string, fallback: number) => {
      const value = Number(
        readOptionalPreference(`pipeline.review.console.${key}`),
      );
      return Number.isFinite(value) && value > 0 ? value : fallback;
    };
    return { height: read("height", 240), width: read("width", 440) };
  });
  const resetGeneration = dock?.resetGeneration ?? 0;
  // Apply only resets that happen while this console is mounted; a later
  // mount already reads the reset sizes, or newer ones, from preferences.
  const appliedReset = useRef(resetGeneration);
  useEffect(() => {
    if (resetGeneration === appliedReset.current) return;
    appliedReset.current = resetGeneration;
    setSizes({ height: 240, width: 440 });
  }, [resetGeneration]);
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
  const size = Math.min(max, Math.max(min, side ? sizes.width : sizes.height));
  const resize = (value: number) => {
    const limit = maximum();
    setMax(limit);
    const next = Math.min(limit, Math.max(min, value));
    const key = side ? "width" : "height";
    setSizes((old) => ({ ...old, [key]: next }));
    writeOptionalPreference(`pipeline.review.console.${key}`, String(next));
  };
  return {
    panelRef,
    position,
    min,
    max,
    size,
    side,
    resize,
  };
}
