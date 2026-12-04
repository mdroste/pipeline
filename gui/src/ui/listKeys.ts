import type { KeyboardEvent } from "react";

const prefixes = new WeakMap<HTMLElement, { text: string; at: number }>();
const PREFIX_TIMEOUT = 650;
/** Arrow navigation plus buffered prefix matching; each open layer owns its buffer. */
export function moveFocusInList(
  event: KeyboardEvent<HTMLElement>,
  selector: string,
  wrap = false,
): boolean {
  if (
    event.nativeEvent.isComposing ||
    event.keyCode === 229 ||
    (event.target instanceof Element &&
      event.target.closest(
        "input, textarea, [contenteditable]:not([contenteditable=false])",
      ))
  )
    return false;
  const root = event.currentTarget;
  const items = Array.from(root.querySelectorAll<HTMLElement>(selector)).filter(
    (item) =>
      !item.matches(":disabled, [aria-disabled=true]") &&
      !item.closest("[hidden]"),
  );
  if (!items.length) return false;
  const current = items.indexOf(document.activeElement as HTMLElement);
  const last = items.length - 1;
  let next = -1;
  if (["ArrowDown", "ArrowUp", "Home", "End"].includes(event.key))
    prefixes.delete(root);
  if (event.key === "ArrowDown")
    next = current >= last ? (wrap ? 0 : last) : current + 1;
  else if (event.key === "ArrowUp")
    next = current <= 0 ? (wrap ? last : 0) : current - 1;
  else if (event.key === "Home") next = 0;
  else if (event.key === "End") next = last;
  else if (
    event.key.length === 1 &&
    event.key !== " " &&
    !event.metaKey &&
    !event.ctrlKey &&
    !event.altKey
  ) {
    const letter = event.key.toLocaleLowerCase();
    const previous = prefixes.get(root);
    const text =
      (previous && Date.now() - previous.at < PREFIX_TIMEOUT
        ? previous.text
        : "") + letter;
    prefixes.set(root, { text, at: Date.now() });
    const cycling = [...text].every((char) => char === letter);
    const prefix = cycling ? letter : text;
    const start = cycling ? current + 1 : Math.max(0, current);
    const ordered = [...items.slice(start), ...items.slice(0, start)];
    const match = ordered.find((item) =>
      (item.dataset.label ?? item.textContent ?? "")
        .trim()
        .toLocaleLowerCase()
        .startsWith(prefix),
    );
    next = match ? items.indexOf(match) : -1;
  } else prefixes.delete(root);
  if (next < 0) return false;
  event.preventDefault();
  items[next].focus();
  items[next].scrollIntoView?.({ block: "nearest" });
  return true;
}
