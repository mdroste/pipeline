/** Pointer arrangement for the layout editor. Dragging a section moves it
 * as the pointer crosses other sections, so the grid shows the result
 * before the pointer is released. Dragging an edge or the corner snaps the
 * size to half or full width and to one, two or three rows. Every change
 * goes through the page's draft, so Cancel discards it. The corner handle
 * takes arrow keys, and the Customize panel has the same moves as buttons. */
import {
  useEffect,
  useRef,
  useState,
  type KeyboardEvent,
  type PointerEvent,
} from "react";
import { heightOf, rowsFor, type Height, type Tile } from "./layout";

export type Edge = "left" | "right" | "bottom" | "corner";
/** A section becomes full width once it covers three quarters of the grid. */
export const snapWide = (width: number, gridWidth: number) =>
  width > gridWidth * 0.75;
/** The nearest of one to three rows, measured from the section's own rows
 * so taller content rows snap as they look. */
export function snapHeight(
  start: number,
  delta: number,
  rows: Height,
  gap: number,
): Height {
  const step = (start + gap) / rows;
  return Math.max(
    1,
    Math.min(3, Math.round((start + delta + gap) / step)),
  ) as Height;
}
/** The change an arrow key makes on the corner handle. */
export function keySize(key: string, item: Tile): Partial<Tile> | null {
  const height = heightOf(item);
  if (key === "ArrowRight") return { wide: true };
  if (key === "ArrowLeft") return { wide: false };
  if (key === "ArrowDown")
    return { rows: rowsFor(Math.min(3, height + 1) as Height) };
  if (key === "ArrowUp")
    return { rows: rowsFor(Math.max(1, height - 1) as Height) };
  return null;
}

export function useArrange(options: {
  tiles: Tile[];
  reorder: (id: string, to: number) => void;
  change: (id: string, patch: Partial<Tile>) => void;
  select: (id: string) => void;
}) {
  const [moving, setMoving] = useState<string | null>(null);
  const [sizing, setSizing] = useState<string | null>(null);
  const [ghost, setGhost] = useState<{ x: number; y: number } | null>(null);
  // Handlers outlive the render that started a drag; read current values.
  const latest = useRef(options);
  latest.current = options;
  const stop = useRef(() => {});
  useEffect(() => () => stop.current(), []);

  function follow(move: (event: globalThis.PointerEvent) => void) {
    stop.current();
    const end = () => {
      stop.current();
      setMoving(null);
      setSizing(null);
      setGhost(null);
    };
    window.addEventListener("pointermove", move);
    window.addEventListener("pointerup", end);
    window.addEventListener("pointercancel", end);
    stop.current = () => {
      window.removeEventListener("pointermove", move);
      window.removeEventListener("pointerup", end);
      window.removeEventListener("pointercancel", end);
      stop.current = () => {};
    };
  }

  /** Start a possible drag; a press that barely moves stays a click. */
  function press(event: PointerEvent<HTMLElement>, id: string) {
    if (event.button !== 0) return;
    const canvas = event.currentTarget.closest<HTMLElement>("[data-arrange]");
    if (!canvas) return;
    const scroller = canvas.closest<HTMLElement>(".ui-page");
    const origin = { x: event.clientX, y: event.clientY };
    let started = false;
    let last: string | null = null;
    follow((e) => {
      if (!started) {
        if (Math.abs(e.clientX - origin.x) + Math.abs(e.clientY - origin.y) < 6)
          return;
        started = true;
        setMoving(id);
        latest.current.select(id);
      }
      e.preventDefault();
      const box = canvas.getBoundingClientRect();
      const scale = box.width / canvas.offsetWidth || 1;
      setGhost({
        x: (e.clientX - box.left) / scale + 14,
        y: (e.clientY - box.top) / scale + 12,
      });
      const over = document
        .elementFromPoint?.(e.clientX, e.clientY)
        ?.closest<HTMLElement>("[data-tile-id]");
      const target = over && canvas.contains(over) ? over.dataset.tileId : "";
      // After a move the pointer may still be over the section that moved
      // aside; wait until it leaves before moving back.
      if (target === id) last = null;
      else if (target && target !== last) {
        const { tiles, reorder } = latest.current;
        const to =
          target === "end"
            ? tiles.length - 1
            : tiles.findIndex((t) => t.id === target);
        if (to >= 0) reorder(id, to);
        last = target;
      }
      if (scroller) {
        const view = scroller.getBoundingClientRect();
        if (e.clientY > view.bottom - 48) scroller.scrollTop += 16;
        else if (e.clientY < view.top + 48) scroller.scrollTop -= 16;
      }
    });
  }

  function resize(event: PointerEvent<HTMLElement>, id: string, edge: Edge) {
    if (event.button !== 0) return;
    event.preventDefault();
    event.stopPropagation();
    const card = event.currentTarget.closest<HTMLElement>("[data-tile-id]");
    const grid = card?.parentElement;
    const item = latest.current.tiles.find((t) => t.id === id);
    if (!card || !grid || !item) return;
    const box = grid.getBoundingClientRect();
    const scale = box.width / grid.offsetWidth || 1;
    const rect = card.getBoundingClientRect();
    const gap = parseFloat(getComputedStyle(grid).rowGap) || 0;
    const start = {
      x: event.clientX,
      y: event.clientY,
      width: rect.width / scale,
      height: rect.height / scale,
      rows: heightOf(item),
    };
    setSizing(id);
    latest.current.select(id);
    follow((e) => {
      const current = latest.current.tiles.find((t) => t.id === id);
      if (!current) return;
      const dx = (e.clientX - start.x) / scale;
      const dy = (e.clientY - start.y) / scale;
      const patch: Partial<Tile> = {};
      if (edge !== "bottom") {
        const width = start.width + (edge === "left" ? -dx : dx);
        const wide = snapWide(width, grid.offsetWidth);
        if (wide !== current.wide) patch.wide = wide;
      }
      if (edge === "bottom" || edge === "corner") {
        const rows = rowsFor(snapHeight(start.height, dy, start.rows, gap));
        if (rows !== current.rows) patch.rows = rows;
      }
      if (Object.keys(patch).length) latest.current.change(id, patch);
    });
  }

  function keys(event: KeyboardEvent<HTMLElement>, item: Tile) {
    const patch = keySize(event.key, item);
    if (!patch) return;
    event.preventDefault();
    latest.current.change(item.id, patch);
  }

  return { moving, sizing, ghost, press, resize, keys };
}
