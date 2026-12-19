// Marks a cited quotation in rendered text, so evidence opened from a finding
// shows the passage it quotes. Matching ignores case, spacing and line breaks
// and treats curly quotes, dashes and ellipses like their plain forms, because
// models and extraction rarely agree on those. A quote that is not found as a
// whole falls back to its longest unelided fragment, then to its opening.
import { useEffect, useRef, type RefObject } from "react";
import "./quoteHighlight.css";

export const QUOTE_MARK_CLASS = "report-quote-hit";
const MIN_NEEDLE = 4;
const MIN_FRAGMENT = 12;
const PREFIX = 48;

/** One quotation to mark; a new key repeats the request. */
export interface QuoteRequest {
  key: number;
  quote: string;
}

const FOLDS: Record<string, string> = {
  "‘": "'",
  "’": "'",
  "‚": "'",
  "‛": "'",
  "′": "'",
  "“": '"',
  "”": '"',
  "„": '"',
  "‟": '"',
  "″": '"',
  "‐": "-",
  "‑": "-",
  "‒": "-",
  "–": "-",
  "—": "-",
  "―": "-",
  "−": "-",
  "…": "...",
  "­": "",
};

function fold(char: string): string {
  if (/\s/.test(char)) return "";
  return FOLDS[char] ?? char.toLowerCase();
}

function normalize(text: string): string {
  let out = "";
  for (let i = 0; i < text.length; i++) out += fold(text[i]);
  return out;
}

/** Remove every quote mark inside `container`, keeping its text in place. */
export function clearQuoteHighlights(container: HTMLElement): void {
  container.querySelectorAll(`mark.${QUOTE_MARK_CLASS}`).forEach((mark) => {
    const parent = mark.parentNode;
    if (!parent) return;
    while (mark.firstChild) parent.insertBefore(mark.firstChild, mark);
    parent.removeChild(mark);
    parent.normalize();
  });
}

/** The forms of a quotation to look for, best first. */
function needles(quote: string): string[] {
  const whole = normalize(quote).replace(/^["'.]+|["'.]+$/g, "");
  const fragments = quote
    .split(/\s*(?:\[\s*(?:\.\.\.|…)\s*\]|\.\.\.|…)\s*/)
    .map(normalize)
    .filter((fragment) => fragment.length >= MIN_FRAGMENT)
    .sort((a, b) => b.length - a.length);
  const prefix = whole.length > PREFIX * 1.5 ? [whole.slice(0, PREFIX)] : [];
  return [whole, ...fragments, ...prefix].filter(
    (needle, index, all) =>
      needle.length >= MIN_NEEDLE && all.indexOf(needle) === index,
  );
}

/**
 * Wrap the first occurrence of `quote` in `container` in
 * `<mark class="report-quote-hit">` elements, one per text node it spans.
 * Hidden KaTeX source and whitespace between blocks are left alone. Returns
 * the marks in document order; none when the quote is not there.
 */
export function highlightQuote(
  container: HTMLElement,
  quote: string,
): HTMLElement[] {
  const nodes: Text[] = [];
  const walker = document.createTreeWalker(container, NodeFilter.SHOW_TEXT, {
    acceptNode: (node) => {
      const parent = (node as Text).parentElement;
      if (
        !parent ||
        parent.closest(".katex-mathml") ||
        parent.tagName === "SCRIPT" ||
        parent.tagName === "STYLE"
      )
        return NodeFilter.FILTER_REJECT;
      return NodeFilter.FILTER_ACCEPT;
    },
  });
  for (let node = walker.nextNode(); node; node = walker.nextNode())
    nodes.push(node as Text);
  // The folded text, with the node and offset each folded character came from.
  let text = "";
  const nodeAt: number[] = [];
  const offsetAt: number[] = [];
  nodes.forEach((node, index) => {
    const data = node.data;
    for (let offset = 0; offset < data.length; offset++) {
      const folded = fold(data[offset]);
      for (let i = 0; i < folded.length; i++) {
        nodeAt.push(index);
        offsetAt.push(offset);
      }
      text += folded;
    }
  });
  let start = -1;
  let length = 0;
  for (const needle of needles(quote)) {
    start = text.indexOf(needle);
    if (start !== -1) {
      length = needle.length;
      break;
    }
  }
  if (start === -1) return [];
  const end = start + length - 1;
  const first = nodeAt[start];
  const last = nodeAt[end];
  const marks: HTMLElement[] = [];
  for (let index = first; index <= last; index++) {
    let node = nodes[index];
    const from = index === first ? offsetAt[start] : 0;
    const to = index === last ? offsetAt[end] + 1 : node.data.length;
    if (!node.data.slice(from, to).trim()) continue;
    if (from > 0) node = node.splitText(from);
    if (to - from < node.data.length) node.splitText(to - from);
    const mark = document.createElement("mark");
    mark.className = QUOTE_MARK_CLASS;
    node.parentNode?.replaceChild(mark, node);
    mark.appendChild(node);
    marks.push(mark);
  }
  return marks;
}

/**
 * Mark `request.quote` in the rendered content and scroll to it. Runs again
 * when the request, the text (`content`) or the mounted subtree (`mount`)
 * changes. `onMutate` lets an owner that diffs this subtree remount it once
 * marks have been added; `onResult` says whether the quote was found.
 */
export function useQuoteHighlight({
  container,
  request,
  content,
  mount,
  onMutate,
  onResult,
}: {
  container: RefObject<HTMLElement | null>;
  request?: QuoteRequest | null;
  content: unknown;
  mount: unknown;
  onMutate?: () => void;
  onResult?: (found: boolean) => void;
}) {
  const quote = request?.quote ?? "";
  const key = request?.key;
  // The callbacks are read when a request is applied, not tracked.
  const callbacks = useRef({ onMutate, onResult });
  callbacks.current = { onMutate, onResult };
  useEffect(() => {
    const element = container.current;
    if (!element || !quote) return;
    const marks = highlightQuote(element, quote);
    let settle = () => {};
    if (marks.length) {
      callbacks.current.onMutate?.();
      settle = revealWhileSettling(element, marks[0]);
    }
    callbacks.current.onResult?.(marks.length > 0);
    return () => {
      settle();
      clearQuoteHighlights(element);
    };
  }, [container, quote, key, content, mount]);
}

/** Center the mark now and again while the source finishes laying out (a
 * page jump, images or a collapsing placeholder can move it after the first
 * scroll). Stops as soon as the reader scrolls, clicks or types. Returns a
 * cleanup function. */
function revealWhileSettling(element: HTMLElement, mark: HTMLElement) {
  let stopped = false;
  const reveal = () => {
    if (!stopped && mark.isConnected) {
      mark.scrollIntoView?.({ block: "center" });
    }
  };
  const stop = () => {
    stopped = true;
  };
  const events = ["wheel", "pointerdown", "keydown", "touchstart"] as const;
  events.forEach((name) =>
    element.addEventListener(name, stop, { passive: true, once: true }),
  );
  reveal();
  let frame = 0;
  if (typeof requestAnimationFrame === "function") {
    frame = requestAnimationFrame(() => {
      frame = requestAnimationFrame(reveal);
    });
  }
  const timers = [150, 500].map((delay) => setTimeout(reveal, delay));
  return () => {
    stop();
    if (frame && typeof cancelAnimationFrame === "function") {
      cancelAnimationFrame(frame);
    }
    timers.forEach(clearTimeout);
    events.forEach((name) => element.removeEventListener(name, stop));
  };
}
