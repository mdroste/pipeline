/** Recover saved quotations against the rendered PDF.js text layer. Span and
 * line boundaries can change with rendering, so match the visible characters
 * and use the original PDF location to distinguish repeated quotations. */
export function passageFragments(
  page: HTMLElement,
  quote: string,
  near: { left: number; top: number },
) {
  const layer = page.querySelector(".textLayer");
  const needle = quote.replace(/\s/g, "");
  if (!layer || !needle) return [];
  const walker = document.createTreeWalker(layer, NodeFilter.SHOW_TEXT);
  const runs: { node: Text; offset: number; start: number; end: number }[] = [];
  let text = "";
  for (
    let node = walker.nextNode() as Text | null;
    node;
    node = walker.nextNode() as Text | null
  ) {
    for (const match of node.data.matchAll(/\S+/g)) {
      const start = text.length;
      text += match[0];
      runs.push({ node, start, end: text.length, offset: match.index! });
    }
  }
  const runAt = (offset: number) => {
    let lo = 0,
      hi = runs.length - 1;
    while (lo < hi) {
      const mid = Math.floor((lo + hi) / 2);
      if (runs[mid].end <= offset) lo = mid + 1;
      else hi = mid;
    }
    return runs[lo];
  };
  let best: Range | undefined,
    distance = Infinity;
  for (
    let index = text.indexOf(needle);
    index !== -1;
    index = text.indexOf(needle, index + 1)
  ) {
    const end = index + needle.length;
    const first = runAt(index);
    const last = runAt(end - 1);
    const range = document.createRange();
    range.setStart(first.node, first.offset + index - first.start);
    range.setEnd(last.node, last.offset + end - last.start);
    const rect = range.getBoundingClientRect();
    const d = Math.hypot(rect.left - near.left, rect.top - near.top);
    if (d < distance) {
      distance = d;
      best = range;
      if (d < 1) break;
    }
  }
  if (!best) return [];
  // Element rectangles from getClientRects can cover unselected whitespace.
  // Measure just the selected portions of each text node.
  const rects: DOMRect[] = [];
  walker.currentNode = best.startContainer;
  for (
    let node: Node | null = walker.currentNode;
    node;
    node = walker.nextNode()
  ) {
    const part = document.createRange();
    part.selectNodeContents(node);
    if (node === best.startContainer) part.setStart(node, best.startOffset);
    if (node === best.endContainer) part.setEnd(node, best.endOffset);
    rects.push(
      ...Array.from(part.getClientRects()).filter(
        (r) => r.width > 0 && r.height > 0,
      ),
    );
    if (node === best.endContainer) break;
  }
  return rects;
}

/** Text comments use the text layer; a deliberately drawn region uses its four PDF coordinates. */
export function paintPdfPassage(
  element: HTMLElement,
  viewport: { width: number; height: number },
  rect: number[],
  quote: string,
  reveal: boolean,
  scroll: HTMLElement | null,
  onRevealed: () => void,
) {
  const bounds = element.getBoundingClientRect();
  const box = {
    left: Math.min(rect[0], rect[2]) / viewport.width,
    top: Math.min(rect[1], rect[3]) / viewport.height,
    width: Math.abs(rect[2] - rect[0]) / viewport.width,
    height: Math.abs(rect[3] - rect[1]) / viewport.height,
  };
  const overlays: HTMLDivElement[] = [];
  const paint = (area: typeof box, className: string) => {
    const overlay = document.createElement("div");
    overlay.className = className;
    Object.assign(overlay.style, {
      left: area.left * 100 + "%",
      top: area.top * 100 + "%",
      width: area.width * 100 + "%",
      height: area.height * 100 + "%",
    });
    element.append(overlay);
    overlays.push(overlay);
  };
  if (quote) {
    const live = window.getSelection();
    const native =
      live?.rangeCount && !live.isCollapsed ? live.getRangeAt(0) : null;
    const near = {
      left: bounds.left + box.left * bounds.width,
      top: bounds.top + box.top * bounds.height,
    };
    const liveRect =
      native &&
      element.contains(native.commonAncestorContainer) &&
      live?.toString().slice(0, 16000) === quote
        ? native.getBoundingClientRect()
        : null;
    if (
      !liveRect ||
      Math.hypot(liveRect.left - near.left, liveRect.top - near.top) > 3
    ) {
      for (const r of passageFragments(element, quote, near)) {
        paint(
          {
            left: (r.left - bounds.left) / bounds.width,
            top: (r.top - bounds.top) / bounds.height,
            width: r.width / bounds.width,
            height: r.height / bounds.height,
          },
          "pdf-passage-fragment",
        );
      }
    }
  } else paint(box, "pdf-research-selection");
  if (
    reveal &&
    (overlays.length || !quote || element.querySelector(".textLayer span"))
  ) {
    onRevealed();
    // A historical quote may no longer be extractable. Its saved location
    // still leads back to the correct part of the page.
    if (overlays[0])
      overlays[0].scrollIntoView?.({ block: "center", inline: "nearest" });
    else if (scroll) {
      scroll.scrollTop +=
        bounds.top +
        box.top * bounds.height -
        scroll.getBoundingClientRect().top -
        scroll.clientHeight / 2;
    }
  }
  return () => overlays.forEach((overlay) => overlay.remove());
}

/** Right-clicks in the blank part of a ragged selection belong to the page. */
export function insideTextRange(range: Range, x: number, y: number) {
  return Array.from(range.getClientRects?.() ?? []).some(
    (r) =>
      r.width > 0 &&
      r.height > 0 &&
      x >= r.left &&
      x <= r.right &&
      y >= r.top &&
      y <= r.bottom,
  );
}
