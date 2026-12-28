import {
  useState,
  useCallback,
  useEffect,
  useRef,
  type RefObject,
} from "react";
import { scrollBehavior } from "../lib/motion";

/** Highlighting is DOM work proportional to the match count; cap it so a
 *  short query over a huge report cannot freeze the UI. */
export const MAX_FIND_MARKS = 1000;

/** Remove every `<mark class="search-hit">` inside `container`, restoring the
 *  original text so a fresh search starts clean. Exported for testing. */
export function clearHighlights(container: HTMLElement): void {
  const marks = container.querySelectorAll("mark.search-hit");
  const parents = new Set<Node>();
  marks.forEach((m) => {
    const parent = m.parentNode;
    if (!parent) return;
    parent.replaceChild(document.createTextNode(m.textContent || ""), m);
    parents.add(parent);
  });
  // Normalizing walks every child. A paragraph can hold hundreds of hits.
  for (const parent of parents) parent.normalize();
}

/** Wrap case-insensitive occurrences of `query` in `container` in a
 *  `<mark class="search-hit">`, skipping script/style, KaTeX's visually hidden
 *  MathML source, and already-marked nodes. At most `limit` occurrences are
 *  marked; `capped` reports whether any were left unmarked. Marks are in
 *  document order. Exported for testing. */
export function applyHighlights(
  container: HTMLElement,
  query: string,
  limit: number = MAX_FIND_MARKS,
): { marks: HTMLElement[]; capped: boolean } {
  const q = query.toLowerCase();
  if (!q) return { marks: [], capped: false };
  const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT);
  const marks: HTMLElement[] = [];
  let capped = false;
  let node = walker.nextNode();
  while (node) {
    // Advance before replacing this node so the walker skips the new marks.
    const textNode = node as Text;
    node = walker.nextNode();
    const text = textNode.data;
    const lower = text.toLowerCase();
    let idx = lower.indexOf(q);
    if (idx === -1) continue;
    const parent = textNode.parentElement;
    // KaTeX renders a hidden MathML copy of the raw LaTeX.
    if (
      parent?.tagName === "SCRIPT" ||
      parent?.tagName === "STYLE" ||
      parent?.closest(".katex-mathml")
    )
      continue;
    if (marks.length >= limit) {
      capped = true;
      break;
    }
    const frag = document.createDocumentFragment();
    let from = 0;
    while (idx !== -1) {
      if (marks.length >= limit) {
        capped = true;
        break;
      }
      if (idx > from)
        frag.appendChild(document.createTextNode(text.slice(from, idx)));
      const mark = document.createElement("mark");
      mark.className = "search-hit";
      mark.textContent = text.slice(idx, idx + q.length);
      frag.appendChild(mark);
      marks.push(mark);
      from = idx + q.length;
      idx = lower.indexOf(q, from);
    }
    if (from < text.length)
      frag.appendChild(document.createTextNode(text.slice(from)));
    textNode.parentNode?.replaceChild(frag, textNode);
    if (capped) break;
  }
  return { marks, capped };
}

/** Find-bar state and behavior over a scrollable content container.
 *  Ctrl/Cmd-F opens it; Escape closes; Enter/Shift-Enter cycle matches. */
export function useFindBar(
  containerRef: RefObject<HTMLElement | null>,
  resetKey: unknown,
) {
  const [open, setOpen] = useState(false);
  const [query, setQuery] = useState("");
  const [count, setCount] = useState(0);
  const [capped, setCapped] = useState(false);
  const [current, setCurrent] = useState(0);
  // Highlighting replaces text nodes the owner rendered, and clearing merges
  // them into new nodes, so the owner's references stay stale even after the
  // marks are gone. Counting each mutation lets an owner that keeps its content
  // mounted remount it only when this has happened since it last mounted.
  const [mutations, setMutations] = useState(0);
  const marksRef = useRef<HTMLElement[]>([]);

  const focusMark = useCallback((i: number, previous?: number) => {
    const marks = marksRef.current;
    if (previous !== undefined) marks[previous]?.classList.remove("current");
    const mark = marks[i];
    if (mark) {
      mark.classList.add("current");
      mark.scrollIntoView?.({ block: "center", behavior: scrollBehavior() });
    }
  }, []);

  // Re-run the highlight whenever the query or the content changes.
  useEffect(() => {
    const container = containerRef.current;
    if (!container) return;
    if (!open || !query) {
      marksRef.current = [];
      setCount(0);
      setCapped(false);
      setCurrent(0);
      return;
    }
    const { marks, capped: hitCap } = applyHighlights(container, query);
    if (marks.length > 0) setMutations((value) => value + 1);
    marksRef.current = marks;
    setCount(marks.length);
    setCapped(hitCap);
    setCurrent(0);
    if (marks.length > 0) focusMark(0);
    return () => {
      marksRef.current = [];
      if (marks.length) clearHighlights(container);
    };
  }, [query, open, resetKey, containerRef, focusMark]);

  const next = useCallback(() => {
    setCurrent((c) => {
      if (marksRef.current.length === 0) return 0;
      const nc = (c + 1) % marksRef.current.length;
      focusMark(nc, c);
      return nc;
    });
  }, [focusMark]);

  const prev = useCallback(() => {
    setCurrent((c) => {
      if (marksRef.current.length === 0) return 0;
      const nc = (c - 1 + marksRef.current.length) % marksRef.current.length;
      focusMark(nc, c);
      return nc;
    });
  }, [focusMark]);

  const close = useCallback(() => {
    setOpen(false);
    setQuery("");
  }, []);

  // Ctrl/Cmd-F opens the find bar (scoped to when the container is mounted).
  useEffect(() => {
    const handler = (e: KeyboardEvent) => {
      if ((e.metaKey || e.ctrlKey) && e.key.toLowerCase() === "f") {
        if (
          e.defaultPrevented ||
          !containerRef.current ||
          containerRef.current.closest(".hidden, [hidden]")
        )
          return;
        const pane =
          e.target instanceof Element
            ? e.target.closest(".file-pane, .pdf-reader")
            : null;
        if (pane && !pane.contains(containerRef.current)) return;
        e.preventDefault();
        setOpen(true);
      }
    };
    window.addEventListener("keydown", handler);
    return () => window.removeEventListener("keydown", handler);
  }, [containerRef]);

  return {
    open,
    setOpen,
    query,
    setQuery,
    count,
    capped,
    current,
    next,
    prev,
    close,
    mutations,
  };
}
